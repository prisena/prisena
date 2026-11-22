//! Core-owned non-secret settings/wire adapters for the pure leaf.
//!
//! Deserialization is not credential acquisition, source authority or a Check.
//! The containing settings document/command retains its own byte/count/OCC
//! limits. The leaf independently validates actual UTF-8 byte bounds and identity.

use prisena_hdfs_contract::{
    DataNodeMapping, DataNodeMappingInput, Endpoint, EndpointInput, HdfsConnectionConfigV1,
    HdfsMountedRootV1, ServiceBinding, ServiceBindingInput,
};
use schemars::{JsonSchema, r#gen::SchemaGenerator, schema::Schema};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub mod import;
mod v2;
#[cfg(feature = "hdfs-kerberos")]
pub use prisena_hdfs_contract::HdfsConnectionConfigV2;
pub use v2::HdfsConnectionSettingsV2;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum HdfsConnectionSettings {
    V1(HdfsConnectionSettingsV1),
    V2(HdfsConnectionSettingsV2),
}

/// Always owns a validated immutable leaf configuration, without secrets.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HdfsConnectionSettingsV1 {
    config: HdfsConnectionConfigV1,
}

impl HdfsConnectionSettingsV1 {
    pub fn from_config(config: HdfsConnectionConfigV1) -> Self {
        Self { config }
    }

    pub fn config(&self) -> &HdfsConnectionConfigV1 {
        &self.config
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
enum ProtectionPresetV1 {
    Aes256Sha2GssapiPrivacyV1,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EndpointDto {
    #[schemars(length(min = 1, max = 255))]
    host: String,
    #[schemars(range(min = 1, max = 65535))]
    port: u16,
}

impl From<&Endpoint> for EndpointDto {
    fn from(endpoint: &Endpoint) -> Self {
        Self {
            host: endpoint.host().to_owned(),
            port: endpoint.port(),
        }
    }
}

impl EndpointDto {
    fn borrowed(&self) -> EndpointInput<'_> {
        EndpointInput {
            host: &self.host,
            port: self.port,
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ServiceDto {
    endpoint: EndpointDto,
    #[schemars(length(min = 1, max = 1024))]
    service_principal: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DataNodeMappingDto {
    advertised_endpoint: EndpointDto,
    connect_endpoint: EndpointDto,
    #[schemars(length(min = 1, max = 1024))]
    service_principal: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ConnectionDto {
    #[schemars(range(min = 1, max = 1))]
    schema_version: u32,
    #[schemars(length(min = 1, max = 255))]
    realm: String,
    #[schemars(length(min = 1, max = 1024))]
    client_principal: String,
    #[schemars(length(min = 1, max = 8))]
    kdc_endpoints: Vec<EndpointDto>,
    name_node: ServiceDto,
    #[schemars(length(min = 1, max = 64))]
    data_node_mappings: Vec<DataNodeMappingDto>,
    protection: ProtectionPresetV1,
}

impl<'de> Deserialize<'de> for HdfsConnectionSettingsV1 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = ConnectionDto::deserialize(deserializer)?;
        if raw.schema_version != 1
            || raw.kdc_endpoints.is_empty()
            || raw.kdc_endpoints.len() > 8
            || raw.data_node_mappings.is_empty()
            || raw.data_node_mappings.len() > 64
        {
            return Err(serde::de::Error::custom(
                "unsupported or over-limit HDFS configuration",
            ));
        }
        let kdcs: Vec<_> = raw
            .kdc_endpoints
            .iter()
            .map(EndpointDto::borrowed)
            .collect();
        let mappings: Vec<_> = raw
            .data_node_mappings
            .iter()
            .map(|mapping| DataNodeMappingInput {
                advertised: mapping.advertised_endpoint.borrowed(),
                connect: mapping.connect_endpoint.borrowed(),
                principal: &mapping.service_principal,
            })
            .collect();
        let config = HdfsConnectionConfigV1::new(
            &raw.realm,
            &raw.client_principal,
            &kdcs,
            ServiceBindingInput {
                endpoint: raw.name_node.endpoint.borrowed(),
                principal: &raw.name_node.service_principal,
            },
            &mappings,
        )
        .map_err(serde::de::Error::custom)?;
        match raw.protection {
            ProtectionPresetV1::Aes256Sha2GssapiPrivacyV1 => Ok(Self { config }),
        }
    }
}

#[derive(Serialize)]
struct EndpointRef<'a> {
    host: &'a str,
    port: u16,
}

impl<'a> From<&'a Endpoint> for EndpointRef<'a> {
    fn from(endpoint: &'a Endpoint) -> Self {
        Self {
            host: endpoint.host(),
            port: endpoint.port(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServiceRef<'a> {
    endpoint: EndpointRef<'a>,
    service_principal: &'a str,
}

impl<'a> From<&'a ServiceBinding> for ServiceRef<'a> {
    fn from(service: &'a ServiceBinding) -> Self {
        Self {
            endpoint: service.endpoint().into(),
            service_principal: service.principal().as_str(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MappingRef<'a> {
    advertised_endpoint: EndpointRef<'a>,
    connect_endpoint: EndpointRef<'a>,
    service_principal: &'a str,
}

struct KdcSequence<'a>(&'a [Endpoint]);

impl Serialize for KdcSequence<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(EndpointRef::from))
    }
}

struct MappingSequence<'a>(&'a [DataNodeMapping]);

impl Serialize for MappingSequence<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(|mapping| MappingRef {
            advertised_endpoint: mapping.advertised_endpoint().into(),
            connect_endpoint: mapping.service().endpoint().into(),
            service_principal: mapping.service().principal().as_str(),
        }))
    }
}

impl Serialize for HdfsConnectionSettingsV1 {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut fields = serializer.serialize_struct("HdfsConnectionSettingsV1", 7)?;
        fields.serialize_field("schemaVersion", &1u32)?;
        fields.serialize_field("realm", self.config.realm())?;
        fields.serialize_field("clientPrincipal", self.config.client_principal().as_str())?;
        fields.serialize_field("kdcEndpoints", &KdcSequence(self.config.kdc_endpoints()))?;
        fields.serialize_field("nameNode", &ServiceRef::from(self.config.namenode()))?;
        fields.serialize_field(
            "dataNodeMappings",
            &MappingSequence(self.config.datanode_mappings()),
        )?;
        fields.serialize_field("protection", &ProtectionPresetV1::Aes256Sha2GssapiPrivacyV1)?;
        fields.end()
    }
}

impl JsonSchema for HdfsConnectionSettingsV1 {
    fn schema_name() -> String {
        "HdfsConnectionSettingsV1".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        ConnectionDto::json_schema(generator)
    }
}

/// Always owns a validated literal mount path; this value grants no access.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HdfsMountedRootSettingsV1 {
    root: HdfsMountedRootV1,
}

impl HdfsMountedRootSettingsV1 {
    pub fn from_root(root: HdfsMountedRootV1) -> Self {
        Self { root }
    }

    pub fn root(&self) -> &HdfsMountedRootV1 {
        &self.root
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RootDto {
    #[schemars(length(min = 1, max = 4096))]
    absolute_path: String,
}

impl<'de> Deserialize<'de> for HdfsMountedRootSettingsV1 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RootDto::deserialize(deserializer)?;
        let root = HdfsMountedRootV1::new(&raw.absolute_path).map_err(serde::de::Error::custom)?;
        Ok(Self { root })
    }
}

impl Serialize for HdfsMountedRootSettingsV1 {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut fields = serializer.serialize_struct("HdfsMountedRootSettingsV1", 1)?;
        fields.serialize_field("absolutePath", self.root.absolute_path().as_str())?;
        fields.end()
    }
}

impl JsonSchema for HdfsMountedRootSettingsV1 {
    fn schema_name() -> String {
        "HdfsMountedRootSettingsV1".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        RootDto::json_schema(generator)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONNECTION_JSON: &str = r#"{
      "schemaVersion":1,"realm":"EXAMPLE.COM","clientPrincipal":"用户 name@EXAMPLE.COM",
      "kdcEndpoints":[{"host":"KDC.Example","port":88}],
      "nameNode":{"endpoint":{"host":"NN.Example","port":8020},"servicePrincipal":"nn/explicit@EXAMPLE.COM"},
      "dataNodeMappings":[{"advertisedEndpoint":{"host":"DN.Example","port":9866},"connectEndpoint":{"host":"127.0.0.1","port":9868},"servicePrincipal":"dn/explicit@EXAMPLE.COM"}],
      "protection":"aes256Sha2GssapiPrivacyV1"
    }"#;

    #[test]
    fn explicit_hdfs_settings_round_trip_preserves_canonical_identity_and_spelling() {
        let text = CONNECTION_JSON;
        let settings: HdfsConnectionSettingsV1 = serde_json::from_str(text).unwrap();
        assert_eq!(
            settings
                .config()
                .client_principal()
                .components()
                .collect::<Vec<_>>(),
            ["用户 name"]
        );
        assert_eq!(settings.config().namenode().endpoint().host(), "NN.Example");
        let serialized = serde_json::to_value(&settings).unwrap();
        assert_eq!(
            serialized,
            serde_json::from_str::<serde_json::Value>(text).unwrap()
        );
        assert_eq!(
            serde_json::from_value::<HdfsConnectionSettingsV1>(serialized).unwrap(),
            settings
        );
    }

    #[test]
    fn settings_decode_never_accepts_unknown_versions_fields_or_other_protection() {
        let valid: serde_json::Value = serde_json::from_str(CONNECTION_JSON).unwrap();
        let mut unsupported_version = valid.clone();
        unsupported_version["schemaVersion"] = serde_json::json!(2);
        assert!(serde_json::from_value::<HdfsConnectionSettingsV1>(unsupported_version).is_err());
        let mut unknown_field = valid.clone();
        unknown_field["defaultFS"] = serde_json::json!("hdfs://implicit");
        assert!(serde_json::from_value::<HdfsConnectionSettingsV1>(unknown_field).is_err());
        let mut other_protection = valid;
        other_protection["protection"] = serde_json::json!("authenticationOnly");
        assert!(serde_json::from_value::<HdfsConnectionSettingsV1>(other_protection).is_err());
    }

    #[test]
    fn settings_decode_applies_the_leaf_byte_identity_endpoint_and_map_policy() {
        let valid: serde_json::Value = serde_json::from_str(CONNECTION_JSON).unwrap();
        let mut foreign_service = valid.clone();
        foreign_service["nameNode"]["servicePrincipal"] = serde_json::json!("nn/explicit@OTHER");
        assert!(serde_json::from_value::<HdfsConnectionSettingsV1>(foreign_service).is_err());
        let mut noncanonical = valid.clone();
        noncanonical["clientPrincipal"] = serde_json::json!("u\\n@EXAMPLE.COM");
        assert!(serde_json::from_value::<HdfsConnectionSettingsV1>(noncanonical).is_err());
        let mut oversized_utf8 = valid.clone();
        oversized_utf8["clientPrincipal"] =
            serde_json::json!(format!("{}@EXAMPLE.COM", "用".repeat(350)));
        assert!(serde_json::from_value::<HdfsConnectionSettingsV1>(oversized_utf8).is_err());
        let mut no_explicit_port = valid.clone();
        no_explicit_port["kdcEndpoints"][0]["port"] = serde_json::json!(0);
        assert!(serde_json::from_value::<HdfsConnectionSettingsV1>(no_explicit_port).is_err());
        let mut too_many_kdcs = valid.clone();
        too_many_kdcs["kdcEndpoints"] =
            serde_json::json!(vec![serde_json::json!({"host":"kdc.example","port":88}); 9]);
        assert!(serde_json::from_value::<HdfsConnectionSettingsV1>(too_many_kdcs).is_err());
        let mut duplicate_map = valid;
        duplicate_map["dataNodeMappings"] = serde_json::json!([
            duplicate_map["dataNodeMappings"][0],
            duplicate_map["dataNodeMappings"][0]
        ]);
        assert!(serde_json::from_value::<HdfsConnectionSettingsV1>(duplicate_map).is_err());
    }

    #[test]
    fn mounted_root_settings_preserve_literal_path_and_reject_traversal() {
        let root: HdfsMountedRootSettingsV1 =
            serde_json::from_str(r#"{"absolutePath":"/warehouse/%2e%2e/用户"}"#).unwrap();
        assert_eq!(
            root.root().absolute_path().as_str(),
            "/warehouse/%2e%2e/用户"
        );
        assert_eq!(
            serde_json::to_string(&root).unwrap(),
            r#"{"absolutePath":"/warehouse/%2e%2e/用户"}"#
        );
        assert!(
            serde_json::from_str::<HdfsMountedRootSettingsV1>(
                r#"{"absolutePath":"/warehouse/../outside"}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<HdfsMountedRootSettingsV1>(
                r#"{"absolutePath":"/warehouse","prefix":"outside"}"#
            )
            .is_err()
        );
    }
}
