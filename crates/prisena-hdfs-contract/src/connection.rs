use crate::{Endpoint, Principal, ValidationError};

/// Borrowed user intent. Validated endpoints own bounded copies.
#[derive(Clone, Copy, Debug)]
pub struct EndpointInput<'a> {
    pub host: &'a str,
    pub port: u16,
}

#[derive(Clone, Copy, Debug)]
pub struct ServiceBindingInput<'a> {
    pub endpoint: EndpointInput<'a>,
    pub principal: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct DataNodeMappingInput<'a> {
    pub advertised: EndpointInput<'a>,
    pub connect: EndpointInput<'a>,
    pub principal: &'a str,
}

/// An explicit service association; no `_HOST` or realm derivation occurs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceBinding {
    endpoint: Endpoint,
    principal: Principal,
}

impl ServiceBinding {
    fn new(input: ServiceBindingInput<'_>, realm: &str) -> Result<Self, ValidationError> {
        let principal = service_principal(input.principal, realm)?;
        Ok(Self {
            endpoint: Endpoint::new(input.endpoint.host, input.endpoint.port)?,
            principal,
        })
    }

    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    pub fn principal(&self) -> &Principal {
        &self.principal
    }
}

pub(super) fn service_principal(value: &str, realm: &str) -> Result<Principal, ValidationError> {
    let principal = Principal::new(value)?;
    if principal.realm() != realm {
        return Err(ValidationError::PrincipalRealmMismatch);
    }
    if principal.components().len() != 2 || principal.components().nth(1) == Some("_HOST") {
        return Err(ValidationError::InvalidServicePrincipal);
    }
    Ok(principal)
}

/// One advertised stock endpoint and its explicitly selected GSS service.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DataNodeMapping {
    advertised: Endpoint,
    service: ServiceBinding,
}

impl DataNodeMapping {
    pub fn advertised_endpoint(&self) -> &Endpoint {
        &self.advertised
    }

    pub fn service(&self) -> &ServiceBinding {
        &self.service
    }
}

/// The single read-only first-cohort protection selection. A selection is not
/// proof of actual authentication, negotiated protection or server deployment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HdfsProtectionPresetV1 {
    Aes256Sha2GssapiPrivacy,
}

/// Non-secret explicit connection configuration. No constructor performs I/O,
/// freezes DNS, resolves credentials or grants source/network authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HdfsConnectionConfigV1 {
    services: HdfsServiceConfig,
    kdcs: Vec<Endpoint>,
}

/// Validated service-only data shared by the transport leaves. Its fields and
/// constructor are sealed; obtain a borrowed view from a Host or Reader config.
/// This type has no KDC endpoint, acquisition method or network authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HdfsServiceConfig {
    realm: String,
    client: Principal,
    namenode: ServiceBinding,
    datanodes: Vec<DataNodeMapping>,
}

/// The Reader's exact private service set. No KDC field exists and no conversion
/// to the Host acquisition configuration is available.
/// ```compile_fail
/// use prisena_hdfs_contract::{HdfsConnectionConfigV1, HdfsReaderConfig};
/// fn host_acquisition(_: &HdfsConnectionConfigV1) {}
/// fn cannot_acquire(reader: &HdfsReaderConfig) { host_acquisition(reader); }
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HdfsReaderConfig(HdfsServiceConfig);

impl HdfsConnectionConfigV1 {
    pub fn new(
        realm: &str,
        client_principal: &str,
        kdcs: &[EndpointInput<'_>],
        namenode: ServiceBindingInput<'_>,
        datanodes: &[DataNodeMappingInput<'_>],
    ) -> Result<Self, ValidationError> {
        if !crate::principal::valid_realm(realm) {
            return Err(ValidationError::InvalidRealm);
        }
        if kdcs.is_empty() || kdcs.len() > 8 {
            return Err(ValidationError::KdcEndpointCount);
        }
        if datanodes.is_empty() || datanodes.len() > 64 {
            return Err(ValidationError::DataNodeMappingCount);
        }
        let services = HdfsServiceConfig::new(realm, client_principal, namenode, datanodes)?;
        let kdcs = kdcs
            .iter()
            .map(|input| Endpoint::new(input.host, input.port))
            .collect::<Result<_, _>>()?;
        Ok(Self { services, kdcs })
    }
    pub fn kdc_endpoints(&self) -> &[Endpoint] {
        &self.kdcs
    }
}
impl std::ops::Deref for HdfsConnectionConfigV1 {
    type Target = HdfsServiceConfig;
    fn deref(&self) -> &Self::Target {
        &self.services
    }
}
impl HdfsReaderConfig {
    /// Constructor validates identities and mappings, never grants source or
    /// endpoint authority. The private importer separately verifies its Host
    /// correlation and only supplies the admitted numeric endpoint subset.
    pub fn new(
        realm: &str,
        client_principal: &str,
        namenode: ServiceBindingInput<'_>,
        datanodes: &[DataNodeMappingInput<'_>],
    ) -> Result<Self, ValidationError> {
        let services = HdfsServiceConfig::new(realm, client_principal, namenode, datanodes)?;
        if services.namenode.endpoint().ip_addr().is_none()
            || services
                .datanodes
                .iter()
                .any(|mapping| mapping.service().endpoint().ip_addr().is_none())
        {
            return Err(ValidationError::InvalidEndpoint);
        }
        Ok(Self(services))
    }
}
impl std::ops::Deref for HdfsReaderConfig {
    type Target = HdfsServiceConfig;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl HdfsServiceConfig {
    fn new(
        realm: &str,
        client_principal: &str,
        namenode: ServiceBindingInput<'_>,
        datanodes: &[DataNodeMappingInput<'_>],
    ) -> Result<Self, ValidationError> {
        if !crate::principal::valid_realm(realm) {
            return Err(ValidationError::InvalidRealm);
        }
        if datanodes.len() > 64 {
            return Err(ValidationError::DataNodeMappingCount);
        }
        let client = Principal::new(client_principal)?;
        if client.realm() != realm {
            return Err(ValidationError::PrincipalRealmMismatch);
        }
        let mappings: Vec<DataNodeMapping> = datanodes
            .iter()
            .map(|input| {
                Ok(DataNodeMapping {
                    advertised: Endpoint::new(input.advertised.host, input.advertised.port)?,
                    service: ServiceBinding::new(
                        ServiceBindingInput {
                            endpoint: input.connect,
                            principal: input.principal,
                        },
                        realm,
                    )?,
                })
            })
            .collect::<Result<_, ValidationError>>()?;
        for (index, mapping) in mappings.iter().enumerate() {
            for previous in &mappings[..index] {
                if mapping.advertised == previous.advertised {
                    return Err(ValidationError::DuplicateAdvertisedEndpoint);
                }
                if mapping.service.endpoint == previous.service.endpoint
                    && mapping.service.principal != previous.service.principal
                {
                    return Err(ValidationError::ConflictingServiceBinding);
                }
            }
        }
        Ok(Self {
            realm: realm.to_owned(),
            client,
            namenode: ServiceBinding::new(namenode, realm)?,
            datanodes: mappings,
        })
    }

    pub fn realm(&self) -> &str {
        &self.realm
    }

    pub fn client_principal(&self) -> &Principal {
        &self.client
    }

    pub fn namenode(&self) -> &ServiceBinding {
        &self.namenode
    }

    pub fn datanode_mappings(&self) -> &[DataNodeMapping] {
        &self.datanodes
    }

    /// Matches the exact advertised endpoint; never derives or probes a port.
    pub fn mapping_for(&self, advertised: &Endpoint) -> Option<&DataNodeMapping> {
        self.datanodes
            .iter()
            .find(|mapping| mapping.advertised == *advertised)
    }

    pub fn protection(&self) -> HdfsProtectionPresetV1 {
        HdfsProtectionPresetV1::Aes256Sha2GssapiPrivacy
    }
}

#[cfg(test)]
mod reader_tests {
    use super::*;
    #[test]
    fn hd12_reader_has_no_kdc_configuration_and_host_invariant_survives() {
        let nn = ServiceBindingInput {
            endpoint: EndpointInput {
                host: "127.0.0.1",
                port: 8020,
            },
            principal: "nn/fixture.test@PRISENA.TEST",
        };
        let reader = HdfsReaderConfig::new("PRISENA.TEST", "reader@PRISENA.TEST", nn, &[]).unwrap();
        assert!(reader.datanode_mappings().is_empty());
        assert!(matches!(
            HdfsConnectionConfigV1::new("PRISENA.TEST", "reader@PRISENA.TEST", &[], nn, &[]),
            Err(ValidationError::KdcEndpointCount)
        ));
        let named = ServiceBindingInput {
            endpoint: EndpointInput {
                host: "fixture.test",
                port: 8020,
            },
            ..nn
        };
        assert!(matches!(
            HdfsReaderConfig::new("PRISENA.TEST", "reader@PRISENA.TEST", named, &[]),
            Err(ValidationError::InvalidEndpoint)
        ));
        let mapping = DataNodeMappingInput {
            advertised: EndpointInput {
                host: "fixture.test",
                port: 9866,
            },
            connect: EndpointInput {
                host: "fixture.test",
                port: 9868,
            },
            principal: "dn/fixture.test@PRISENA.TEST",
        };
        assert!(matches!(
            HdfsReaderConfig::new("PRISENA.TEST", "reader@PRISENA.TEST", nn, &[mapping]),
            Err(ValidationError::InvalidEndpoint)
        ));
    }
}
