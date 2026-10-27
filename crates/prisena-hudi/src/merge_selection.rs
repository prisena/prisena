//! Finite selection over caller-supplied, already decoded row identities.
//! No source/schema/row/payment authority and no owned value construction.
//! Initial legacy OverwriteWithLatest profile: at most one log change per key.

pub const MAX_ROWS: usize = 4096;
pub const MAX_KEY_BYTES: usize = 256;
pub const MAX_PARTITION_BYTES: usize = 1024;
pub const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_WORK: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub rows: usize,
    pub key_bytes: usize,
    pub partition_bytes: usize,
    pub text_bytes: usize,
    pub work: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            rows: MAX_ROWS,
            key_bytes: MAX_KEY_BYTES,
            partition_bytes: MAX_PARTITION_BYTES,
            text_bytes: MAX_TEXT_BYTES,
            work: MAX_WORK,
        }
    }
}
impl Limits {
    fn narrow(self) -> bool {
        self.rows <= MAX_ROWS
            && self.key_bytes <= MAX_KEY_BYTES
            && self.partition_bytes <= MAX_PARTITION_BYTES
            && self.text_bytes <= MAX_TEXT_BYTES
            && self.work <= MAX_WORK
    }
}

/// Ordinary borrowed inputs. These fields are not proof that physical fields,
/// stored keys, partition paths, nullable values or deletion controls were read
/// or admitted. That remains the checked caller's responsibility.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RowIdentity<'a> {
    pub key: &'a str,
    pub partition: &'a str,
    pub file_group: u32,
    pub ordering: i64,
    pub deleted: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Side {
    Base,
    Log,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Selected {
    pub side: Side,
    pub ordinal: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stats {
    pub input_rows: usize,
    pub selected_rows: usize,
    pub text_bytes: usize,
    pub work: usize,
}
#[derive(Debug, Eq, PartialEq)]
pub enum Error<E> {
    Policy,
    Limit(&'static str),
    EmptyKey(Selected),
    DeletionUnsupported(Selected),
    DuplicateKey {
        side: Side,
        first: usize,
        second: usize,
    },
    FileGroupConflict {
        base: usize,
        log: usize,
    },
    Interrupted(E),
    Visitor(E),
}
struct Meter<F> {
    check: F,
    used: usize,
    cap: usize,
}
impl<E, F: FnMut() -> Result<(), E>> Meter<F> {
    fn charge(&mut self, amount: usize) -> Result<(), Error<E>> {
        self.used = self
            .used
            .checked_add(amount)
            .filter(|n| *n <= self.cap)
            .ok_or(Error::Limit("work"))?;
        (self.check)().map_err(Error::Interrupted)
    }
    fn equal(&mut self, a: Entry<'_>, b: Entry<'_>) -> Result<bool, Error<E>> {
        self.charge(a.partition.len().min(b.partition.len()) + a.key.len().min(b.key.len()) + 2)?;
        Ok(a.partition == b.partition && a.key == b.key)
    }
}
/// Ordinary delete identity, not a checked-record/source/group/payment token.
/// Null stays typed and is explicitly refused by visit_changes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeleteIdentity<'a> {
    pub key: &'a str,
    pub partition: &'a str,
    pub file_group: u32,
    pub ordering: crate::delete_v3::Ordering,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LogChange<'a> {
    /// Original data-row identity. A row-level deleted marker remains unsupported.
    Data(RowIdentity<'a>),
    DedicatedDelete(DeleteIdentity<'a>),
}
#[derive(Debug, Eq, PartialEq)]
pub enum TypedError<E> {
    Selection(Error<E>),
    NullDeleteOrdering { log: usize },
}
impl<E> From<Error<E>> for TypedError<E> {
    fn from(error: Error<E>) -> Self {
        Self::Selection(error)
    }
}
#[derive(Clone, Copy, Eq, PartialEq)]
enum State {
    Data,
    DedicatedDelete,
    UnsupportedRowDelete,
}
#[derive(Clone, Copy)]
struct Entry<'a> {
    key: &'a str,
    partition: &'a str,
    file_group: u32,
    state: State,
}
impl<'a> Entry<'a> {
    fn row(row: RowIdentity<'a>) -> Self {
        Self {
            key: row.key,
            partition: row.partition,
            file_group: row.file_group,
            state: if row.deleted {
                State::UnsupportedRowDelete
            } else {
                State::Data
            },
        }
    }
}
/// Private immutable views; no temporary RowIdentity is synthesized for deletes,
/// no typed ordering is coerced to zero/bool, no Vec/trait-object is constructed.
#[derive(Clone, Copy)]
enum Input<'s, 'a> {
    Rows(&'s [RowIdentity<'a>]),
    Changes(&'s [LogChange<'a>]),
}
impl<'s, 'a> Input<'s, 'a> {
    fn len(self) -> usize {
        match self {
            Self::Rows(r) => r.len(),
            Self::Changes(r) => r.len(),
        }
    }
    fn prefix(self, n: usize) -> Self {
        match self {
            Self::Rows(r) => Self::Rows(&r[..n]),
            Self::Changes(r) => Self::Changes(&r[..n]),
        }
    }
    fn iter(self) -> impl Iterator<Item = Entry<'a>> {
        (0..self.len()).map(move |i| match self {
            Self::Rows(r) => Entry::row(r[i]),
            Self::Changes(r) => match r[i] {
                LogChange::Data(row) => Entry::row(row),
                LogChange::DedicatedDelete(delete) => Entry {
                    key: delete.key,
                    partition: delete.partition,
                    file_group: delete.file_group,
                    state: State::DedicatedDelete,
                },
            },
        })
    }
}

fn validate<E, F: FnMut() -> Result<(), E>>(
    base: &[RowIdentity<'_>],
    logs: &[RowIdentity<'_>],
    limits: Limits,
    meter: &mut Meter<F>,
) -> Result<(usize, usize), Error<E>> {
    validate_input(Input::Rows(base), Input::Rows(logs), limits, meter)
}
fn walk<E, F: FnMut() -> Result<(), E>>(
    base: &[RowIdentity<'_>],
    logs: &[RowIdentity<'_>],
    meter: &mut Meter<F>,
    visitor: impl FnMut(Selected) -> Result<(), Error<E>>,
) -> Result<usize, Error<E>> {
    walk_input(Input::Rows(base), Input::Rows(logs), meter, visitor)
}

fn validate_input<E, F: FnMut() -> Result<(), E>>(
    base: Input<'_, '_>,
    logs: Input<'_, '_>,
    limits: Limits,
    meter: &mut Meter<F>,
) -> Result<(usize, usize), Error<E>> {
    let rows = base
        .len()
        .checked_add(logs.len())
        .filter(|n| *n <= limits.rows)
        .ok_or(Error::Limit("rows"))?;
    let mut text = 0usize;
    for (side, records) in [(Side::Base, base), (Side::Log, logs)] {
        for (ordinal, row) in records.iter().enumerate() {
            meter.charge(1)?;
            let at = Selected { side, ordinal };
            if row.key.is_empty() {
                return Err(Error::EmptyKey(at));
            }
            if row.state == State::UnsupportedRowDelete {
                return Err(Error::DeletionUnsupported(at));
            }
            if row.key.len() > limits.key_bytes || row.partition.len() > limits.partition_bytes {
                return Err(Error::Limit("identity bytes"));
            }
            text = text
                .checked_add(row.key.len())
                .and_then(|n| n.checked_add(row.partition.len()))
                .filter(|n| *n <= limits.text_bytes)
                .ok_or(Error::Limit("aggregate text bytes"))?;
            for (first, prior) in records.prefix(ordinal).iter().enumerate() {
                if meter.equal(prior, row)? {
                    return Err(Error::DuplicateKey {
                        side,
                        first,
                        second: ordinal,
                    });
                }
            }
        }
    }
    for (log, row) in logs.iter().enumerate() {
        for (ordinal, prior) in base.iter().enumerate() {
            if meter.equal(row, prior)? && row.file_group != prior.file_group {
                return Err(Error::FileGroupConflict { base: ordinal, log });
            }
        }
    }
    Ok((rows, text))
}
fn walk_input<E, F: FnMut() -> Result<(), E>>(
    base: Input<'_, '_>,
    logs: Input<'_, '_>,
    meter: &mut Meter<F>,
    mut visitor: impl FnMut(Selected) -> Result<(), Error<E>>,
) -> Result<usize, Error<E>> {
    let mut selected = 0usize;
    for (ordinal, row) in base.iter().enumerate() {
        meter.charge(1)?;
        let mut at = Selected {
            side: Side::Base,
            ordinal,
        };
        // DELETE_EXTENSION_BEGIN state is never an invented ordering/bool.
        let mut state = State::Data;
        // DELETE_EXTENSION_END
        for (log, change) in logs.iter().enumerate() {
            if meter.equal(row, change)? {
                // Pinned legacy update semantics return the incoming log row.
                // Int64 ordering is deliberately NOT compared to the base row.
                at = Selected {
                    side: Side::Log,
                    ordinal: log,
                };
                // DELETE_EXTENSION_BEGIN the admitted single change survives.
                state = change.state;
                // DELETE_EXTENSION_END
                break;
            }
        }
        // DELETE_EXTENSION_BEGIN no row/index escapes for a tombstone.
        if state == State::DedicatedDelete {
            continue;
        }
        // DELETE_EXTENSION_END
        meter.charge(1)?;
        visitor(at)?;
        selected += 1;
    }
    for (ordinal, row) in logs.iter().enumerate() {
        meter.charge(1)?;
        let mut found = false;
        for prior in base.iter() {
            if meter.equal(row, prior)? {
                found = true;
                break;
            }
        }
        if !found {
            // DELETE_EXTENSION_BEGIN an unknown-key tombstone inserts no row.
            if row.state == State::DedicatedDelete {
                continue;
            }
            // DELETE_EXTENSION_END
            meter.charge(1)?;
            visitor(Selected {
                side: Side::Log,
                ordinal,
            })?;
            selected += 1;
        }
    }
    Ok(selected)
}

/// Returns indices only, after complete validation and a complete selection
/// measurement. The measured replay is admitted before the first callback.
/// No duplicate log keys, deletion/tombstone or event-time mode is admitted.
/// The caller must select the exact original legacy payload policy, admit every
/// relevant record before calling, preserve paid source/value lifetimes, and
/// apply SQL filtering/projection after selection. Input types grant none of it.
pub fn visit<E>(
    base: &[RowIdentity<'_>],
    logs: &[RowIdentity<'_>],
    limits: Limits,
    checkpoint: impl FnMut() -> Result<(), E>,
    mut visitor: impl FnMut(Selected) -> Result<(), E>,
) -> Result<Stats, Error<E>> {
    if !limits.narrow() {
        return Err(Error::Policy);
    }
    let mut meter = Meter {
        check: checkpoint,
        used: 0,
        cap: limits.work,
    };
    meter.charge(1)?;
    let (input_rows, text_bytes) = validate(base, logs, limits, &mut meter)?;
    let before = meter.used;
    let selected_rows = walk(base, logs, &mut meter, |_| Ok(()))?;
    let replay = meter.used - before;
    meter
        .used
        .checked_add(replay)
        .filter(|n| *n <= meter.cap)
        .ok_or(Error::Limit("complete selection replay work"))?;
    let replay_rows = walk(base, logs, &mut meter, |at| {
        visitor(at).map_err(Error::Visitor)
    })?;
    debug_assert_eq!(selected_rows, replay_rows);
    Ok(Stats {
        input_rows,
        selected_rows,
        text_bytes,
        work: meter.used,
    })
}

/// Finite legacy OverwriteWithLatest single-LOG-change-per-key selection.
/// Delete ordering remains typed; Null refuses. DefaultIntZero and every Long
/// delete suppress a matching BASE, independent of BASE ordering, because there
/// is no competing LOG and the surviving dedicated delete becomes emptyPayload.
/// All LOG duplicates (including Data+Delete and Delete+Delete) refuse before any
/// selection callback. This does NOT implement multi-LOG preCombine, event-time,
/// row markers or a snapshot. The caller must admit ALL original records/source,
/// the exact legacy policy and paid lifetimes; SQL filters/projection run AFTER.
///
/// Only live original data-row indices are emitted. Side::Log.ordinal indexes
/// the ORIGINAL LogChange slice (including delete gaps), and is always Data.
/// No index is emitted for a deleted BASE or an unknown-key delete. No owned
/// storage, data/schema/source/payment authority or replacement row is built.
pub fn visit_changes<E>(
    base: &[RowIdentity<'_>],
    logs: &[LogChange<'_>],
    limits: Limits,
    checkpoint: impl FnMut() -> Result<(), E>,
    mut visitor: impl FnMut(Selected) -> Result<(), E>,
) -> Result<Stats, TypedError<E>> {
    if !limits.narrow() {
        return Err(TypedError::Selection(Error::Policy));
    }
    let mut meter = Meter {
        check: checkpoint,
        used: 0,
        cap: limits.work,
    };
    meter.charge(1)?;
    let (input_rows, text_bytes) =
        validate_input(Input::Rows(base), Input::Changes(logs), limits, &mut meter)?;
    // Count/text/key/group/duplicate checks are complete before this bounded
    // typed-state scan; Null is never silently treated as the Java Integer0.
    for (log, change) in logs.iter().copied().enumerate() {
        meter.charge(1)?;
        match change {
            LogChange::Data(_) => {}
            LogChange::DedicatedDelete(delete) => match delete.ordering {
                crate::delete_v3::Ordering::Null => {
                    return Err(TypedError::NullDeleteOrdering { log });
                }
                crate::delete_v3::Ordering::DefaultIntZero
                | crate::delete_v3::Ordering::Long(_) => {}
            },
        }
    }
    let before = meter.used;
    let selected_rows = walk_input(Input::Rows(base), Input::Changes(logs), &mut meter, |_| {
        Ok(())
    })?;
    let replay = meter.used - before;
    meter
        .used
        .checked_add(replay)
        .filter(|n| *n <= meter.cap)
        .ok_or(Error::Limit("complete selection replay work"))?;
    let replay_rows = walk_input(Input::Rows(base), Input::Changes(logs), &mut meter, |at| {
        visitor(at).map_err(Error::Visitor)
    })?;
    debug_assert_eq!(selected_rows, replay_rows);
    Ok(Stats {
        input_rows,
        selected_rows,
        text_bytes,
        work: meter.used,
    })
}

#[cfg(test)]
#[path = "merge_selection_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "typed_delete_selection_tests.rs"]
mod typed_delete_tests;
