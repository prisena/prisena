//! Exact numeric service subset from the actual original token-free observation.
//! This metadata grants no source or KDC authority; the native caller keeps the
//! complete original Source owner and uses this same set before/after Hello.
use super::Failure;
use crate::connection_registry::hdfs_access::HdfsFileObservation;
use crate::hdfs_account::{OperationAccount, Permit};
use prisena_format_plugin_contract::hdfs_reader::{
    Bootstrap, Endpoint, EndpointRole, MAX_ENDPOINTS, service_binding_fingerprint,
};
use std::net::SocketAddr;

pub struct ObservedReaderEndpoints {
    endpoints: [Endpoint; MAX_ENDPOINTS],
    length: usize,
    _payment: Permit,
}
impl ObservedReaderEndpoints {
    pub fn from_observation(
        account: &OperationAccount,
        observation: &HdfsFileObservation,
    ) -> Result<Self, Failure> {
        account.checkpoint().map_err(|_| Failure::Funding)?;
        if observation
            .content()
            .map_err(|_| Failure::Identity)?
            .is_none()
        {
            return Err(Failure::Identity);
        }
        let nn = observation.configuration().config().namenode();
        let numeric = SocketAddr::new(
            nn.endpoint().ip_addr().ok_or(Failure::Identity)?,
            nn.endpoint().port(),
        );
        let first = Endpoint {
            role: EndpointRole::NameNode,
            ordinal: 0,
            address: numeric,
            service_binding: service_binding_fingerprint(
                EndpointRole::NameNode,
                numeric,
                nn.principal().as_str(),
            )
            .map_err(|_| Failure::Identity)?,
        };
        let payment = account
            .reserve_owned(std::mem::size_of::<Self>())
            .map_err(|_| Failure::Funding)?;
        let mut endpoints = [first; MAX_ENDPOINTS];
        let mut length = 1;
        for (index, numeric, service) in observation.datanodes() {
            let slot = endpoints.get_mut(length).ok_or(Failure::Members)?;
            *slot = Endpoint {
                role: EndpointRole::DataNode,
                ordinal: u8::try_from(index).map_err(|_| Failure::Members)?,
                address: numeric,
                service_binding: service_binding_fingerprint(
                    EndpointRole::DataNode,
                    numeric,
                    service.principal().as_str(),
                )
                .map_err(|_| Failure::Identity)?,
            };
            length += 1;
        }
        Ok(Self {
            endpoints,
            length,
            _payment: payment,
        })
    }
    pub fn endpoints(&self) -> &[Endpoint] {
        &self.endpoints[..self.length]
    }
    pub fn matches_bootstrap(&self, bootstrap: &Bootstrap) -> bool {
        bootstrap.endpoints().eq(self.endpoints().iter())
    }
    /// A fresh narrow Host prep must match every frozen tuple and the complete
    /// original content. A newly observed DN is refusal, never another TGS or
    /// a mutation of this Reader's bootstrap/profile.
    pub fn matches_preparation(
        &self,
        original: &HdfsFileObservation,
        fresh: &HdfsFileObservation,
    ) -> Result<(), Failure> {
        if original.identity().connection_id != fresh.identity().connection_id
            || original.identity().connection_revision != fresh.identity().connection_revision
            || original.identity().credential_binding_id != fresh.identity().credential_binding_id
            || original.configuration() != fresh.configuration()
            || original.scope().root_generation != fresh.scope().root_generation
            || original.root() != fresh.root()
            || original.path() != fresh.path()
        {
            return Err(Failure::Identity);
        }
        let old = original
            .content()
            .map_err(|_| Failure::Identity)?
            .ok_or(Failure::Identity)?;
        let new = fresh
            .content()
            .map_err(|_| Failure::Identity)?
            .ok_or(Failure::Identity)?;
        if !old.same_content(new) {
            return Err(Failure::Identity);
        }
        if !original.datanodes().eq(fresh.datanodes()) {
            return Err(Failure::Members);
        }
        let count = original.datanodes().count();
        if count + 1 != self.length {
            return Err(Failure::Members);
        }
        for (endpoint, (index, address, service)) in self.endpoints[1..self.length]
            .iter()
            .zip(original.datanodes())
        {
            if usize::from(endpoint.ordinal) != index
                || endpoint.address != address
                || endpoint.service_binding
                    != service_binding_fingerprint(
                        EndpointRole::DataNode,
                        address,
                        service.principal().as_str(),
                    )
                    .map_err(|_| Failure::Identity)?
            {
                return Err(Failure::Members);
            }
        }
        Ok(())
    }
}
