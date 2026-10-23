//! Native-zlib-rs-only, codec-only proof. It admits no Datum/Schema constructor,
//! records, format meaning, later Job, or source reopen. Caller retains exact
//! input/source owner; success contains only counters plus its SAME prior guard.
use super::admission::{Cause, Control, OwnedCheck};
use flate2::{Decompress, FlushDecompress, Status};
pub(crate) const NATIVE_STATE_BYTES: usize = 49_280;
pub(crate) const CHUNK: usize = 16 * 1024;
// Source-derived native fixed State+window, stack scratch, fixed String bridges.
// Includes stack conservatively although the System probe measures heap Layouts.
pub(crate) const WORKING_BYTES: usize = NATIVE_STATE_BYTES + CHUNK + 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Backend {
    NativeZlibRs066Aarch64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Fact {
    pub backend: Backend,
    pub stored: usize,
    pub decoded: usize,
    pub calls: usize,
}
pub(crate) struct Checked<P> {
    pub fact: Fact,
    _prior: P,
}
pub(crate) struct Failure<E, P> {
    pub cause: Cause<E>,
    _prior: Option<P>,
}
impl<P> Checked<P> {
    // State and scratch already died before this returned Fact. No owned data
    // remains; dropping the temporary prior permit here creates no row proof.
    pub(crate) fn into_fact(self) -> Fact {
        self.fact
    }
}
impl<E, P> Failure<E, P> {
    pub(crate) fn into_parts(self) -> (Cause<E>, Option<P>) {
        (self.cause, self._prior)
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Receipt {
    pub blocks: usize,
    pub total_decoded: usize,
    pub max_decoded: usize,
    pub calls: usize,
}
impl<E: std::fmt::Debug, P> std::fmt::Debug for Failure<E, P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.cause.fmt(f)
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub max_output: usize,
    pub max_calls: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_output: 1024 * 1024,
            max_calls: 8192,
        }
    }
}
fn live<C: Control>(c: &mut C, owned: &OwnedCheck<C::Error>) -> Result<(), Cause<C::Error>> {
    c.checkpoint().map_err(Cause::Interrupted)?;
    owned().map_err(Cause::Interrupted)
}
fn invalid<E>(s: &'static str) -> Cause<E> {
    Cause::Invalid(s.to_owned())
}
type CheckedResult<C> =
    Result<Checked<<C as Control>::Permit>, Failure<<C as Control>::Error, <C as Control>::Permit>>;
pub(crate) fn check<C: Control>(
    source: &[u8],
    limits: Limits,
    c: &mut C,
    owned: &OwnedCheck<C::Error>,
) -> CheckedResult<C> {
    let bare = |cause| Failure {
        cause,
        _prior: None,
    };
    live(c, owned).map_err(bare)?;
    // The explicit feature requires the actual supported-cohort build gate.
    // It cannot introspect arbitrary unified dependency features at runtime.
    if !cfg!(all(
        feature = "complete-native-deflate",
        target_os = "macos",
        target_arch = "aarch64"
    )) || source.len() > 1024 * 1024
        || limits.max_output > 1024 * 1024
        || limits.max_calls == 0
        || limits.max_calls > 8192
    {
        return Err(bare(Cause::Unsupported("native Deflate prepass profile")));
    }
    let prior = c
        .reserve_working(WORKING_BYTES as u64)
        .map_err(|e| bare(Cause::Resource(e)))?;
    let mut run = || -> Result<Fact, Cause<C::Error>> {
        live(c, owned)?;
        #[cfg(test)]
        instrumentation::entry();
        let mut state = Decompress::new(false);
        let mut scratch = [0u8; CHUNK];
        let mut calls = 0;
        let mut finish = false;
        loop {
            live(c, owned)?;
            if calls == limits.max_calls {
                return Err(Cause::Unsupported("Deflate prepass call ceiling"));
            }
            let consumed = usize::try_from(state.total_in())
                .map_err(|_| invalid("Deflate input counter overflow"))?;
            let produced = usize::try_from(state.total_out())
                .map_err(|_| invalid("Deflate output counter overflow"))?;
            if consumed > source.len() || produced > limits.max_output {
                return Err(invalid("Deflate counters exceed envelope"));
            }
            let input_end = source.len().min(consumed.saturating_add(CHUNK));
            // Finish requests only start when all remaining INPUT is supplied;
            // stay in Finish while draining a stream larger than output scratch.
            finish |= input_end == source.len();
            let output_len = (limits.max_output - produced).saturating_add(1).min(CHUNK);
            let status = state.decompress(
                &source[consumed..input_end],
                &mut scratch[..output_len],
                if finish {
                    FlushDecompress::Finish
                } else {
                    FlushDecompress::None
                },
            );
            calls += 1;
            live(c, owned)?;
            let status = status.map_err(|_| invalid("invalid Deflate stream"))?;
            let now_in = usize::try_from(state.total_in())
                .map_err(|_| invalid("Deflate input counter overflow"))?;
            let now_out = usize::try_from(state.total_out())
                .map_err(|_| invalid("Deflate output counter overflow"))?;
            if now_in > input_end
                || now_in < consumed
                || now_out < produced
                || now_out - produced > output_len
            {
                return Err(invalid("Deflate backend counter mismatch"));
            }
            if now_out > limits.max_output {
                return Err(Cause::Unsupported("Deflate decoded byte ceiling"));
            }
            if status == Status::StreamEnd {
                if now_in != source.len() {
                    return Err(invalid("Deflate trailing stored bytes"));
                }
                live(c, owned)?;
                return Ok(Fact {
                    backend: Backend::NativeZlibRs066Aarch64,
                    stored: now_in,
                    decoded: now_out,
                    calls,
                });
            }
            if now_in == consumed && now_out == produced {
                return Err(invalid("Deflate incomplete or nonprogressing stream"));
            }
        }
    };
    match run() {
        Ok(fact) => Ok(Checked {
            fact,
            _prior: prior,
        }),
        Err(cause) => Err(Failure {
            cause,
            _prior: Some(prior),
        }),
    }
}

#[cfg(test)]
pub(crate) mod instrumentation {
    use std::cell::Cell;
    thread_local! {static BUILDS:Cell<usize>=const{Cell::new(0)};}
    pub fn reset() {
        BUILDS.with(|c| c.set(0));
    }
    pub fn builds() -> usize {
        BUILDS.with(Cell::get)
    }
    pub(super) fn entry() {
        BUILDS.with(|c| c.set(c.get() + 1));
    }
}
