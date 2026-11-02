//! Service-only Reader import algorithm, with no IO or ambient authentication.
//!
//! The required original Host-controlled partition is supplied by the private
//! Reader runtime after its post-confinement inherited-FD grant. A local account
//! or anonymous successful payer is not that adapter. HD-13 still owns the actual
//! Host predebit/sender/reap caller; this leaf grants no application authority.

#![forbid(unsafe_code)]

use core::mem::size_of;
use krb5::Principal;
use krb5::checked::{CheckedServiceCredential, CheckedTime, ServiceCredentialParts};
use prisena_format_plugin_contract::hdfs_reader::{Correlation, MAX_ENDPOINTS};
use prisena_format_plugin_contract::hdfs_reader_supply::{
    Capsule, Credential, Expected, MAX_CAPSULE_BYTES,
};
use zeroize::Zeroize;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Used,
    Authority,
    Funding,
    Allocation,
    Frame,
    Identity,
    Credential,
}

/// Mandatory native composition seam; no default or success implementation.
/// Every admission debits the original Host-controlled partition (including its
/// 16 MiB Kerberos, 128 MiB Job and 256 MiB aggregate dimensions) before ownership.
/// The adapter must authenticate that partition and live original correlation,
/// cancellation/revocation/readiness/validity, retain unresolved obligations and
/// release only after actual remote/native retirement. An independent Reader
/// Core/global account, wire budget, callback count or exit is not this proof.
pub trait ReaderFunding {
    /// Independently owns its original debit. Forgetting the containing secret
    /// owner must retain that debit; a borrowed guard is not an owning payment.
    type Payment: Send + 'static;
    /// Recheck original live authority, exact funding partition and this nonce.
    fn checkpoint(&self, correlation: &Correlation, supply_nonce: &[u8; 32])
    -> Result<(), Failure>;
    /// Reserve the exact requested Rust layout quote, included in ALL dimensions.
    /// Actual private-FD/socket/task/platform owners require separate original
    /// payments. A mixed crypto root future stays in the Kerberos dimension.
    fn reserve_kerberos_owned(
        &self,
        correlation: &Correlation,
        supply_nonce: &[u8; 32],
        requested_bytes: usize,
    ) -> Result<Self::Payment, Failure>;
    /// One owning payment for a received secret frame, BEFORE backing
    /// allocation: `requested_bytes` includes its complete requested Rust owner
    /// and backing quote in live/Kerberos, while `frame_bytes` additionally
    /// enters the SAME original IPC-live dimension. It is already included in
    /// requested_bytes, not a second live-byte charge. The payment follows the
    /// actual SecretFrame through wipe/free, including partial receive/failure.
    fn reserve_kerberos_ipc_frame(
        &self,
        correlation: &Correlation,
        supply_nonce: &[u8; 32],
        requested_bytes: usize,
        frame_bytes: usize,
    ) -> Result<Self::Payment, Failure>;
}

/// Paid complete receive owner; no Debug, Clone or secret serialization.
/// Field order wipes and frees backing before retiring its real payment.
pub struct SecretFrame<P> {
    bytes: Vec<u8>,
    correlation: Correlation,
    supply_nonce: [u8; 32],
    local_deadline_ns: u64,
    _payment: P,
}
impl<P> Drop for SecretFrame<P> {
    fn drop(&mut self) {
        self.bytes.zeroize();
    }
}
impl<P> SecretFrame<P> {
    /// Caller reads only a bounded fixed length prefix first, then reserves here
    /// before reading a body. FD delivery/partial-read/drain rules remain native
    /// composition work; no general stream reader is hidden in this constructor.
    pub fn allocate<F: ReaderFunding<Payment = P>>(
        funding: &F,
        expected: Expected<'_>,
        complete_frame_bytes: usize,
    ) -> Result<Self, Failure> {
        if !(4..=MAX_CAPSULE_BYTES).contains(&complete_frame_bytes) {
            return Err(Failure::Frame);
        }
        funding.checkpoint(expected.bootstrap.correlation(), &expected.supply_nonce)?;
        let quote = size_of::<Self>()
            .checked_add(complete_frame_bytes)
            .ok_or(Failure::Funding)?;
        let payment = funding.reserve_kerberos_ipc_frame(
            expected.bootstrap.correlation(),
            &expected.supply_nonce,
            quote,
            complete_frame_bytes,
        )?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(complete_frame_bytes)
            .map_err(|_| Failure::Allocation)?;
        // Requested-layout qualification must bind the selected Rust allocator;
        // no capacity rounding/RSS assertion is inferred from this source check.
        if bytes.capacity() != complete_frame_bytes {
            return Err(Failure::Allocation);
        }
        bytes.resize(complete_frame_bytes, 0);
        Ok(Self {
            bytes,
            correlation: *expected.bootstrap.correlation(),
            supply_nonce: expected.supply_nonce,
            local_deadline_ns: expected.local_deadline_ns,
            _payment: payment,
        })
    }
    pub fn receive_storage(&mut self) -> &mut [u8] {
        &mut self.bytes
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Original immutable native identity, independent of capsule text. The canonical
/// spelling is compared to every exact structured part before provider entry.
#[derive(Clone, Copy)]
pub struct Identity<'a> {
    pub canonical: &'a str,
    pub principal: &'a Principal,
}

/// Exact original set selected by native authority, not learned from the frame.
pub struct OriginalSupply<'a> {
    pub expected: Expected<'a>,
    pub client: Identity<'a>,
    /// Same complete endpoint order as the frozen bootstrap. Explicitly shared
    /// services appear once per endpoint, preserving original finite membership.
    pub services: &'a [Identity<'a>],
}

/// One-use import state. Any attempted import burns the original nonce, including
/// a malformed or refused supply; this owner never refreshes/restarts the Job.
pub struct SupplySlot<'a> {
    original: OriginalSupply<'a>,
    consumed: bool,
}
impl<'a> SupplySlot<'a> {
    pub fn new(original: OriginalSupply<'a>) -> Result<Self, Failure> {
        if original.services.is_empty()
            || original.services.len() > MAX_ENDPOINTS
            || original.services.len() != original.expected.bootstrap.endpoints().len()
            || !canonical_matches(original.client)
            || original
                .services
                .iter()
                .copied()
                .any(|identity| !canonical_matches(identity))
        {
            return Err(Failure::Identity);
        }
        Ok(Self {
            original,
            consumed: false,
        })
    }

    /// Full binary/member/identity/DER/issuer preflight precedes first owned
    /// credential. `now_ns` and CheckedTime come from trusted native clocks;
    /// neither is a TTL reset. The frame's payment stays live during every copy.
    pub fn import<'funding, F: ReaderFunding>(
        &mut self,
        frame: &SecretFrame<F::Payment>,
        funding: &'funding F,
        now_ns: u64,
        now: CheckedTime,
    ) -> Result<ImportedServices<'funding, F>, Failure> {
        if self.consumed {
            return Err(Failure::Used);
        }
        self.consumed = true;
        let expected = self.original.expected;
        if frame.correlation != *expected.bootstrap.correlation()
            || frame.supply_nonce != expected.supply_nonce
            || frame.local_deadline_ns != expected.local_deadline_ns
        {
            return Err(Failure::Authority);
        }
        funding.checkpoint(expected.bootstrap.correlation(), &expected.supply_nonce)?;
        // Fixed borrowed-view backing belongs to this original crypto operation.
        // Complete stack/future/native layouts still require source qualification.
        let _preflight_payment = funding.reserve_kerberos_owned(
            expected.bootstrap.correlation(),
            &expected.supply_nonce,
            size_of::<Capsule<'_>>(),
        )?;
        let capsule = Capsule::preflight(frame.as_bytes(), expected, now_ns, now.seconds())
            .map_err(|_| Failure::Frame)?;
        let mut quote = size_of::<ImportedServices<'funding, F>>();
        for index in 0..capsule.len() {
            let member = capsule.member(index).ok_or(Failure::Frame)?;
            let service = self.original.services.get(index).ok_or(Failure::Identity)?;
            if member.client != self.original.client.canonical
                || member.service != service.canonical
                || i32::from(member.client_name_type) != self.original.client.principal.name_type
                || i32::from(member.service_name_type) != service.principal.name_type
            {
                return Err(Failure::Identity);
            }
            let parts = parts(member, self.original.client.principal, service.principal);
            CheckedServiceCredential::preflight(
                &parts,
                self.original.client.principal,
                service.principal,
                now,
            )
            .map_err(|_| Failure::Credential)?;
            quote = quote
                .checked_add(import_backing_bytes(&parts)?)
                .ok_or(Failure::Funding)?;
        }
        funding.checkpoint(expected.bootstrap.correlation(), &expected.supply_nonce)?;
        let payment = funding.reserve_kerberos_owned(
            expected.bootstrap.correlation(),
            &expected.supply_nonce,
            quote,
        )?;
        let mut output = ImportedServices {
            credentials: std::array::from_fn(|_| None),
            count: 0,
            correlation: *expected.bootstrap.correlation(),
            supply_nonce: expected.supply_nonce,
            local_deadline_ns: expected.local_deadline_ns,
            _payment: payment,
            funding,
        };
        for index in 0..capsule.len() {
            let member = capsule.member(index).ok_or(Failure::Frame)?;
            let service = self.original.services.get(index).ok_or(Failure::Identity)?;
            output.credentials[index] = Some(
                CheckedServiceCredential::import(
                    parts(member, self.original.client.principal, service.principal),
                    self.original.client.principal,
                    service.principal,
                    now,
                )
                .map_err(|_| Failure::Credential)?,
            );
            output.count += 1;
        }
        // No partially materialized set escapes any failure, including revocation.
        funding.checkpoint(&output.correlation, &output.supply_nonce)?;
        Ok(output)
    }
}

/// Original paid checked services only. Borrowing never exposes raw Credentials,
/// TGT, keytab, KDC, filesystem, DNS, cache or environment entry points. A GSS
/// context/token needs its own original payment through actual final retirement.
/// Field declaration order drops credentials before the actual owning payment.
pub struct ImportedServices<'funding, F: ReaderFunding> {
    credentials: [Option<CheckedServiceCredential>; MAX_ENDPOINTS],
    count: usize,
    correlation: Correlation,
    supply_nonce: [u8; 32],
    local_deadline_ns: u64,
    _payment: F::Payment,
    funding: &'funding F,
}
impl<F: ReaderFunding> ImportedServices<'_, F> {
    pub fn len(&self) -> usize {
        self.count
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
    /// Each subsequent context/source admission must also use the original
    /// native authority/clock fence; this checkpoint grants no new source access.
    pub fn credential(
        &self,
        index: usize,
        now_ns: u64,
        now: CheckedTime,
    ) -> Result<&CheckedServiceCredential, Failure> {
        if now_ns == 0 || now_ns >= self.local_deadline_ns {
            return Err(Failure::Authority);
        }
        self.funding
            .checkpoint(&self.correlation, &self.supply_nonce)?;
        let credential = self
            .credentials
            .get(index)
            .and_then(Option::as_ref)
            .filter(|_| index < self.count)
            .ok_or(Failure::Identity)?;
        credential
            .validate_at(now)
            .map_err(|_| Failure::Credential)?;
        Ok(credential)
    }
}

fn parts<'a>(
    member: Credential<'a>,
    client: &'a Principal,
    service: &'a Principal,
) -> ServiceCredentialParts<'a> {
    ServiceCredentialParts {
        client,
        service,
        ticket: member.ticket,
        ticket_enctype: member.ticket_enctype,
        session_key_enctype: member.session_key_enctype,
        session_key: member.session_key,
        flags: member.flags,
        authtime: member.authtime,
        starttime: member.starttime,
        endtime: member.endtime,
        renew_till: member.renew_till,
    }
}

/// Exact requested owned backing of the controlled provider import production
/// path: two structured Principal clones, Ticket Vec and Key Vec. Inline owners
/// are already in ImportedServices. No total/fixture allowance replaces this sum.
fn import_backing_bytes(parts: &ServiceCredentialParts<'_>) -> Result<usize, Failure> {
    principal_backing_bytes(parts.client)?
        .checked_add(principal_backing_bytes(parts.service)?)
        .and_then(|n| n.checked_add(parts.ticket.len()))
        .and_then(|n| n.checked_add(parts.session_key.len()))
        .ok_or(Failure::Funding)
}
fn principal_backing_bytes(principal: &Principal) -> Result<usize, Failure> {
    principal
        .components
        .len()
        .checked_mul(size_of::<String>())
        .and_then(|n| n.checked_add(principal.realm.len()))
        .and_then(|n| {
            principal
                .components
                .iter()
                .try_fold(n, |sum, part| sum.checked_add(part.len()))
        })
        .ok_or(Failure::Funding)
}

/// Compare canonical spelling by streaming the already structured original
/// components/realm. No formatting String, principal parser or allocation.
pub fn canonical_matches(identity: Identity<'_>) -> bool {
    let mut input = identity.canonical.bytes();
    for (index, part) in identity.principal.components.iter().enumerate() {
        if index != 0 && input.next() != Some(b'/') {
            return false;
        }
        if !escaped_part_matches(&mut input, part) {
            return false;
        }
    }
    if input.next() != Some(b'@') || !escaped_part_matches(&mut input, &identity.principal.realm) {
        return false;
    }
    input.next().is_none()
}
fn escaped_part_matches(input: &mut std::str::Bytes<'_>, part: &str) -> bool {
    for byte in part.bytes() {
        if matches!(byte, b'/' | b'@' | b'\\') && input.next() != Some(b'\\') {
            return false;
        }
        if input.next() != Some(byte) {
            return false;
        }
    }
    true
}
