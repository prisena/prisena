//! Validated settings for a stock HDFS cluster.
//!
//! Construction retains the configured order and does not acquire credentials
//! or resolve endpoints. The application chooses which combinations to admit.

use crate::{Endpoint, EndpointInput, Principal, ValidationError, connection::service_principal};

/// Maximum explicit endpoints for one Kerberos realm.
pub const MAX_KDC_ENDPOINTS: usize = 8;

#[derive(Clone, Copy, Debug)]
pub enum HdfsAuthenticationInputV2<'a> {
    Simple {
        user_name: &'a str,
    },
    Kerberos {
        realm: &'a str,
        client_principal: &'a str,
        kdc_endpoints: &'a [EndpointInput<'a>],
    },
}

#[derive(Clone, Copy, Debug)]
pub struct NameNodeInputV2<'a> {
    pub endpoint: EndpointInput<'a>,
    pub service_principal: Option<&'a str>,
}

#[derive(Clone, Copy, Debug)]
pub struct DataNodeMappingInputV2<'a> {
    pub advertised_endpoint: EndpointInput<'a>,
    pub connect_endpoint: EndpointInput<'a>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum MinimumProtectionV2 {
    #[default]
    FollowCluster,
    IntegrityRequired,
    PrivacyRequired,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DataNodeAddressModeV2 {
    #[default]
    Ip,
    Hostname,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HdfsAuthenticationV2 {
    Simple {
        user_name: String,
    },
    Kerberos {
        client_principal: Principal,
        kdc_endpoints: Vec<Endpoint>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NameNodeV2 {
    endpoint: Endpoint,
    service_principal: Option<Principal>,
}

impl NameNodeV2 {
    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    pub fn service_principal(&self) -> Option<&Principal> {
        self.service_principal.as_ref()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DataNodeMappingV2 {
    advertised_endpoint: Endpoint,
    connect_endpoint: Endpoint,
}

impl DataNodeMappingV2 {
    pub fn advertised_endpoint(&self) -> &Endpoint {
        &self.advertised_endpoint
    }

    pub fn connect_endpoint(&self) -> &Endpoint {
        &self.connect_endpoint
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HdfsConnectionConfigV2 {
    authentication: HdfsAuthenticationV2,
    name_nodes: Vec<NameNodeV2>,
    minimum_protection: MinimumProtectionV2,
    data_node_address_mode: DataNodeAddressModeV2,
    data_node_allowlist: Option<Vec<Endpoint>>,
    data_node_mappings: Vec<DataNodeMappingV2>,
}

impl HdfsConnectionConfigV2 {
    pub fn new(
        authentication: HdfsAuthenticationInputV2<'_>,
        name_nodes: &[NameNodeInputV2<'_>],
        minimum_protection: MinimumProtectionV2,
        data_node_address_mode: DataNodeAddressModeV2,
        data_node_allowlist: Option<&[EndpointInput<'_>]>,
        data_node_mappings: &[DataNodeMappingInputV2<'_>],
    ) -> Result<Self, ValidationError> {
        if !(1..=8).contains(&name_nodes.len()) {
            return Err(ValidationError::NameNodeCount);
        }
        if data_node_allowlist.is_some_and(|entries| !(1..=64).contains(&entries.len())) {
            return Err(ValidationError::DataNodeAllowlistCount);
        }
        if data_node_mappings.len() > 64 {
            return Err(ValidationError::DataNodeMappingLimit);
        }
        let authentication = validate_authentication(authentication)?;
        let mut nodes: Vec<NameNodeV2> = Vec::with_capacity(name_nodes.len());
        for input in name_nodes {
            let endpoint = Endpoint::new(input.endpoint.host, input.endpoint.port)?;
            if nodes.iter().any(|previous| previous.endpoint == endpoint) {
                return Err(ValidationError::DuplicateNameNodeEndpoint);
            }
            let service_principal = match (&authentication, input.service_principal) {
                (HdfsAuthenticationV2::Simple { .. }, None) => None,
                (HdfsAuthenticationV2::Simple { .. }, Some(_)) => {
                    return Err(ValidationError::UnexpectedServicePrincipal);
                }
                (
                    HdfsAuthenticationV2::Kerberos {
                        client_principal, ..
                    },
                    Some(value),
                ) => Some(service_principal(value, client_principal.realm())?),
                (HdfsAuthenticationV2::Kerberos { .. }, None) => {
                    return Err(ValidationError::InvalidServicePrincipal);
                }
            };
            nodes.push(NameNodeV2 {
                endpoint,
                service_principal,
            });
        }
        let allowlist = data_node_allowlist.map(validate_allowlist).transpose()?;
        let mut mappings: Vec<DataNodeMappingV2> = Vec::with_capacity(data_node_mappings.len());
        for input in data_node_mappings {
            let advertised = input.advertised_endpoint;
            let advertised_endpoint = Endpoint::new(advertised.host, advertised.port)?;
            if mappings
                .iter()
                .any(|previous| previous.advertised_endpoint == advertised_endpoint)
            {
                return Err(ValidationError::DuplicateAdvertisedEndpoint);
            }
            let connect = input.connect_endpoint;
            mappings.push(DataNodeMappingV2 {
                advertised_endpoint,
                connect_endpoint: Endpoint::new(connect.host, connect.port)?,
            });
        }
        Ok(Self {
            authentication,
            name_nodes: nodes,
            minimum_protection,
            data_node_address_mode,
            data_node_allowlist: allowlist,
            data_node_mappings: mappings,
        })
    }

    pub fn authentication(&self) -> &HdfsAuthenticationV2 {
        &self.authentication
    }

    pub fn name_nodes(&self) -> &[NameNodeV2] {
        &self.name_nodes
    }

    pub fn minimum_protection(&self) -> MinimumProtectionV2 {
        self.minimum_protection
    }

    pub fn data_node_address_mode(&self) -> DataNodeAddressModeV2 {
        self.data_node_address_mode
    }

    pub fn data_node_allowlist(&self) -> Option<&[Endpoint]> {
        self.data_node_allowlist.as_deref()
    }

    pub fn data_node_mappings(&self) -> &[DataNodeMappingV2] {
        &self.data_node_mappings
    }
}

fn validate_authentication(
    input: HdfsAuthenticationInputV2<'_>,
) -> Result<HdfsAuthenticationV2, ValidationError> {
    match input {
        HdfsAuthenticationInputV2::Simple { user_name } => {
            if user_name.is_empty()
                || user_name.len() > 255
                || user_name.chars().any(char::is_control)
            {
                return Err(ValidationError::InvalidSimpleUser);
            }
            Ok(HdfsAuthenticationV2::Simple {
                user_name: user_name.to_owned(),
            })
        }
        HdfsAuthenticationInputV2::Kerberos {
            realm,
            client_principal,
            kdc_endpoints,
        } => {
            if !crate::principal::valid_realm(realm) {
                return Err(ValidationError::InvalidRealm);
            }
            if !(1..=MAX_KDC_ENDPOINTS).contains(&kdc_endpoints.len()) {
                return Err(ValidationError::KdcEndpointCount);
            }
            let client_principal = Principal::new(client_principal)?;
            if client_principal.realm() != realm {
                return Err(ValidationError::PrincipalRealmMismatch);
            }
            let kdc_endpoints = kdc_endpoints
                .iter()
                .map(|endpoint| Endpoint::new(endpoint.host, endpoint.port))
                .collect::<Result<_, _>>()?;
            Ok(HdfsAuthenticationV2::Kerberos {
                client_principal,
                kdc_endpoints,
            })
        }
    }
}

fn validate_allowlist(inputs: &[EndpointInput<'_>]) -> Result<Vec<Endpoint>, ValidationError> {
    let mut endpoints = Vec::with_capacity(inputs.len());
    for input in inputs {
        let endpoint = Endpoint::new(input.host, input.port)?;
        if endpoints.contains(&endpoint) {
            return Err(ValidationError::DuplicateAllowedDataNodeEndpoint);
        }
        endpoints.push(endpoint);
    }
    Ok(endpoints)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NN: NameNodeInputV2<'static> = NameNodeInputV2 {
        endpoint: EndpointInput {
            host: "NameNode.example",
            port: 8020,
        },
        service_principal: None,
    };
    const SIMPLE: HdfsAuthenticationInputV2<'static> = HdfsAuthenticationInputV2::Simple {
        user_name: "analyst",
    };

    fn config(
        auth: HdfsAuthenticationInputV2<'_>,
        nodes: &[NameNodeInputV2<'_>],
    ) -> Result<HdfsConnectionConfigV2, ValidationError> {
        HdfsConnectionConfigV2::new(
            auth,
            nodes,
            MinimumProtectionV2::default(),
            DataNodeAddressModeV2::default(),
            None,
            &[],
        )
    }

    #[test]
    fn simple_configuration_owns_a_bounded_user_and_explicit_ordered_endpoints() {
        let second = NameNodeInputV2 {
            endpoint: EndpointInput {
                host: "second.example",
                port: 9020,
            },
            ..NN
        };
        let valid = config(SIMPLE, &[NN, second]).unwrap();
        assert_eq!(valid.name_nodes()[0].endpoint().host(), "NameNode.example");
        assert_eq!(valid.name_nodes()[1].endpoint().port(), 9020);
        assert_eq!(
            valid.minimum_protection(),
            MinimumProtectionV2::FollowCluster
        );
        assert_eq!(valid.data_node_address_mode(), DataNodeAddressModeV2::Ip);
        assert!(valid.data_node_allowlist().is_none());
        assert!(valid.data_node_mappings().is_empty());
        assert_eq!(config(SIMPLE, &[]), Err(ValidationError::NameNodeCount));
        assert_eq!(
            config(SIMPLE, &[NN; 9]),
            Err(ValidationError::NameNodeCount)
        );
        let folded = NameNodeInputV2 {
            endpoint: EndpointInput {
                host: "namenode.example",
                ..NN.endpoint
            },
            ..NN
        };
        assert_eq!(
            config(SIMPLE, &[NN, folded]),
            Err(ValidationError::DuplicateNameNodeEndpoint)
        );
        for user_name in ["", "analyst\n", &"例".repeat(86)] {
            assert_eq!(
                config(HdfsAuthenticationInputV2::Simple { user_name }, &[NN]),
                Err(ValidationError::InvalidSimpleUser)
            );
        }
        assert!(
            config(
                HdfsAuthenticationInputV2::Simple {
                    user_name: &"例".repeat(85)
                },
                &[NN]
            )
            .is_ok()
        );
    }

    #[test]
    fn namenode_principals_follow_the_explicit_authentication_method_and_realm() {
        let service = NameNodeInputV2 {
            service_principal: Some("nn/node@EXAMPLE.COM"),
            ..NN
        };
        assert_eq!(
            config(SIMPLE, &[service]),
            Err(ValidationError::UnexpectedServicePrincipal)
        );
        let kdc = EndpointInput {
            host: "kdc.example",
            port: 88,
        };
        let kerberos = HdfsAuthenticationInputV2::Kerberos {
            realm: "EXAMPLE.COM",
            client_principal: "reader@EXAMPLE.COM",
            kdc_endpoints: &[kdc],
        };
        let bound = config(kerberos, &[service]).unwrap();
        assert_eq!(
            bound.name_nodes()[0].service_principal().unwrap().as_str(),
            "nn/node@EXAMPLE.COM"
        );
        assert_eq!(
            config(kerberos, &[NN]),
            Err(ValidationError::InvalidServicePrincipal)
        );
        let placeholder = NameNodeInputV2 {
            service_principal: Some("nn/_HOST@EXAMPLE.COM"),
            ..NN
        };
        assert_eq!(
            config(kerberos, &[placeholder]),
            Err(ValidationError::InvalidServicePrincipal)
        );
        let foreign = NameNodeInputV2 {
            service_principal: Some("nn/node@OTHER"),
            ..NN
        };
        assert_eq!(
            config(kerberos, &[foreign]),
            Err(ValidationError::PrincipalRealmMismatch)
        );
    }

    #[test]
    fn datanode_lists_validate_limits_and_folded_endpoint_identity() {
        let effective = EndpointInput {
            host: "127.0.0.1",
            port: 9866,
        };
        let advertised = EndpointInput {
            host: "DataNode.example",
            port: 9866,
        };
        let mapping = DataNodeMappingInputV2 {
            advertised_endpoint: advertised,
            connect_endpoint: effective,
        };
        let check = |allowlist: Option<&[EndpointInput<'_>]>,
                     mappings: &[DataNodeMappingInputV2<'_>]| {
            HdfsConnectionConfigV2::new(
                SIMPLE,
                &[NN],
                MinimumProtectionV2::IntegrityRequired,
                DataNodeAddressModeV2::Hostname,
                allowlist,
                mappings,
            )
        };
        let valid = check(Some(&[effective]), &[mapping]).unwrap();
        assert_eq!(
            valid.data_node_address_mode(),
            DataNodeAddressModeV2::Hostname
        );
        assert_eq!(
            valid.minimum_protection(),
            MinimumProtectionV2::IntegrityRequired
        );
        assert_eq!(
            valid.data_node_mappings()[0].connect_endpoint(),
            &valid.data_node_allowlist().unwrap()[0]
        );
        assert_eq!(
            check(Some(&[]), &[]),
            Err(ValidationError::DataNodeAllowlistCount)
        );
        assert_eq!(
            check(Some(&[effective; 65]), &[]),
            Err(ValidationError::DataNodeAllowlistCount)
        );
        assert_eq!(
            check(Some(&[effective; 2]), &[]),
            Err(ValidationError::DuplicateAllowedDataNodeEndpoint)
        );
        assert_eq!(
            check(None, &[mapping; 65]),
            Err(ValidationError::DataNodeMappingLimit)
        );
        let duplicate = DataNodeMappingInputV2 {
            advertised_endpoint: EndpointInput {
                host: "datanode.example",
                ..advertised
            },
            ..mapping
        };
        assert_eq!(
            check(None, &[mapping, duplicate]),
            Err(ValidationError::DuplicateAdvertisedEndpoint)
        );
    }
}
