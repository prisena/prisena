//! One synchronous checked all-column producer, shared by the two private families.
use super::admission::{CapturedOcf, Cause, Control, Error, OwnedCheck};
use crate::{OcfInspection, OcfReadBudget, read_batches};
use arrow_array::RecordBatch;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
const BATCH: usize = 64;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation {
    pub rows: u64,
    pub batches: u64,
    pub physical_eof: u64,
}
pub(crate) struct Completed<P, O> {
    capture: CapturedOcf<P, O>,
    observation: Observation,
}
impl<P, O> Completed<P, O> {
    pub(crate) fn observation(&self) -> Observation {
        self.observation
    }
    pub(crate) fn inspection(&self) -> &OcfInspection {
        self.capture.inspection()
    }
    pub(crate) fn matches_source(&self, source: &Arc<[u8]>) -> bool {
        Arc::ptr_eq(&self.capture.source, source)
    }
}
struct First<E> {
    check: OwnedCheck<E>,
    slot: Arc<Mutex<Option<E>>>,
}
impl<E> First<E> {
    fn take(&self) -> Option<E> {
        self.slot.lock().unwrap_or_else(|p| p.into_inner()).take()
    }
    fn callback(&self) -> Result<(), String> {
        let mut slot = self.slot.lock().unwrap_or_else(|p| p.into_inner());
        if slot.is_some() {
            return Err("OCF original interruption retained".into());
        }
        if let Err(error) = (self.check)() {
            *slot = Some(error);
            return Err("OCF original interruption retained".into());
        }
        Ok(())
    }
}
struct Input {
    bytes: Arc<[u8]>,
    cursor: usize,
    position: Arc<AtomicU64>,
}
impl Read for Input {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = out.len().min(self.bytes.len().saturating_sub(self.cursor));
        out[..n].copy_from_slice(&self.bytes[self.cursor..self.cursor + n]);
        self.cursor += n;
        self.position.store(self.cursor as u64, Ordering::Release);
        Ok(n)
    }
}
impl Seek for Input {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let next = match from {
            SeekFrom::Start(n) => i128::from(n),
            SeekFrom::Current(n) => self.cursor as i128 + i128::from(n),
            SeekFrom::End(n) => self.bytes.len() as i128 + i128::from(n),
        };
        self.cursor = usize::try_from(next)
            .ok()
            .filter(|&n| n <= self.bytes.len())
            .ok_or_else(|| io::Error::other("OCF seek beyond exact body"))?;
        self.position.store(self.cursor as u64, Ordering::Release);
        Ok(self.cursor as u64)
    }
}
type ScanResult<C, O> = Result<
    Completed<<C as Control>::Permit, O>,
    Error<<C as Control>::Error, <C as Control>::Permit>,
>;
pub(crate) fn all<C: Control, O, V>(
    captured: CapturedOcf<C::Permit, O>,
    expected_columns: usize,
    budget: OcfReadBudget,
    control: &mut C,
    owned: OwnedCheck<C::Error>,
    mut visitor: V,
) -> ScanResult<C, O>
where
    V: FnMut(&RecordBatch, &mut C) -> Result<(), Cause<C::Error>>,
{
    if budget.batch_size != BATCH || captured.guards.row.is_none() {
        return Err(captured.fail(Cause::Unsupported(
            "all-record scanner requires prior family/row admission",
        )));
    }
    if let Err(cause) = super::admission::checkpoint(control, &owned) {
        return Err(captured.fail(cause));
    }
    // EVERYTHING from the first Arc/closure/reader constructor below is covered
    // by the SAME prior row permit, including any String returned on failure.
    let first = First {
        check: owned,
        slot: Arc::new(Mutex::new(None)),
    };
    let position = Arc::new(AtomicU64::new(0));
    let callback = First {
        check: Arc::clone(&first.check),
        slot: Arc::clone(&first.slot),
    };
    let input = Input {
        bytes: Arc::clone(&captured.source),
        cursor: 0,
        position: Arc::clone(&position),
    };
    #[cfg(test)]
    instrumentation::entry();
    // None and no projection: all writer columns, full datum scan. No extra
    // arrow_schema() call or free duplicate schema construction is performed.
    let created = read_batches(input, captured.inspection(), budget, None, move || {
        callback.callback()
    });
    if let Some(e) = first.take() {
        drop(created);
        return Err(captured.fail(Cause::Interrupted(e)));
    }
    let mut reader = match created {
        Ok(r) => r,
        Err(s) => return Err(captured.fail(Cause::Invalid(s))),
    };
    let mut observed = Observation {
        rows: 0,
        batches: 0,
        physical_eof: 0,
    };
    let failed = loop {
        if let Err(e) = control.checkpoint() {
            break Some(Cause::Interrupted(e));
        }
        // Reader can already be finished after its final flush. Its callback
        // is then not invoked by next(None); owned liveness is still required.
        if let Err(error) = (first.check)() {
            break Some(Cause::Interrupted(error));
        }
        let next = reader.next();
        // A swallowed callback error or an EOF caused by interruption MUST NOT
        // be mistaken for Complete. Inspect before classifying Err AND None.
        if let Some(e) = first.take() {
            drop(next);
            break Some(Cause::Interrupted(e));
        }
        match next {
            Some(Ok(batch)) => {
                if batch.num_columns() != expected_columns
                    || batch.num_rows() == 0
                    || batch.num_rows() > BATCH
                {
                    break Some(Cause::Invalid(
                        "output shape differs from admitted family".into(),
                    ));
                }
                observed.rows += batch.num_rows() as u64;
                observed.batches += 1;
                if observed.rows > captured.inspection().total_rows
                    || observed.batches > captured.inspection().total_rows.div_ceil(BATCH as u64)
                {
                    break Some(Cause::Invalid(
                        "observed totals exceed admitted envelope".into(),
                    ));
                }
                if let Err(e) = visitor(&batch, control) {
                    break Some(e);
                }
                drop(batch);
            }
            Some(Err(e)) => break Some(Cause::Invalid(e.to_string())),
            None => break None,
        }
    };
    drop(reader); // drop decoder/schema/blocks BEFORE the same prior guard
    if let Some(e) = failed {
        return Err(captured.fail(e));
    }
    if let Some(e) = first.take() {
        return Err(captured.fail(Cause::Interrupted(e)));
    }
    observed.physical_eof = position.load(Ordering::Acquire);
    if observed.rows != captured.inspection().total_rows
        || observed.physical_eof != captured.source.len() as u64
    {
        return Err(captured.fail(Cause::Invalid("decoded count/exact EOF mismatch".into())));
    }
    if let Err(e) = control.checkpoint() {
        return Err(captured.fail(Cause::Interrupted(e)));
    }
    if let Err(error) = (first.check)() {
        return Err(captured.fail(Cause::Interrupted(error)));
    }
    drop(first);
    drop(position);
    Ok(Completed {
        capture: captured,
        observation: observed,
    })
}

#[cfg(test)]
pub(crate) mod instrumentation {
    use std::cell::Cell;
    thread_local! {static BUILDS:Cell<usize>=const{Cell::new(0)};}
    pub(crate) fn reset() {
        BUILDS.with(|c| c.set(0));
    }
    pub(crate) fn builds() -> usize {
        BUILDS.with(Cell::get)
    }
    pub(super) fn entry() {
        BUILDS.with(|c| c.set(c.get() + 1));
    }
}
