//! The service-only encoder borrows independently selected structured native
//! principals. Peer ticket text can neither choose membership nor name types.
use super::*;
use crate::hdfs_reader_export::{HostCapsule, HostCapsuleEnvelope, HostMember};
use prisena_format_plugin_contract::hdfs_reader_supply::Expected;
use prisena_hdfs_auth::reader_supply::Identity;

const IDENTITIES: usize = prisena_hdfs_auth::MAX_SELECTED_BINDINGS + 1;
struct NativeIdentities {
    principals: [Option<krb5::Principal>; IDENTITIES],
    _payment: ledger::Permit,
}
fn text(value: &str) -> Result<String> {
    let mut result = String::new();
    result
        .try_reserve_exact(value.len())
        .map_err(|_| HdfsAccessFailure::Funding)?;
    if result.capacity() != value.len() {
        return Err(HdfsAccessFailure::Funding);
    }
    result.push_str(value);
    Ok(result)
}
fn principal(value: &prisena_hdfs_contract::Principal) -> Result<krb5::Principal> {
    let mut components = Vec::new();
    let count = value.components().len();
    components
        .try_reserve_exact(count)
        .map_err(|_| HdfsAccessFailure::Funding)?;
    if components.capacity() != count {
        return Err(HdfsAccessFailure::Funding);
    }
    for component in value.components() {
        components.push(text(component)?);
    }
    // This is the same independently selected ordinary type-1 cohort as
    // prisena_hdfs_auth::to_provider_principal, never a type read from a ticket.
    Ok(krb5::Principal {
        name_type: 1,
        realm: text(value.realm())?,
        components,
    })
}
fn payload_quote(value: &prisena_hdfs_contract::Principal) -> Option<usize> {
    value
        .components()
        .try_fold(value.realm().len(), |sum, component| {
            sum.checked_add(std::mem::size_of::<String>())?
                .checked_add(component.len())
        })
}
impl NativeIdentities {
    fn new(
        account: &ledger::OperationAccount,
        selected: &[&prisena_hdfs_contract::ServiceBinding],
        client: &prisena_hdfs_contract::Principal,
    ) -> Result<Self> {
        let bytes = selected.iter().try_fold(
            std::mem::size_of::<Self>()
                .checked_add(payload_quote(client).ok_or(HdfsAccessFailure::Funding)?)
                .ok_or(HdfsAccessFailure::Funding)?,
            |sum, service| {
                sum.checked_add(
                    payload_quote(service.principal()).ok_or(HdfsAccessFailure::Funding)?,
                )
                .ok_or(HdfsAccessFailure::Funding)
            },
        )?;
        let payment = account
            .reserve_kerberos_owned(bytes)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let mut principals = std::array::from_fn(|_| None);
        principals[0] = Some(principal(client)?);
        for (slot, service) in principals[1..].iter_mut().zip(selected) {
            *slot = Some(principal(service.principal())?);
        }
        Ok(Self {
            principals,
            _payment: payment,
        })
    }
}

pub(crate) struct PreparedReaderCapsule {
    pub(crate) capsule: HostCapsule,
    pub(crate) profile: VerifiedReaderProfile,
    pub(crate) local_deadline_ns: u64,
    pub(crate) issuer_endtime: i64,
    _payment: ledger::Permit,
}
impl PreparedReaderServices {
    /// Called only after the supervisor's real drain/current publication fence.
    /// The actual source owner checks current Job/Source/Generation again before
    /// private send; this result is not a Reader grant or a completion receipt.
    pub(crate) fn encode_capsule(
        self,
        reader: &ConfinedReader<'_>,
        envelope: HostCapsuleEnvelope,
    ) -> Result<PreparedReaderCapsule> {
        if !self.matches_confined(reader) {
            return Err(HdfsAccessFailure::Authority);
        }
        let now = self.control.publication_current()?;
        let now_ns = prisena_format_plugin_host::hdfs_reader_startup::reader_monotonic_ns()
            .map_err(|_| HdfsAccessFailure::Clock)?;
        let remaining = self
            .expires_at
            .checked_sub(now.seconds())
            .filter(|seconds| *seconds > 0)
            .and_then(|seconds| u64::try_from(seconds).ok())
            .ok_or(HdfsAccessFailure::Deadline)?;
        let local_deadline_ns = now_ns
            .checked_add(
                remaining
                    .checked_mul(1_000_000_000)
                    .ok_or(HdfsAccessFailure::Clock)?,
            )
            .ok_or(HdfsAccessFailure::Clock)?
            .min(reader.bootstrap().operation_deadline_ns())
            .min(reader.bootstrap().generation_deadline_ns());
        if local_deadline_ns <= now_ns {
            return Err(HdfsAccessFailure::Deadline);
        }
        let account = &self.control.account;
        let payment = account
            .reserve_kerberos_owned(std::mem::size_of::<PreparedReaderCapsule>())
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let scratch = account
            .reserve_kerberos_owned(
                std::mem::size_of::<[HostMember<'_>; prisena_hdfs_auth::MAX_SELECTED_BINDINGS]>()
                    + std::mem::size_of::<
                        [&prisena_hdfs_contract::ServiceBinding;
                            prisena_hdfs_auth::MAX_SELECTED_BINDINGS],
                    >(),
            )
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let config = self.source.observation().configuration().config();
        let mut selected = [config.namenode(); prisena_hdfs_auth::MAX_SELECTED_BINDINGS];
        let mut count = 1;
        for (_, _, service) in self.source.observation().datanodes() {
            *selected
                .get_mut(count)
                .ok_or(HdfsAccessFailure::Authority)? = service;
            count += 1;
        }
        if count != self.services.len() {
            return Err(HdfsAccessFailure::Authority);
        }
        let identities =
            NativeIdentities::new(account, &selected[..count], config.client_principal())?;
        let client = Identity {
            canonical: config.client_principal().as_str(),
            principal: identities.principals[0]
                .as_ref()
                .ok_or(HdfsAccessFailure::Authority)?,
        };
        let first = HostMember {
            credential: self
                .services
                .credential(0)
                .ok_or(HdfsAccessFailure::Authority)?,
            service: Identity {
                canonical: selected[0].principal().as_str(),
                principal: identities.principals[1]
                    .as_ref()
                    .ok_or(HdfsAccessFailure::Authority)?,
            },
        };
        let mut members = [first; prisena_hdfs_auth::MAX_SELECTED_BINDINGS];
        for ordinal in 0..count {
            members[ordinal] = HostMember {
                credential: self
                    .services
                    .credential(ordinal)
                    .ok_or(HdfsAccessFailure::Authority)?,
                service: Identity {
                    canonical: selected[ordinal].principal().as_str(),
                    principal: identities.principals[ordinal + 1]
                        .as_ref()
                        .ok_or(HdfsAccessFailure::Authority)?,
                },
            };
        }
        let expected = Expected {
            bootstrap: reader.bootstrap(),
            supply_nonce: reader.supply_nonce(),
            local_deadline_ns,
            minimum_issuer_endtime: self.expires_at,
        };
        let reservation = envelope
            .bind(expected)
            .map_err(|_| HdfsAccessFailure::Authority)?;
        let capsule = crate::hdfs_reader_export::encode_reserved(
            account,
            reservation,
            expected,
            client,
            &members[..count],
            now_ns,
            now,
        )
        .map_err(|_| HdfsAccessFailure::Funding)?;
        self.control.publication_current()?;
        drop(identities);
        drop(scratch);
        let Self {
            profile,
            expires_at,
            services,
            ..
        } = self;
        drop(services); // actual checked service credentials zeroize/free here
        Ok(PreparedReaderCapsule {
            capsule,
            profile,
            local_deadline_ns,
            issuer_endtime: expires_at,
            _payment: payment,
        })
    }
}
