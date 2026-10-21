use super::{fail, Checkpoint, ReaderLimits};
use crate::error::Result;
use std::{cell::RefCell, sync::Arc};

struct Active {
    limits: ReaderLimits,
    checkpoint: Checkpoint,
    bytes: usize,
    initialization: bool,
    calendar: crate::proto::CalendarKind,
}

thread_local! { static ACTIVE: RefCell<Option<Active>> = const { RefCell::new(None) }; }

/// Scoped to one synchronous reader step. No unchecked legacy API acquires a
/// limit implicitly; nested reader scopes restore the previous state on drop.
pub(super) struct Scope(Option<Active>);
impl Scope {
    pub fn enter(
        limits: ReaderLimits,
        checkpoint: Checkpoint,
        initialization: bool,
        calendar: crate::proto::CalendarKind,
    ) -> Self {
        Self(ACTIVE.with(|active| {
            active.replace(Some(Active {
                limits,
                checkpoint,
                bytes: 0,
                initialization,
                calendar,
            }))
        }))
    }
}
impl Drop for Scope {
    fn drop(&mut self) {
        ACTIVE.with(|active| {
            active.replace(self.0.take());
        });
    }
}

pub(crate) fn date_calendar(epoch_day: i32) -> Result<()> {
    // Hybrid and proleptic calendars agree from the Gregorian cutover.
    if epoch_day < -141_427
        && ACTIVE.with(|state| {
            state.borrow().as_ref().is_some_and(|state| {
                state.calendar != crate::proto::CalendarKind::ProlepticGregorian
            })
        })
    {
        return fail("ORC DATE before 1582-10-15 needs an explicit proleptic Gregorian calendar; hybrid/unknown calendar rebasing is not supported");
    }
    Ok(())
}

pub(crate) fn checkpoint() -> Result<()> {
    let checkpoint = ACTIVE.with(|active| {
        active
            .borrow()
            .as_ref()
            .map(|active| Arc::clone(&active.checkpoint))
    });
    if let Some(checkpoint) = checkpoint {
        checkpoint()
            .map_err(|source| snafu::IntoError::into_error(crate::error::IoSnafu, source))?;
    }
    Ok(())
}

pub(crate) fn charge_bytes(bytes: usize) -> Result<()> {
    checkpoint()?;
    ACTIVE.with(|state| {
        let mut state = state.borrow_mut();
        let Some(state) = state.as_mut() else {
            return Ok(());
        };
        let limit = if state.initialization {
            state.limits.max_dictionary_retained_bytes
        } else {
            state.limits.max_batch_bytes
        };
        let Some(total) = state
            .bytes
            .checked_add(bytes)
            .filter(|&total| total <= limit)
        else {
            return fail("ORC aggregate decoded-array allocation exceeds its byte limit");
        };
        state.bytes = total;
        Ok(())
    })
}

pub(crate) fn charge_array(values: usize) -> Result<()> {
    let limit = ACTIVE.with(|state| {
        state
            .borrow()
            .as_ref()
            .map(|state| state.limits.max_batch_values)
    });
    if limit.is_some_and(|limit| values > limit) {
        return fail("ORC decoded value count exceeds its array/child limit");
    }
    let bytes = values.checked_mul(64).ok_or_else(|| {
        crate::error::OutOfSpecSnafu {
            msg: "ORC array allocation estimate overflows",
        }
        .build()
    })?;
    charge_bytes(bytes)
}

pub(crate) fn checked_lengths(lengths: &[i64], byte_values: bool) -> Result<usize> {
    checkpoint()?;
    let settings = ACTIVE.with(|state| {
        state
            .borrow()
            .as_ref()
            .map(|state| (state.limits.clone(), state.initialization))
    });
    let mut total = 0usize;
    for &length in lengths {
        let length = usize::try_from(length).map_err(|_| {
            crate::error::OutOfSpecSnafu {
                msg: "ORC encoded length is negative or does not fit this platform",
            }
            .build()
        })?;
        if byte_values
            && settings
                .as_ref()
                .is_some_and(|(limit, _)| length > limit.max_value_bytes)
        {
            return fail("ORC string/binary value exceeds its byte limit");
        }
        total = total
            .checked_add(length)
            .filter(|&total| total <= i32::MAX as usize)
            .ok_or_else(|| {
                crate::error::OutOfSpecSnafu {
                    msg: "ORC encoded length sum overflows Arrow's offset range",
                }
                .build()
            })?;
    }
    if let Some((limits, initialization)) = settings {
        let limit = if byte_values {
            if initialization {
                limits.max_dictionary_bytes
            } else {
                limits.max_batch_bytes
            }
        } else {
            limits.max_batch_values
        };
        if total > limit {
            return fail("ORC encoded lengths exceed the decoded child/byte limit");
        }
    }
    if byte_values {
        charge_bytes(total.checked_mul(2).ok_or_else(|| {
            crate::error::OutOfSpecSnafu {
                msg: "ORC byte allocation estimate overflows",
            }
            .build()
        })?)?;
    }
    Ok(total)
}

pub(crate) fn dictionary_entries(entries: usize) -> Result<()> {
    let limit = ACTIVE.with(|state| {
        state
            .borrow()
            .as_ref()
            .map(|state| state.limits.max_dictionary_entries)
    });
    if limit.is_some_and(|limit| entries > limit) {
        return fail("ORC dictionary exceeds its entry-count limit");
    }
    charge_array(entries)
}

pub(crate) fn expanded_dictionary(length: usize) -> Result<()> {
    charge_bytes(length.checked_mul(2).ok_or_else(|| {
        crate::error::OutOfSpecSnafu {
            msg: "ORC expanded dictionary size overflows",
        }
        .build()
    })?)
}
