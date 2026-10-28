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
        let principal = Principal::new(input.principal)?;
        if principal.realm() != realm {
            return Err(ValidationError::PrincipalRealmMismatch);
        }
        if principal.components().len() != 2 || principal.components().nth(1) == Some("_HOST") {
            return Err(ValidationError::InvalidServicePrincipal);
        }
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
    realm: String,
    client: Principal,
    kdcs: Vec<Endpoint>,
    namenode: ServiceBinding,
    datanodes: Vec<DataNodeMapping>,
}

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
            kdcs: kdcs
                .iter()
                .map(|input| Endpoint::new(input.host, input.port))
                .collect::<Result<_, _>>()?,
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

    pub fn kdc_endpoints(&self) -> &[Endpoint] {
        &self.kdcs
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
