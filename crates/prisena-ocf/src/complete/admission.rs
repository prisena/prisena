//! Private exact-byte capture stage; no CompleteOcf or row authority is minted.
use crate::capture::{AdmittedInspection, CaptureAdmission, SchemaInput, inspect_admitted};
use crate::{OcfInspection, OcfOpenBudget};
use prisena_json::JsonStats;
use std::io::Cursor;
use std::sync::Arc;

/// Caller-owned current ledger. A granted permit covers its declared working
/// allowance BEFORE any constructor; dropping it releases that SAME allowance.
/// Callback allocations/errors and the input Arc need their own covering owners.
/// This interface creates no extra Query pool capacity or source authority.
pub trait Control {
    type Error: Send + 'static;
    type Permit;
    fn checkpoint(&mut self) -> Result<(), Self::Error>;
    fn reserve_working(&mut self, bytes: u64) -> Result<Self::Permit, Self::Error>;
}
pub type OwnedCheck<E> = Arc<dyn Fn() -> Result<(), E> + Send + Sync + 'static>;
pub(crate) fn checkpoint<C: Control>(
    control: &mut C,
    owned: &OwnedCheck<C::Error>,
) -> Result<(), Cause<C::Error>> {
    control.checkpoint().map_err(Cause::Interrupted)?;
    owned().map_err(Cause::Interrupted)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Cause<E> {
    Interrupted(E),
    Resource(E),
    Invalid(String),
    Unsupported(&'static str),
}
// Each permit is moved, not re-reserved. The registry lives outside inner
// capture so a constructor's String error can escape only WITH its prior owner.
pub(crate) struct Guards<P> {
    pub _wrapper: Option<P>,
    pub header: Option<P>,
    pub schema_retained: Option<P>,
    pub schema_temporary: Option<P>,
    pub row: Option<P>,
    #[cfg(feature = "complete-native-deflate")]
    pub codec_error: Option<P>,
}
impl<P> Default for Guards<P> {
    fn default() -> Self {
        Self {
            _wrapper: None,
            header: None,
            schema_retained: None,
            schema_temporary: None,
            row: None,
            #[cfg(feature = "complete-native-deflate")]
            codec_error: None,
        }
    }
}
pub(crate) struct Error<E, P> {
    pub cause: Cause<E>,
    // Field order: owned cause/String is destroyed BEFORE its prior permits.
    pub _guards: Guards<P>,
}
impl<E: std::fmt::Debug, P> std::fmt::Debug for Error<E, P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.cause.fmt(f)
    }
}
pub(crate) struct HeaderReceipt {
    pub _requested: usize,
}
pub(crate) struct SchemaReceipt {
    pub _requested: super::capture_costs::SchemaCosts,
}
pub(crate) struct CapturedOcf<P, O> {
    pub source: Arc<[u8]>,
    pub source_owner: O,
    pub admitted: AdmittedInspection<HeaderReceipt, SchemaReceipt>,
    #[cfg(feature = "complete-native-deflate")]
    pub codec_receipt: Option<super::deflate_prepass::Receipt>,
    // All captured buffers are destroyed before the permits.
    pub guards: Guards<P>,
}
impl<P, O> CapturedOcf<P, O> {
    pub(crate) fn inspection(&self) -> &OcfInspection {
        &self.admitted.inspection
    }
    pub(crate) fn fail<E>(self, cause: Cause<E>) -> Error<E, P> {
        let Self {
            source,
            source_owner,
            admitted,
            #[cfg(feature = "complete-native-deflate")]
                codec_receipt: _,
            guards,
        } = self;
        // Error has no borrowed decoder/source data; its owned cause and all
        // original prior charges survive independently of these capture owners.
        drop(admitted);
        drop(source);
        drop(source_owner);
        Error {
            cause,
            _guards: guards,
        }
    }
}

// Bind the already-owned source to its covering owner IMMEDIATELY, including
// checkpoint/profile/refusal exits before any CapturedOcf exists. Function
// parameters alone drop in reverse order; this field order releases bytes first.
struct ExactSource<O> {
    bytes: Arc<[u8]>,
    owner: O,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CodecPolicy {
    NullOnly,
    #[cfg(feature = "complete-native-deflate")]
    NativeNullOrDeflate,
}
struct Current<'a, C: Control> {
    control: &'a mut C,
    owned: &'a OwnedCheck<C::Error>,
    first: Option<Cause<C::Error>>,
    guards: Guards<C::Permit>,
    max_source_bytes: usize,
    codec_policy: CodecPolicy,
    #[cfg(feature = "complete-native-deflate")]
    exact_source: &'a [u8],
    #[cfg(feature = "complete-native-deflate")]
    codec_receipt: Option<super::deflate_prepass::Receipt>,
}
impl<C: Control> Current<'_, C> {
    fn refuse<T>(&mut self, error: Cause<C::Error>) -> Result<T, String> {
        if self.first.is_none() {
            self.first = Some(error);
        }
        Err("OCF current capture admission refused".to_owned())
    }
    fn reserve_working(&mut self, bytes: usize) -> Result<C::Permit, String> {
        match self.control.reserve_working(bytes as u64) {
            Ok(permit) => Ok(permit),
            Err(error) => self.refuse(Cause::Resource(error)),
        }
    }
}
impl<C: Control> CaptureAdmission for Current<'_, C> {
    type HeaderPermit = HeaderReceipt;
    type SchemaPermit = SchemaReceipt;
    fn checkpoint(&mut self) -> Result<(), String> {
        if self.first.is_some() {
            return Err("OCF current capture admission refused".to_owned());
        }
        if let Err(error) = self.control.checkpoint() {
            return self.refuse(Cause::Interrupted(error));
        }
        if let Err(error) = (self.owned)() {
            return self.refuse(Cause::Interrupted(error));
        }
        Ok(())
    }
    fn before_header(
        &mut self,
        file_size: u64,
        budget: &OcfOpenBudget,
    ) -> Result<Self::HeaderPermit, String> {
        if file_size > self.max_source_bytes as u64 {
            return self.refuse(Cause::Unsupported("complete-capture exact body limit"));
        }
        let costs = match super::capture_costs::header(budget, file_size) {
            Ok(costs) => costs,
            Err(_) => return self.refuse(Cause::Unsupported("capture header layout overflow")),
        };
        let working = self.reserve_working(costs.all)?;
        self.guards.header = Some(working);
        Ok(HeaderReceipt {
            _requested: costs.all,
        })
    }
    fn before_schema(
        &mut self,
        input: SchemaInput<'_>,
        stats: JsonStats,
        budget: &OcfOpenBudget,
    ) -> Result<Self::SchemaPermit, String> {
        if input.compression != "null" {
            if self.codec_policy == CodecPolicy::NullOnly {
                return self.refuse(Cause::Unsupported("capture profile requires null codec"));
            }
            if input.compression != "deflate" {
                return self.refuse(Cause::Unsupported(
                    "native complete profile permits null or deflate only",
                ));
            }
        }
        if input
            .metadata
            .iter()
            .any(|m| m.key == "avro.codec.compression_level")
        {
            return self.refuse(Cause::Unsupported(
                "compression-level metadata outside null profile",
            ));
        }
        if input.blocks.iter().any(|b| b.record_count == 0) {
            return self.refuse(Cause::Unsupported("zero-record data block"));
        }
        if input.declared_rows > 4096 {
            return self.refuse(Cause::Unsupported("capture profile declared row total"));
        }
        #[cfg(feature = "complete-native-deflate")]
        if input.compression == "deflate" {
            let mut receipt = super::deflate_prepass::Receipt::default();
            for block in input.blocks {
                self.checkpoint()?;
                let begin = usize::try_from(block.payload_offset).ok();
                let end = block
                    .payload_offset
                    .checked_add(block.stored_bytes)
                    .and_then(|n| usize::try_from(n).ok());
                let Some(payload) = begin
                    .zip(end)
                    .and_then(|(a, b)| self.exact_source.get(a..b))
                else {
                    return self.refuse(Cause::Unsupported(
                        "Deflate payload outside exact captured source",
                    ));
                };
                if receipt.calls >= 32768 {
                    return self.refuse(Cause::Unsupported("Deflate aggregate call ceiling"));
                }
                let limits = super::deflate_prepass::Limits {
                    max_output: (4 * 1024 * 1024 - receipt.total_decoded).min(1024 * 1024),
                    max_calls: (32768 - receipt.calls).min(8192),
                };
                let fact = match super::deflate_prepass::check(
                    payload,
                    limits,
                    self.control,
                    self.owned,
                ) {
                    Ok(p) => p.into_fact(),
                    Err(e) => {
                        let (cause, prior) = e.into_parts();
                        self.guards.codec_error = prior;
                        return self.refuse(cause);
                    }
                };
                if fact.backend != super::deflate_prepass::Backend::NativeZlibRs066Aarch64
                    || fact.stored != payload.len()
                {
                    return self.refuse(Cause::Unsupported(
                        "Deflate receipt does not match admitted payload/backend",
                    ));
                }
                receipt.blocks += 1;
                receipt.calls += fact.calls;
                receipt.total_decoded = match receipt.total_decoded.checked_add(fact.decoded) {
                    Some(n) if n <= 4 * 1024 * 1024 => n,
                    _ => {
                        return self
                            .refuse(Cause::Unsupported("Deflate aggregate decoded byte ceiling"));
                    }
                };
                receipt.max_decoded = receipt.max_decoded.max(fact.decoded);
            }
            self.codec_receipt = Some(receipt);
        }
        let costs = match super::capture_costs::schema(stats, budget) {
            Ok(costs) => costs,
            Err(_) => return self.refuse(Cause::Unsupported("capture schema layout overflow")),
        };
        // Prior WORKING reservations cover all constructors, including a graph
        // later refused by the separate retained-evidence policy. Comparing a
        // conservative working upper bound to that final-size cap would reject
        // legitimate schemas without improving allocation admission.
        let retained = self.reserve_working(costs.resident)?;
        self.guards.schema_retained = Some(retained);
        let temporary = self.reserve_working(costs.temporary)?;
        self.guards.schema_temporary = Some(temporary);
        // Reservation may run caller code or wait for resources. Recheck both
        // liveness sources immediately BEFORE the following Value constructor.
        // This belongs to private Current, leaving legacy inspect trace intact.
        self.checkpoint()?;
        Ok(SchemaReceipt { _requested: costs })
    }
}

/// The exact Arc's existing owner covers captured source bytes once. This
/// function covers only new parsing/capture owners in the SAME caller ledger.
type CaptureResult<C, O> = Result<
    CapturedOcf<<C as Control>::Permit, O>,
    Error<<C as Control>::Error, <C as Control>::Permit>,
>;

pub(crate) fn capture_stage<C: Control, O>(
    source: Arc<[u8]>,
    source_owner: O,
    budget: &OcfOpenBudget,
    control: &mut C,
    owned: OwnedCheck<C::Error>,
) -> CaptureResult<C, O> {
    capture_stage_policy(
        source,
        source_owner,
        budget,
        control,
        owned,
        CodecPolicy::NullOnly,
    )
}
#[cfg(feature = "complete-native-deflate")]
pub(crate) fn capture_native_stage<C: Control, O>(
    source: Arc<[u8]>,
    source_owner: O,
    budget: &OcfOpenBudget,
    control: &mut C,
    owned: OwnedCheck<C::Error>,
) -> CaptureResult<C, O> {
    capture_stage_policy(
        source,
        source_owner,
        budget,
        control,
        owned,
        CodecPolicy::NativeNullOrDeflate,
    )
}
fn capture_stage_policy<C: Control, O>(
    source: Arc<[u8]>,
    source_owner: O,
    budget: &OcfOpenBudget,
    control: &mut C,
    owned: OwnedCheck<C::Error>,
    codec_policy: CodecPolicy,
) -> CaptureResult<C, O> {
    let source = ExactSource {
        bytes: source,
        owner: source_owner,
    };
    let bare = |cause| Error {
        cause,
        _guards: Guards::default(),
    };
    control
        .checkpoint()
        .map_err(|error| bare(Cause::Interrupted(error)))?;
    owned().map_err(|error| bare(Cause::Interrupted(error)))?;
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return Err(bare(Cause::Unsupported(
            "complete OCF target has no admitted constructor profile",
        )));
    }
    if budget.max_header_bytes > 256 * 1024
        || budget.max_schema_nodes > 512
        || budget.max_schema_depth > 32
        || budget.max_string_bytes > 16 * 1024
        || budget.max_metadata_entries > 64
        || budget.max_blocks > 256
        || budget.max_total_records > 4096
        || budget.max_retained_bytes > 8 * 1024 * 1024
    {
        return Err(bare(Cause::Unsupported("complete-capture frozen profile")));
    }
    let wrapper = control
        .reserve_working(256)
        .map_err(|error| bare(Cause::Resource(error)))?;
    let mut current = Current {
        control,
        owned: &owned,
        first: None,
        max_source_bytes: 1024 * 1024,
        codec_policy,
        #[cfg(feature = "complete-native-deflate")]
        exact_source: source.bytes.as_ref(),
        #[cfg(feature = "complete-native-deflate")]
        codec_receipt: None,
        guards: Guards {
            _wrapper: Some(wrapper),
            ..Guards::default()
        },
    };
    let raw = inspect_admitted(
        &mut Cursor::new(source.bytes.as_ref()),
        source.bytes.len() as u64,
        budget,
        &mut current,
    );
    if let Some(cause) = current.first.take() {
        drop(raw); // String bridge dies while registry still retains all prior owners.
        return Err(Error {
            cause,
            _guards: current.guards,
        });
    }
    #[cfg(feature = "complete-native-deflate")]
    let codec_receipt = current.codec_receipt;
    let guards = current.guards;
    match raw {
        Ok(admitted) => Ok(CapturedOcf {
            source: source.bytes,
            source_owner: source.owner,
            admitted,
            #[cfg(feature = "complete-native-deflate")]
            codec_receipt,
            guards,
        }),
        Err(message) => Err(Error {
            cause: Cause::Invalid(message),
            _guards: guards,
        }),
    }
}
