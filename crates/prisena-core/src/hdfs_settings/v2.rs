use super::EndpointDto;
use prisena_hdfs_contract::{
    DataNodeAddressModeV2, DataNodeMappingInputV2, HdfsAuthenticationInputV2, HdfsAuthenticationV2,
    HdfsConnectionConfigV2, MinimumProtectionV2, NameNodeInputV2,
};
use schemars::{JsonSchema, r#gen::SchemaGenerator, schema::Schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Owns the validated stock-cluster settings used by a Connection Revision.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HdfsConnectionSettingsV2 {
    config: HdfsConnectionConfigV2,
}

impl HdfsConnectionSettingsV2 {
    pub fn from_config(config: HdfsConnectionConfigV2) -> Self {
        Self { config }
    }

    pub fn config(&self) -> &HdfsConnectionConfigV2 {
        &self.config
    }
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum AuthenticationDto {
    #[serde(rename_all = "camelCase")]
    Simple {
        #[schemars(length(min = 1, max = 255))]
        user_name: String,
    },
    #[serde(rename_all = "camelCase")]
    Kerberos {
        #[schemars(length(min = 1, max = 255))]
        realm: String,
        #[schemars(length(min = 1, max = 1024))]
        client_principal: String,
        #[schemars(length(min = 1, max = 8))]
        kdc_endpoints: Vec<EndpointDto>,
    },
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct NameNodeDto {
    pub(super) endpoint: EndpointDto,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    #[schemars(with = "String", length(min = 1, max = 1024))]
    pub(super) service_principal: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MappingDto {
    advertised_endpoint: EndpointDto,
    connect_endpoint: EndpointDto,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) enum MinimumProtectionDto {
    #[default]
    FollowCluster,
    IntegrityRequired,
    PrivacyRequired,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) enum AddressModeDto {
    #[default]
    Ip,
    Hostname,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ConnectionDto {
    #[schemars(range(min = 2, max = 2))]
    schema_version: u32,
    authentication: AuthenticationDto,
    #[schemars(length(min = 1, max = 8))]
    name_nodes: Vec<NameNodeDto>,
    #[serde(default)]
    minimum_protection: MinimumProtectionDto,
    #[serde(default)]
    data_node_address_mode: AddressModeDto,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    #[schemars(with = "Vec<EndpointDto>", length(min = 1, max = 64))]
    data_node_allowlist: Option<Vec<EndpointDto>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = 64))]
    data_node_mappings: Vec<MappingDto>,
}

fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

impl<'de> Deserialize<'de> for HdfsConnectionSettingsV2 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = ConnectionDto::deserialize(deserializer)?;
        if raw.schema_version != 2
            || !(1..=8).contains(&raw.name_nodes.len())
            || raw
                .data_node_allowlist
                .as_ref()
                .is_some_and(|list| !(1..=64).contains(&list.len()))
            || raw.data_node_mappings.len() > 64
        {
            return Err(serde::de::Error::custom(
                "unsupported or over-limit HDFS V2 configuration",
            ));
        }
        let kdcs;
        let authentication = match &raw.authentication {
            AuthenticationDto::Simple { user_name } => {
                HdfsAuthenticationInputV2::Simple { user_name }
            }
            AuthenticationDto::Kerberos {
                realm,
                client_principal,
                kdc_endpoints,
            } => {
                if !(1..=8).contains(&kdc_endpoints.len()) {
                    return Err(serde::de::Error::custom(
                        "HDFS V2 Kerberos requires 1 to 8 KDC endpoints",
                    ));
                }
                kdcs = kdc_endpoints
                    .iter()
                    .map(EndpointDto::borrowed)
                    .collect::<Vec<_>>();
                HdfsAuthenticationInputV2::Kerberos {
                    realm,
                    client_principal,
                    kdc_endpoints: &kdcs,
                }
            }
        };
        let name_nodes = raw
            .name_nodes
            .iter()
            .map(|node| NameNodeInputV2 {
                endpoint: node.endpoint.borrowed(),
                service_principal: node.service_principal.as_deref(),
            })
            .collect::<Vec<_>>();
        let allowlist = raw
            .data_node_allowlist
            .as_ref()
            .map(|list| list.iter().map(EndpointDto::borrowed).collect::<Vec<_>>());
        let mappings = raw
            .data_node_mappings
            .iter()
            .map(|mapping| DataNodeMappingInputV2 {
                advertised_endpoint: mapping.advertised_endpoint.borrowed(),
                connect_endpoint: mapping.connect_endpoint.borrowed(),
            })
            .collect::<Vec<_>>();
        let config = HdfsConnectionConfigV2::new(
            authentication,
            &name_nodes,
            match raw.minimum_protection {
                MinimumProtectionDto::FollowCluster => MinimumProtectionV2::FollowCluster,
                MinimumProtectionDto::IntegrityRequired => MinimumProtectionV2::IntegrityRequired,
                MinimumProtectionDto::PrivacyRequired => MinimumProtectionV2::PrivacyRequired,
            },
            match raw.data_node_address_mode {
                AddressModeDto::Ip => DataNodeAddressModeV2::Ip,
                AddressModeDto::Hostname => DataNodeAddressModeV2::Hostname,
            },
            allowlist.as_deref(),
            &mappings,
        )
        .map_err(serde::de::Error::custom)?;
        Ok(Self { config })
    }
}

impl Serialize for HdfsConnectionSettingsV2 {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let config = &self.config;
        let authentication = match config.authentication() {
            HdfsAuthenticationV2::Simple { user_name } => AuthenticationDto::Simple {
                user_name: user_name.clone(),
            },
            HdfsAuthenticationV2::Kerberos {
                client_principal,
                kdc_endpoints,
            } => AuthenticationDto::Kerberos {
                realm: client_principal.realm().to_owned(),
                client_principal: client_principal.as_str().to_owned(),
                kdc_endpoints: kdc_endpoints.iter().map(EndpointDto::from).collect(),
            },
        };
        ConnectionDto {
            schema_version: 2,
            authentication,
            name_nodes: config
                .name_nodes()
                .iter()
                .map(|node| NameNodeDto {
                    endpoint: node.endpoint().into(),
                    service_principal: node
                        .service_principal()
                        .map(|principal| principal.as_str().to_owned()),
                })
                .collect(),
            minimum_protection: match config.minimum_protection() {
                MinimumProtectionV2::FollowCluster => MinimumProtectionDto::FollowCluster,
                MinimumProtectionV2::IntegrityRequired => MinimumProtectionDto::IntegrityRequired,
                MinimumProtectionV2::PrivacyRequired => MinimumProtectionDto::PrivacyRequired,
            },
            data_node_address_mode: match config.data_node_address_mode() {
                DataNodeAddressModeV2::Ip => AddressModeDto::Ip,
                DataNodeAddressModeV2::Hostname => AddressModeDto::Hostname,
            },
            data_node_allowlist: config
                .data_node_allowlist()
                .map(|list| list.iter().map(EndpointDto::from).collect()),
            data_node_mappings: config
                .data_node_mappings()
                .iter()
                .map(|mapping| MappingDto {
                    advertised_endpoint: mapping.advertised_endpoint().into(),
                    connect_endpoint: mapping.connect_endpoint().into(),
                })
                .collect(),
        }
        .serialize(serializer)
    }
}

impl JsonSchema for HdfsConnectionSettingsV2 {
    fn schema_name() -> String {
        "HdfsConnectionSettingsV2".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        ConnectionDto::json_schema(generator)
    }
}
