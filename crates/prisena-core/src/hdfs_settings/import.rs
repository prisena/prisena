//! A local Hadoop configuration projection for the new Connection form.
//! The selected configuration contributes literal values to a draft.

use super::v2::{AddressModeDto, MinimumProtectionDto, NameNodeDto};
use prisena_hdfs_contract::{Endpoint, HostKind, Principal};
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::{BTreeMap, btree_map::Entry};

const NAME_SERVICES: &str = "dfs.nameservices";
const DEFAULT_FILESYSTEM: &str = "fs.defaultFS";
const NAME_NODES: &str = "dfs.ha.namenodes";
const RPC_ADDRESS: &str = "dfs.namenode.rpc-address";
const SERVICE_PRINCIPAL: &str = "dfs.namenode.kerberos.principal";
const AUTHENTICATION: &str = "hadoop.security.authentication";
const RPC_PROTECTION: &str = "hadoop.rpc.protection";
const TRANSFER_PROTECTION: &str = "dfs.data.transfer.protection";
const ENCRYPT_TRANSFER: &str = "dfs.encrypt.data.transfer";
const DATA_NODE_HOSTNAME: &str = "dfs.client.use.datanode.hostname";

#[derive(Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum HdfsConfigurationImport {
    Canceled,
    Draft {
        draft: HdfsConfigurationDraft,
    },
    Rejected {
        reason: HdfsConfigurationImportFailure,
    },
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HdfsConfigurationDraft {
    #[schemars(regex(pattern = r"^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$"))]
    nameservice: String,
    authentication: HdfsConfigurationAuthentication,
    #[schemars(length(min = 1, max = 8))]
    name_nodes: Vec<NameNodeDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Vec<HadoopProtection>", length(min = 1, max = 3))]
    name_node_protection: Option<Vec<HadoopProtection>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Vec<HadoopProtection>", length(min = 1, max = 3))]
    data_node_protection: Option<Vec<HadoopProtection>>,
    minimum_protection: MinimumProtectionDto,
    data_node_address_mode: AddressModeDto,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
enum HadoopProtection {
    Authentication,
    Integrity,
    Privacy,
}

#[derive(Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum HdfsConfigurationAuthentication {
    Simple,
    Kerberos {
        #[schemars(length(min = 1, max = 255))]
        realm: String,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HdfsConfigurationImportFailure {
    PickerUnavailable,
    FileUnreadable,
    FileTooLarge,
    InvalidXml,
    InvalidProperty,
    ConflictingProperty,
    InvalidNameservice,
    AmbiguousNameservice,
    InvalidNameNodes,
    InvalidAuthentication,
    InvalidPrincipal,
    InvalidProtection,
    InvalidAddressMode,
}

use HdfsConfigurationImportFailure as Failure;

#[derive(Default)]
pub struct HadoopClientProperties(BTreeMap<String, String>);

impl HadoopClientProperties {
    pub fn insert(&mut self, name: &str, value: &str) -> Result<(), Failure> {
        let name = name.trim();
        if !matches!(
            name,
            NAME_SERVICES
                | DEFAULT_FILESYSTEM
                | SERVICE_PRINCIPAL
                | AUTHENTICATION
                | RPC_PROTECTION
                | TRANSFER_PROTECTION
                | ENCRYPT_TRANSFER
                | DATA_NODE_HOSTNAME
        ) && ![NAME_NODES, RPC_ADDRESS, SERVICE_PRINCIPAL]
            .iter()
            .any(|prefix| {
                name.strip_prefix(prefix)
                    .is_some_and(|suffix| suffix.starts_with('.'))
            })
        {
            return Ok(());
        }
        let value = value.trim();
        if name.len() > 300 || value.len() > 4_096 || value.contains("${") {
            return Err(Failure::InvalidProperty);
        }
        match self.0.entry(name.to_owned()) {
            Entry::Vacant(entry) => {
                entry.insert(value.to_owned());
            }
            Entry::Occupied(entry) if entry.get() != value => {
                return Err(Failure::ConflictingProperty);
            }
            Entry::Occupied(_) => {}
        }
        Ok(())
    }

    pub fn into_draft(self) -> Result<HdfsConfigurationDraft, Failure> {
        let chosen = self.nameservice()?;
        let kerberos = match self.get(AUTHENTICATION).unwrap_or("simple") {
            value if value.eq_ignore_ascii_case("simple") => false,
            value if value.eq_ignore_ascii_case("kerberos") => true,
            _ => return Err(Failure::InvalidAuthentication),
        };
        let endpoints = self.name_nodes(chosen)?;
        let mut realm = None;
        let mut name_nodes = Vec::with_capacity(endpoints.len());
        for (id, endpoint) in endpoints {
            let service_principal = if kerberos {
                let principal = self.service_principal(chosen, id, &endpoint)?;
                if realm
                    .as_deref()
                    .is_some_and(|existing| existing != principal.realm())
                {
                    return Err(Failure::InvalidPrincipal);
                }
                realm.get_or_insert_with(|| principal.realm().to_owned());
                Some(principal.as_str().to_owned())
            } else {
                None
            };
            name_nodes.push(NameNodeDto {
                endpoint: (&endpoint).into(),
                service_principal,
            });
        }
        let authentication = realm.map_or(HdfsConfigurationAuthentication::Simple, |realm| {
            HdfsConfigurationAuthentication::Kerberos { realm }
        });
        let data_node_address_mode =
            if self.read_bool(DATA_NODE_HOSTNAME, Failure::InvalidAddressMode)? {
                AddressModeDto::Hostname
            } else {
                AddressModeDto::Ip
            };
        let name_node_protection = self
            .get(RPC_PROTECTION)
            .map(protection_options)
            .transpose()?;
        let data_node_protection = self.data_node_protection()?;
        // AES/CTR privacy on a DataNode does not supply keyed payload
        // integrity. Preset a shared policy only when every choice satisfies it.
        let minimum_protection = match (
            kerberos,
            name_node_protection.as_deref(),
            data_node_protection.as_deref(),
        ) {
            (true, Some([HadoopProtection::Privacy]), Some([HadoopProtection::Privacy])) => {
                MinimumProtectionDto::PrivacyRequired
            }
            (true, Some(rpc), Some([HadoopProtection::Integrity]))
                if !rpc.contains(&HadoopProtection::Authentication) =>
            {
                MinimumProtectionDto::IntegrityRequired
            }
            _ => MinimumProtectionDto::FollowCluster,
        };
        Ok(HdfsConfigurationDraft {
            nameservice: chosen.to_owned(),
            authentication,
            name_nodes,
            name_node_protection,
            data_node_protection,
            minimum_protection,
            data_node_address_mode,
        })
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    fn nameservice(&self) -> Result<&str, Failure> {
        let declared = self.get(NAME_SERVICES).ok_or(Failure::InvalidNameservice)?;
        let ids = identifiers(declared, 32, true).ok_or(Failure::InvalidNameservice)?;
        if let Some(default) = self.get(DEFAULT_FILESYSTEM) {
            let authority = default
                .strip_prefix("hdfs://")
                .ok_or(Failure::InvalidNameservice)?;
            let authority = authority.strip_suffix('/').unwrap_or(authority);
            return ids
                .into_iter()
                .find(|name| *name == authority)
                .ok_or(Failure::InvalidNameservice);
        }
        match ids.as_slice() {
            [name] => Ok(name),
            _ => Err(Failure::AmbiguousNameservice),
        }
    }

    fn name_nodes(&self, nameservice: &str) -> Result<Vec<(Option<&str>, Endpoint)>, Failure> {
        let ids = match self.get(&format!("{NAME_NODES}.{nameservice}")) {
            Some(ids) => identifiers(ids, 8, false)
                .ok_or(Failure::InvalidNameNodes)?
                .into_iter()
                .map(Some)
                .collect(),
            None => vec![None],
        };
        let mut endpoints = Vec::with_capacity(ids.len());
        for id in ids {
            let key = match id {
                Some(id) => format!("{RPC_ADDRESS}.{nameservice}.{id}"),
                None => format!("{RPC_ADDRESS}.{nameservice}"),
            };
            let stored = self.get(&key).ok_or(Failure::InvalidNameNodes)?;
            let endpoint = explicit_endpoint(stored).ok_or(Failure::InvalidNameNodes)?;
            if endpoints.iter().any(|(_, previous)| previous == &endpoint) {
                return Err(Failure::InvalidNameNodes);
            }
            endpoints.push((id, endpoint));
        }
        Ok(endpoints)
    }

    fn service_principal(
        &self,
        nameservice: &str,
        id: Option<&str>,
        endpoint: &Endpoint,
    ) -> Result<Principal, Failure> {
        let name = id
            .and_then(|id| self.get(&format!("{SERVICE_PRINCIPAL}.{nameservice}.{id}")))
            .or_else(|| self.get(&format!("{SERVICE_PRINCIPAL}.{nameservice}")))
            .or_else(|| self.get(SERVICE_PRINCIPAL))
            .ok_or(Failure::InvalidPrincipal)?;
        let principal = Principal::new(name).map_err(|_| Failure::InvalidPrincipal)?;
        let [service, instance] = principal.components().collect::<Vec<_>>()[..] else {
            return Err(Failure::InvalidPrincipal);
        };
        if instance != "_HOST" {
            return Ok(principal);
        }
        if endpoint.host_kind() != HostKind::Dns {
            return Err(Failure::InvalidPrincipal);
        }
        Principal::from_parts(
            &[service, &endpoint.host().to_ascii_lowercase()],
            principal.realm(),
        )
        .map_err(|_| Failure::InvalidPrincipal)
    }

    fn data_node_protection(&self) -> Result<Option<Vec<HadoopProtection>>, Failure> {
        let transfer = self
            .get(TRANSFER_PROTECTION)
            .filter(|value| !value.is_empty())
            .map(protection_options)
            .transpose()?;
        if self.read_bool(ENCRYPT_TRANSFER, Failure::InvalidProtection)? {
            Ok(Some(vec![HadoopProtection::Privacy]))
        } else {
            Ok(transfer)
        }
    }

    fn read_bool(&self, property: &str, failure: Failure) -> Result<bool, Failure> {
        match self.get(property).unwrap_or("false") {
            value if value.eq_ignore_ascii_case("true") => Ok(true),
            value if value.eq_ignore_ascii_case("false") => Ok(false),
            _ => Err(failure),
        }
    }
}

fn identifiers(value: &str, max: usize, allow_dot: bool) -> Option<Vec<&str>> {
    let mut ids = Vec::new();
    for id in value.split(',').map(str::trim) {
        if id.len() > 128
            || !id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
            || !id.bytes().all(|b| {
                b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || (allow_dot && b == b'.')
            })
            || ids.len() == max
            || ids.contains(&id)
        {
            return None;
        }
        ids.push(id);
    }
    Some(ids)
}

fn explicit_endpoint(value: &str) -> Option<Endpoint> {
    let (host, port) = value.rsplit_once(':')?;
    if port.len() > 5 || !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let endpoint = if let Some(ip) = host.strip_prefix('[').and_then(|ip| ip.strip_suffix(']')) {
        let endpoint = Endpoint::new(ip, port.parse().ok()?).ok()?;
        (endpoint.host_kind() == HostKind::Ipv6).then_some(endpoint)?
    } else {
        if host.contains(':') {
            return None;
        }
        Endpoint::new(host, port.parse().ok()?).ok()?
    };
    (!endpoint.ip_addr().is_some_and(|ip| ip.is_unspecified())).then_some(endpoint)
}

fn protection_options(value: &str) -> Result<Vec<HadoopProtection>, Failure> {
    use HadoopProtection::*;
    let mut choices = Vec::with_capacity(3);
    for option in value.split(',').map(str::trim) {
        let choice = match option.to_ascii_lowercase().as_str() {
            "authentication" => Authentication,
            "integrity" => Integrity,
            "privacy" => Privacy,
            _ => return Err(Failure::InvalidProtection),
        };
        if !choices.contains(&choice) {
            choices.push(choice);
        }
    }
    Ok(choices)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn properties(entries: &[(&str, &str)]) -> HadoopClientProperties {
        let mut properties = HadoopClientProperties::default();
        for (name, value) in entries {
            properties.insert(name, value).unwrap();
        }
        properties
    }

    #[test]
    fn selects_the_declared_nameservice_and_preserves_the_explicit_peer_order() {
        let draft = properties(&[
            (NAME_SERVICES, "archive, data.example"),
            (DEFAULT_FILESYSTEM, "hdfs://data.example/"),
            ("dfs.ha.namenodes.data.example", "second, first"),
            (
                "dfs.namenode.rpc-address.data.example.first",
                "[2001:db8::1]:8020",
            ),
            (
                "dfs.namenode.rpc-address.data.example.second",
                "Second.example:8021",
            ),
            (DATA_NODE_HOSTNAME, "true"),
        ])
        .into_draft()
        .unwrap();
        assert_eq!(
            serde_json::to_value(draft).unwrap(),
            json!({
                "nameservice": "data.example",
                "authentication": { "kind": "simple" },
                "nameNodes": [
                    { "endpoint": { "host": "Second.example", "port": 8021 } },
                    { "endpoint": { "host": "2001:db8::1", "port": 8020 } }
                ],
                "minimumProtection": "followCluster",
                "dataNodeAddressMode": "hostname"
            })
        );
    }

    #[test]
    fn resolves_only_the_literal_host_template_and_keeps_exact_service_overrides() {
        let draft = properties(&[
            (NAME_SERVICES, "lake"),
            ("dfs.ha.namenodes.lake", "a, b"),
            ("dfs.namenode.rpc-address.lake.a", "First.Example:8020"),
            ("dfs.namenode.rpc-address.lake.b", "192.0.2.2:8021"),
            (AUTHENTICATION, "kerberos"),
            (SERVICE_PRINCIPAL, "nn/_HOST@EXAMPLE.COM"),
            (
                "dfs.namenode.kerberos.principal.lake.b",
                "nn/second.example@EXAMPLE.COM",
            ),
            (RPC_PROTECTION, "privacy, integrity"),
            (TRANSFER_PROTECTION, "authentication,privacy"),
        ])
        .into_draft()
        .unwrap();
        assert_eq!(
            serde_json::to_value(draft).unwrap(),
            json!({
                "nameservice": "lake",
                "authentication": { "kind": "kerberos", "realm": "EXAMPLE.COM" },
                "nameNodes": [
                    { "endpoint": { "host": "First.Example", "port": 8020 }, "servicePrincipal": "nn/first.example@EXAMPLE.COM" },
                    { "endpoint": { "host": "192.0.2.2", "port": 8021 }, "servicePrincipal": "nn/second.example@EXAMPLE.COM" }
                ],
                "nameNodeProtection": ["privacy", "integrity"],
                "dataNodeProtection": ["authentication", "privacy"],
                "minimumProtection": "followCluster",
                "dataNodeAddressMode": "ip"
            })
        );
    }

    #[test]
    fn chooses_compatible_shared_protection_and_keeps_asymmetric_xml_evidence() {
        let base = [
            (NAME_SERVICES, "lake"),
            ("dfs.namenode.rpc-address.lake", "nn.example:8020"),
            (AUTHENTICATION, "kerberos"),
            (SERVICE_PRINCIPAL, "nn/_HOST@EXAMPLE.COM"),
        ];
        for (rpc, transfer, encrypted, shown, expected) in [
            (
                "authentication",
                "",
                "true",
                json!(["privacy"]),
                "followCluster",
            ),
            ("integrity", "", "true", json!(["privacy"]), "followCluster"),
            ("privacy", "", "true", json!(["privacy"]), "privacyRequired"),
            (
                "Integrity",
                "integrity,privacy",
                "false",
                json!(["integrity", "privacy"]),
                "followCluster",
            ),
            (
                "privacy",
                "integrity",
                "false",
                json!(["integrity"]),
                "integrityRequired",
            ),
        ] {
            let mut properties = properties(&base);
            properties.insert(RPC_PROTECTION, rpc).unwrap();
            properties.insert(TRANSFER_PROTECTION, transfer).unwrap();
            properties.insert(ENCRYPT_TRANSFER, encrypted).unwrap();
            let draft = serde_json::to_value(properties.into_draft().unwrap()).unwrap();
            assert_eq!(
                draft["nameNodeProtection"],
                json!([rpc.to_ascii_lowercase()])
            );
            assert_eq!(draft["dataNodeProtection"], shown);
            assert_eq!(draft["minimumProtection"], expected);
        }
        let missing_rpc = serde_json::to_value(properties(&base).into_draft().unwrap()).unwrap();
        assert!(missing_rpc.get("nameNodeProtection").is_none());
        assert!(missing_rpc.get("dataNodeProtection").is_none());
        assert_eq!(missing_rpc["minimumProtection"], "followCluster");
        assert_eq!(missing_rpc["nameNodes"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn skips_unrelated_properties_and_refuses_conflicts_and_substitution() {
        let mut properties = properties(&[
            (NAME_SERVICES, "lake"),
            (NAME_SERVICES, " lake "),
            (
                "hadoop.security.credential.provider.path",
                "jceks://file/${secret}",
            ),
        ]);
        assert_eq!(properties.0.len(), 1);
        assert_eq!(
            properties.insert(NAME_SERVICES, "other"),
            Err(Failure::ConflictingProperty)
        );
        assert_eq!(
            properties.insert("dfs.namenode.rpc-address.lake", "${env:NN}"),
            Err(Failure::InvalidProperty)
        );
    }

    #[test]
    fn rejects_ambiguous_selection_duplicate_peers_and_unresolved_principals() {
        assert_eq!(
            properties(&[(NAME_SERVICES, "a,b")]).into_draft().err(),
            Some(Failure::AmbiguousNameservice)
        );
        for invalid_default in [
            "viewfs://lake",
            "hdfs://other",
            "hdfs://lake/browse",
            "hdfs://lake:8020",
        ] {
            assert_eq!(
                properties(&[
                    (NAME_SERVICES, "lake"),
                    (DEFAULT_FILESYSTEM, invalid_default)
                ])
                .into_draft()
                .err(),
                Some(Failure::InvalidNameservice)
            );
        }
        let base = [
            (NAME_SERVICES, "lake"),
            ("dfs.ha.namenodes.lake", "a, b"),
            ("dfs.namenode.rpc-address.lake.a", "Peer.Example:8020"),
            ("dfs.namenode.rpc-address.lake.b", "peer.example:8020"),
        ];
        assert_eq!(
            properties(&base).into_draft().err(),
            Some(Failure::InvalidNameNodes)
        );
        for address in [
            "::1:8020",
            "0.0.0.0:8020",
            "[::]:8020",
            "none:0",
            "nn.example",
        ] {
            assert_eq!(
                properties(&[
                    (NAME_SERVICES, "lake"),
                    ("dfs.namenode.rpc-address.lake", address)
                ])
                .into_draft()
                .err(),
                Some(Failure::InvalidNameNodes)
            );
        }
        let ambiguous = properties(&[
            (NAME_SERVICES, "lake"),
            ("dfs.namenode.rpc-address.lake", "127.0.0.1:8020"),
            (AUTHENTICATION, "kerberos"),
            (SERVICE_PRINCIPAL, "nn/_HOST@EXAMPLE.COM"),
        ]);
        assert_eq!(
            ambiguous.into_draft().err(),
            Some(Failure::InvalidPrincipal)
        );
    }
}
