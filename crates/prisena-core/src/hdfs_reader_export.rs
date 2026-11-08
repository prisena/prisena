//! Native Host service-only encoder using the ORIGINAL concrete operation account.
//!
//! This is not FD delivery, live native source authority or a Reader aggregate.
//! No application caller is installed. The native supervisor must associate the
//! supplied account/identities with the still-live original Bootstrap owners.

#![forbid(unsafe_code)]

use crate::hdfs_account::{OperationAccount, Permit};
use core::mem::size_of;
use krb5::checked::{CheckedServiceCredential, CheckedTime};
use prisena_format_plugin_contract::hdfs_reader::{Correlation, MAX_ENDPOINTS};
use prisena_format_plugin_contract::hdfs_reader_supply::{CapsuleSpec, Credential, Expected};
use prisena_hdfs_auth::reader_supply::{Identity, canonical_matches};
use zeroize::Zeroize;

mod profile;
pub use profile::{VerifiedReaderProfile, verify_reader_profile};
mod endpoints;
pub use endpoints::ObservedReaderEndpoints;
mod source;
pub use source::{HostSourceFrame, encode_source, observed_content_fingerprint};
mod reservation;
pub use reservation::{HostCapsuleEnvelope, HostCapsuleReservation};
mod retained_source;
pub(crate) use retained_source::{
    FormatRetirementSink, SourceRetirementSink, SourceTransferController,
};
pub use retained_source::{
    HdfsRetainedSourceOwner, HdfsSourceOpenAdmission, HdfsSourceRetirement, HdfsSourceTransfer,
    SourceRetirementFailure,
};
pub(crate) use retained_source::{NativeSourceImport, SourceImportControl};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Funding,
    Members,
    Identity,
    Credential,
    Encoding,
    Allocation,
}

/// Each service identity is independently selected by original native authority;
/// it is not recovered from a ticket or mutable Connection lookup.
#[derive(Clone, Copy)]
pub struct HostMember<'a> {
    pub credential: &'a CheckedServiceCredential,
    pub service: Identity<'a>,
}

/// Owns only the service capsule, without TGT/keytab/raw Credentials. Its concrete
/// original Job/aggregate/Kerberos payment survives through actual zeroize/free.
/// Source handles/SCM_RIGHTS/pending FD/IO/root-future/delivery aliases require
/// their separate original payments and actual close/join. This owner has no IO.
pub struct HostCapsule {
    bytes: Vec<u8>,
    correlation: Correlation,
    _payment: Permit,
}
impl Drop for HostCapsule {
    fn drop(&mut self) {
        self.bytes.zeroize();
    }
}
impl HostCapsule {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn correlation(&self) -> &Correlation {
        &self.correlation
    }
}

/// No anonymous payer, default account, new allowance or KDC acquisition exists
/// here. The caller retains original service owners/payment during encoding and
/// delivery. Before entry and actual send it must recheck native Job/readiness,
/// current Binding/Revision/Generation/revocation and confined Hello. This API
/// cannot authenticate those native facts or map an account to them by itself.
pub fn encode(
    original_account: &OperationAccount,
    expected: Expected<'_>,
    original_client: Identity<'_>,
    members: &[HostMember<'_>],
    now_ns: u64,
    now: CheckedTime,
) -> Result<HostCapsule, Failure> {
    encode_inner(
        original_account,
        None,
        expected,
        original_client,
        members,
        now_ns,
        now,
    )
}

/// Move this exact original prepayment into the actual capsule owner. It is
/// bound to the original startup/account, complete bootstrap and supply nonce;
/// no second original reservation is made for the capsule bytes.
pub fn encode_reserved(
    original_account: &OperationAccount,
    reservation: HostCapsuleReservation,
    expected: Expected<'_>,
    original_client: Identity<'_>,
    members: &[HostMember<'_>],
    now_ns: u64,
    now: CheckedTime,
) -> Result<HostCapsule, Failure> {
    encode_inner(
        original_account,
        Some(reservation),
        expected,
        original_client,
        members,
        now_ns,
        now,
    )
}

fn encode_inner(
    original_account: &OperationAccount,
    reserved: Option<HostCapsuleReservation>,
    expected: Expected<'_>,
    original_client: Identity<'_>,
    members: &[HostMember<'_>],
    now_ns: u64,
    now: CheckedTime,
) -> Result<HostCapsule, Failure> {
    original_account
        .checkpoint()
        .map_err(|_| Failure::Funding)?;
    if members.is_empty()
        || members.len() > MAX_ENDPOINTS
        || members.len() != expected.bootstrap.endpoints().len()
    {
        return Err(Failure::Members);
    }
    if !canonical_matches(original_client) {
        return Err(Failure::Identity);
    }
    // Explicit fixed scratch owner, paid before it is constructed. Full selected
    // caller stack/future/control layouts still need source/cohort qualification.
    let _scratch_payment = original_account
        .reserve_kerberos_owned(size_of::<[Credential<'_>; MAX_ENDPOINTS]>())
        .map_err(|_| Failure::Funding)?;
    let empty = Credential {
        client_name_type: 0,
        service_name_type: 0,
        client: "",
        service: "",
        ticket: &[],
        ticket_enctype: 0,
        session_key_enctype: 0,
        session_key: &[],
        flags: 0,
        authtime: 0,
        starttime: None,
        endtime: 0,
        renew_till: None,
    };
    let mut credentials = [empty; MAX_ENDPOINTS];
    for (slot, member) in credentials.iter_mut().zip(members) {
        if !canonical_matches(member.service) {
            return Err(Failure::Identity);
        }
        let parts = member.credential.service_parts();
        if parts.service.name_type != member.service.principal.name_type {
            return Err(Failure::Identity);
        }
        CheckedServiceCredential::preflight(
            &parts,
            original_client.principal,
            member.service.principal,
            now,
        )
        .map_err(|_| Failure::Credential)?;
        *slot = Credential {
            client_name_type: u8::try_from(parts.client.name_type)
                .map_err(|_| Failure::Identity)?,
            service_name_type: u8::try_from(parts.service.name_type)
                .map_err(|_| Failure::Identity)?,
            client: original_client.canonical,
            service: member.service.canonical,
            ticket: parts.ticket,
            ticket_enctype: parts.ticket_enctype,
            session_key_enctype: parts.session_key_enctype,
            session_key: parts.session_key,
            flags: parts.flags,
            authtime: parts.authtime,
            starttime: parts.starttime,
            endtime: parts.endtime,
            renew_till: parts.renew_till,
        };
    }
    let spec = CapsuleSpec {
        expected,
        credentials: &credentials[..members.len()],
    };
    let length = spec
        .encoded_len(now_ns, now.seconds())
        .map_err(|_| Failure::Encoding)?;
    let quote = size_of::<HostCapsule>()
        .checked_add(length)
        .ok_or(Failure::Funding)?;
    let payment = match reserved {
        Some(reserved) => reserved.into_payment(original_account, expected, length, quote)?,
        None => original_account
            .reserve_kerberos_ipc_owned(quote)
            .map_err(|_| Failure::Funding)?,
    };
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|_| Failure::Allocation)?;
    if bytes.capacity() != length {
        return Err(Failure::Allocation);
    }
    bytes.resize(length, 0);
    let mut output = HostCapsule {
        bytes,
        correlation: *expected.bootstrap.correlation(),
        _payment: payment,
    };
    if spec
        .encode(&mut output.bytes, now_ns, now.seconds())
        .map_err(|_| Failure::Encoding)?
        != length
    {
        return Err(Failure::Encoding);
    }
    original_account
        .checkpoint()
        .map_err(|_| Failure::Funding)?;
    Ok(output)
}

/// Actual independent Host SourceRoot/OpenImport receiver quantities; data only.
pub use retained_source::{
    NativeInitialRetirementSourceRequirements, native_initial_retirement_source_requirements,
    visit_native_initial_retirement_source_rows,
};
