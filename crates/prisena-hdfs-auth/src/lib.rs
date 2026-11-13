//! Native-only HDFS configuration/keytab authentication adapter.
//! No filesystem, profile, ambient credential, resolver, socket, JVM or MIT API.
#![forbid(unsafe_code)]

// The reviewed parser's unused metadata accessors remain unchanged and private.
#[allow(
    dead_code,
    reason = "retain the exact reviewed production parser interface"
)]
mod keytab;

mod acquisition_io;
pub use acquisition_io::AcquisitionIo;
pub mod reader_supply;

use core::fmt;
use krb5::checked::CheckedServiceCredential;
use krb5::host::{
    AcquisitionProgress, AcquisitionRequest, AllocationKind, ClientKey, CredentialFacts,
    HostAcquisition, HostFailure, HostFunding, HostIo, ServiceSet,
};
use prisena_hdfs_contract::{HdfsConnectionConfigV1, Principal, ServiceBinding};
use std::time::{Duration, Instant};

/// Selected binding count is independent of deduplicated service identities.
pub const MAX_SELECTED_BINDINGS: usize = 65;
/// Separate identity/list preparation payment, not the provider's16MiB payment.
/// Both payments and actual caller objects belong in original Job/aggregate limits.
pub const PREPARATION_RESERVATION_BYTES: usize = 256 * 1024;

/// Native-only fixed failures. No source path, principal, key or peer text escapes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthFailure {
    /// The complete borrowed strict keytab format was refused.
    KeytabFormat,
    /// Configuration identity cannot enter the selected provider/keytab cohort.
    IdentityShape,
    /// A matching text identity has a name-type field other than ordinary type1.
    ClientNameType,
    /// The complete keytab has no exact configured client identity.
    ClientMissing,
    /// Matching entries contain no nonzero current key version.
    CurrentVersionMissing,
    /// The highest matching key version has no enctype20 member.
    CurrentKeyMissing,
    /// More than one enctype20 entry exists at the current matching version.
    CurrentKeyAmbiguous,
    /// The current enctype20 key is not exactly32 bytes.
    CurrentKeyShape,
    /// The exact already-authorized native binding subset is empty or oversized.
    ServiceCount,
    /// A subset binding is not exactly a member of this immutable config.
    ServiceNotConfigured,
    /// Preparation payment was refused; no owned identity copies were made.
    PreparationFunding,
    /// A preassigned operation limit is invalid before acquisition.
    OperationLimits,
    /// This preparation already attempted its one original acquisition.
    AlreadyStarted,
    /// The checked provider's fixed classification; never its raw error chain.
    Provider(HostFailure),
}
impl fmt::Display for AuthFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::KeytabFormat => "HDFS keytab format",
            Self::IdentityShape => "HDFS authentication identity shape",
            Self::ClientNameType => "HDFS keytab client name type",
            Self::ClientMissing => "HDFS keytab configured client missing",
            Self::CurrentVersionMissing => "HDFS keytab current version missing",
            Self::CurrentKeyMissing => "HDFS keytab current enctype20 key missing",
            Self::CurrentKeyAmbiguous => "HDFS keytab current enctype20 key ambiguous",
            Self::CurrentKeyShape => "HDFS keytab current enctype20 key dimensions",
            Self::ServiceCount => "HDFS authentication service count",
            Self::ServiceNotConfigured => "HDFS authentication service is not configured",
            Self::PreparationFunding => "HDFS authentication preparation funding",
            Self::OperationLimits => "HDFS authentication operation limits",
            Self::AlreadyStarted => "HDFS authentication preparation already used",
            Self::Provider(_) => "HDFS checked authentication failed",
        })
    }
}
impl std::error::Error for AuthFailure {}
/// Native result with a fixed error type.
pub type AuthResult<T> = core::result::Result<T, AuthFailure>;

/// Safe selection facts, not proof of remote authentication or a committed Binding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KeyConfirmation {
    /// Complete original borrowed raw length, already strictly validated.
    pub raw_bytes: usize,
    /// Number of all fully validated live records, including unused identities.
    pub inventory_entries: usize,
    /// Current selected nonzero KVNO; never a fixture constant.
    pub current_kvno: u32,
    /// Zero-based selected live-entry ordinal within the complete source.
    pub selected_ordinal: usize,
    /// Actual selected enctype20, observed before acquisition.
    pub enctype: i32,
    /// Actual selected key length32, observed before acquisition.
    pub key_bytes: usize,
}
struct SelectedKey<'key> {
    bytes: &'key [u8],
    confirmation: KeyConfirmation,
}

/// Immutable preassigned limits; copying them grants no new operation budget.
#[derive(Clone, Copy, Debug)]
pub struct AcquisitionLimits {
    /// Original monotonic operation deadline, including preparation/queue time.
    pub deadline: Instant,
    /// Remaining original exchange allowance, at most provider ceiling73.
    pub max_exchanges: usize,
    /// Remaining original logical request+reply byte allowance, at most16MiB.
    pub max_logical_bytes: u64,
    /// Explicit nonrenewable requested lifetime, whole seconds1..86400.
    pub lifetime: Duration,
}

/// Native prepared owner. It lends the selected key directly from the caller's
/// vault-owned raw bytes. It does not copy keys, acquire authority or perform IO.
/// Provider Principal/list copies retain this preparation payment through Drop.
/// The caller owns and pays the raw keytab/config/subset source lifetimes.
pub struct PreparedAuth<'config, 'key, P> {
    client: krb5::Principal,
    unique_services: Vec<krb5::Principal>,
    selected: [Option<&'config ServiceBinding>; MAX_SELECTED_BINDINGS],
    selected_to_unique: [u8; MAX_SELECTED_BINDINGS],
    selected_count: usize,
    selected_key: SelectedKey<'key>,
    started: bool,
    _preparation_payment: P,
}
impl<'config, 'key, P> PreparedAuth<'config, 'key, P> {
    /// The actual selected metadata; no long-term key/source byte getter exists.
    pub fn key_confirmation(&self) -> KeyConfirmation {
        self.selected_key.confirmation
    }
    /// Number of exact native endpoint/service bindings in the original subset.
    pub fn selected_count(&self) -> usize {
        self.selected_count
    }
    /// Number of unique named services for AS/TGS; explicit sharing is deduplicated.
    pub fn unique_service_count(&self) -> usize {
        self.unique_services.len()
    }
    /// Create a single-use provider owner. Caller keeps this owner outside the
    /// cancellable run future, then actually closes/joins IO before dropping it.
    /// IO must be wrapped in AcquisitionIo; it retains the original IO owner
    /// and enforces the selected AS preauthentication no-retry policy.
    pub fn begin<'owner, I: HostIo, F: HostFunding>(
        &'owner mut self,
        io: &'owner AcquisitionIo<I>,
        funding: &'owner F,
        limits: AcquisitionLimits,
    ) -> AuthResult<AuthAcquisition<'owner, 'config, I, F>> {
        if self.started {
            return Err(AuthFailure::AlreadyStarted);
        }
        self.started = true;
        validate_limits(limits)?;
        let provider = HostAcquisition::new(
            AcquisitionRequest {
                client_key: ClientKey {
                    principal: &self.client,
                    enctype: 20,
                    bytes: self.selected_key.bytes,
                    kvno: self.selected_key.confirmation.current_kvno,
                },
                services: &self.unique_services,
                deadline: limits.deadline,
                max_exchanges: limits.max_exchanges,
                max_logical_bytes: limits.max_logical_bytes,
                lifetime: limits.lifetime,
            },
            io,
            funding,
        )
        .map_err(AuthFailure::Provider)?;
        Ok(AuthAcquisition {
            provider,
            selected: self.selected,
            selected_to_unique: self.selected_to_unique,
            selected_count: self.selected_count,
            unique_count: self.unique_services.len(),
            confirmation: self.selected_key.confirmation,
        })
    }
}

/// Native wrapper retaining the actual provider work owner and its private TGT.
/// A dropped run future does not drop this owner or its preparation borrow.
pub struct AuthAcquisition<'owner, 'config, I: HostIo, F: HostFunding> {
    provider: HostAcquisition<'owner, AcquisitionIo<I>, F>,
    selected: [Option<&'config ServiceBinding>; MAX_SELECTED_BINDINGS],
    selected_to_unique: [u8; MAX_SELECTED_BINDINGS],
    selected_count: usize,
    unique_count: usize,
    confirmation: KeyConfirmation,
}
impl<'config, I: HostIo, F: HostFunding> AuthAcquisition<'_, 'config, I, F> {
    /// Actual provider logical progress without resetting or refunding it.
    pub fn progress(&self) -> AcquisitionProgress {
        self.provider.progress()
    }
    /// Fixed first-failure facts for the native Host's pause policy. This
    /// exposes no peer text, identities, keys or request/reply bytes.
    pub fn failure_diagnostic(&self) -> Option<krb5::host::FailureDiagnostic> {
        self.provider.failure_diagnostic()
    }
    /// Async actual acquisition, no blocking task/timeout facade. The output
    /// retains only checked exact service credentials, never keytab or TGT.
    pub async fn run(&mut self) -> AuthResult<AuthServiceSet<'config, F::Permit>> {
        let provider = self.provider.run().await.map_err(AuthFailure::Provider)?;
        if provider.len() != self.unique_count {
            return Err(AuthFailure::Provider(HostFailure::Protocol));
        }
        Ok(AuthServiceSet {
            provider,
            selected: self.selected,
            selected_to_unique: self.selected_to_unique,
            selected_count: self.selected_count,
            confirmation: self.confirmation,
        })
    }
}

/// Service-only issued owner. It borrows immutable non-secret config bindings,
/// without borrowing PreparedAuth or the raw keytab/long-term key source.
/// Each checked credential and collection retains its provider payment.
pub struct AuthServiceSet<'config, P> {
    provider: ServiceSet<P>,
    selected: [Option<&'config ServiceBinding>; MAX_SELECTED_BINDINGS],
    selected_to_unique: [u8; MAX_SELECTED_BINDINGS],
    selected_count: usize,
    confirmation: KeyConfirmation,
}
impl<'config, P> AuthServiceSet<'config, P> {
    /// Move the actual service-only provider owners into a delivery owner.
    /// No key/ticket is cloned, no payment is recreated, and no acquisition or
    /// raw keytab/TGT owner survives this conversion. The caller independently
    /// retains its immutable native configuration/source correlation. Losing
    /// the borrowed config accessors does not create broader service authority.
    pub fn into_owned(self) -> OwnedAuthServices<P> {
        OwnedAuthServices {
            provider: self.provider,
            selected_to_unique: self.selected_to_unique,
            selected_count: self.selected_count,
            confirmation: self.confirmation,
        }
    }
    /// Count of exact selected bindings, including explicit shared named services.
    pub fn len(&self) -> usize {
        self.selected_count
    }
    /// Successful sets are never empty.
    pub fn is_empty(&self) -> bool {
        self.selected_count == 0
    }
    /// Exact configured binding at the original native subset ordinal.
    pub fn binding(&self, ordinal: usize) -> Option<&'config ServiceBinding> {
        self.selected
            .get(ordinal)
            .copied()
            .flatten()
            .filter(|_| ordinal < self.selected_count)
    }
    /// Immutable checked service handle, without raw Credentials/key access.
    /// Creating/retaining a context/token needs its independent caller lease.
    pub fn credential(&self, ordinal: usize) -> Option<&CheckedServiceCredential> {
        if ordinal >= self.selected_count {
            return None;
        }
        self.provider
            .get(usize::from(self.selected_to_unique[ordinal]))
    }
    /// Actual service dimensions, not requested flags or authentication fiction.
    pub fn facts(&self, ordinal: usize) -> Option<CredentialFacts> {
        if ordinal >= self.selected_count {
            return None;
        }
        self.provider
            .service_facts(usize::from(self.selected_to_unique[ordinal]))
    }
    /// Safe actual dimensions of the private, already retired TGT.
    pub fn tgt_facts(&self) -> CredentialFacts {
        self.provider.tgt_facts()
    }
    /// Safe original current-key selection facts.
    pub fn key_confirmation(&self) -> KeyConfirmation {
        self.confirmation
    }
    /// Actual provider logical counts; these are not socket bytes or RSS.
    pub fn progress(&self) -> AcquisitionProgress {
        self.provider.progress()
    }
}

/// Move-only original service output for a native Host delivery. Its provider
/// collection and every credential keep their original payments until actual
/// zeroize/free. This owns no Config, keytab, TGT, resolver or refresh method.
pub struct OwnedAuthServices<P> {
    provider: ServiceSet<P>,
    selected_to_unique: [u8; MAX_SELECTED_BINDINGS],
    selected_count: usize,
    confirmation: KeyConfirmation,
}
impl<P> OwnedAuthServices<P> {
    pub fn len(&self) -> usize {
        self.selected_count
    }
    pub fn is_empty(&self) -> bool {
        self.selected_count == 0
    }
    /// The caller still checks original Job/Binding/Generation and issuer/local
    /// validity before each use. This borrow neither copies nor renews a key.
    pub fn credential(&self, ordinal: usize) -> Option<&CheckedServiceCredential> {
        if ordinal >= self.selected_count {
            return None;
        }
        self.provider
            .get(usize::from(self.selected_to_unique[ordinal]))
    }
    pub fn facts(&self, ordinal: usize) -> Option<CredentialFacts> {
        if ordinal >= self.selected_count {
            return None;
        }
        self.provider
            .service_facts(usize::from(self.selected_to_unique[ordinal]))
    }
    pub fn key_confirmation(&self) -> KeyConfirmation {
        self.confirmation
    }
    pub fn progress(&self) -> AcquisitionProgress {
        self.provider.progress()
    }
}

/// Native keytab import admission without acquisition, service selection or
/// owned key copies. The caller owns the complete borrowed bytes and the
/// independently confirmed explicit client. Returned facts grant no authority.
pub fn confirm_keytab(client: &Principal, raw_keytab: &[u8]) -> AuthResult<KeyConfirmation> {
    validate_principal(client, true)?;
    select_current_key(raw_keytab, client).map(|selected| selected.confirmation)
}

/// Complete validation precedes every library-owned principal/list allocation.
/// `authorized_subset` must already be granted by the native operation's exact
/// Connection Revision/Binding/Generation; membership alone grants no authority.
pub fn prepare<'config, 'key, F: HostFunding>(
    config: &'config HdfsConnectionConfigV1,
    raw_keytab: &'key [u8],
    authorized_subset: &[&'config ServiceBinding],
    funding: &F,
) -> AuthResult<PreparedAuth<'config, 'key, F::Permit>> {
    validate_principal(config.client_principal(), true)?;
    if authorized_subset.is_empty() || authorized_subset.len() > MAX_SELECTED_BINDINGS {
        return Err(AuthFailure::ServiceCount);
    }
    let mut selected = [None; MAX_SELECTED_BINDINGS];
    let mut unique = [None; MAX_SELECTED_BINDINGS];
    let mut map = [0u8; MAX_SELECTED_BINDINGS];
    let mut unique_count = 0usize;
    for (index, binding) in authorized_subset.iter().copied().enumerate() {
        if !configured(config, binding) {
            return Err(AuthFailure::ServiceNotConfigured);
        }
        validate_principal(binding.principal(), false)?;
        selected[index] = Some(binding);
        let existing = unique[..unique_count]
            .iter()
            .position(|old: &Option<&ServiceBinding>| {
                old.is_some_and(|old| old.principal() == binding.principal())
            });
        let ordinal = match existing {
            Some(ordinal) => ordinal,
            None => {
                unique[unique_count] = Some(binding);
                unique_count += 1;
                unique_count - 1
            }
        };
        map[index] = u8::try_from(ordinal).map_err(|_| AuthFailure::ServiceCount)?;
    }
    // The strict parser consumes the full input before exposing any entry.
    let key = select_current_key(raw_keytab, config.client_principal())?;
    let payment = funding
        .reserve(AllocationKind::Working, PREPARATION_RESERVATION_BYTES)
        .map_err(|_| AuthFailure::PreparationFunding)?;
    let client = to_provider_principal(config.client_principal());
    let mut services = Vec::new();
    services
        .try_reserve_exact(unique_count)
        .map_err(|_| AuthFailure::PreparationFunding)?;
    for binding in unique[..unique_count].iter().flatten() {
        services.push(to_provider_principal(binding.principal()));
    }
    Ok(PreparedAuth {
        client,
        unique_services: services,
        selected,
        selected_to_unique: map,
        selected_count: authorized_subset.len(),
        selected_key: key,
        started: false,
        _preparation_payment: payment,
    })
}
fn configured(config: &HdfsConnectionConfigV1, binding: &ServiceBinding) -> bool {
    binding == config.namenode()
        || config
            .datanode_mappings()
            .iter()
            .any(|mapping| mapping.service() == binding)
}
fn validate_principal(principal: &Principal, client: bool) -> AuthResult<()> {
    if principal.realm().len() > keytab::MAX_TEXT_BYTES
        || !principal.realm().is_ascii()
        || principal
            .components()
            .any(|part| part.len() > keytab::MAX_TEXT_BYTES)
        || principal
            .components()
            .next()
            .is_none_or(|part| part == "krbtgt" || part == "WELLKNOWN")
        || (!client && principal.components().len() != 2)
    {
        return Err(AuthFailure::IdentityShape);
    }
    Ok(())
}
fn to_provider_principal(principal: &Principal) -> krb5::Principal {
    // The config already holds decoded structured identity. Never parse its
    // canonical spelling with the provider's unsupported escape parser.
    krb5::Principal::new(1, principal.components(), principal.realm())
}
fn validate_limits(limits: AcquisitionLimits) -> AuthResult<()> {
    if limits.max_exchanges == 0
        || limits.max_exchanges > krb5::host::MAX_EXCHANGES
        || limits.max_logical_bytes == 0
        || limits.max_logical_bytes > 16 * 1024 * 1024
        || limits.lifetime.subsec_nanos() != 0
        || !(1..=86400).contains(&limits.lifetime.as_secs())
    {
        return Err(AuthFailure::OperationLimits);
    }
    Ok(())
}
fn same_client(view: &keytab::KeytabPrincipalView<'_>, expected: &Principal) -> bool {
    view.realm() == expected.realm()
        && view.component_count() == expected.components().len()
        && expected
            .components()
            .enumerate()
            .all(|(index, part)| view.component(index) == Some(part))
}
fn select_current_key<'key>(raw: &'key [u8], client: &Principal) -> AuthResult<SelectedKey<'key>> {
    let inventory = keytab::parse_keytab_v2(raw).map_err(|_| AuthFailure::KeytabFormat)?;
    let mut matched = false;
    let mut current = 0u32;
    for ordinal in 0..inventory.entry_count() {
        let entry = inventory.entry(ordinal).ok_or(AuthFailure::KeytabFormat)?;
        let principal = entry.principal();
        if !same_client(&principal, client) {
            continue;
        }
        if principal.name_type_bits() != 1 {
            return Err(AuthFailure::ClientNameType);
        }
        matched = true;
        current = current.max(entry.effective_kvno());
    }
    if !matched {
        return Err(AuthFailure::ClientMissing);
    }
    if current == 0 {
        return Err(AuthFailure::CurrentVersionMissing);
    }
    let mut selected = None;
    for ordinal in 0..inventory.entry_count() {
        let entry = inventory.entry(ordinal).ok_or(AuthFailure::KeytabFormat)?;
        let principal = entry.principal();
        if !same_client(&principal, client)
            || entry.effective_kvno() != current
            || entry.enctype_mit() != 20
        {
            continue;
        }
        if principal.name_type_bits() != 1 {
            return Err(AuthFailure::ClientNameType);
        }
        if entry.key_bytes().len() != 32 {
            return Err(AuthFailure::CurrentKeyShape);
        }
        if selected.is_some() {
            return Err(AuthFailure::CurrentKeyAmbiguous);
        }
        selected = Some(SelectedKey {
            bytes: entry.key_bytes(),
            confirmation: KeyConfirmation {
                raw_bytes: raw.len(),
                inventory_entries: inventory.entry_count(),
                current_kvno: current,
                selected_ordinal: ordinal,
                enctype: entry.enctype_mit(),
                key_bytes: entry.key_bytes().len(),
            },
        });
    }
    selected.ok_or(AuthFailure::CurrentKeyMissing)
}

#[cfg(test)]
mod defensive_tests;
