//! The separately versioned credential-free Application Settings exchange.

use super::*;

pub const PORTABLE_SETTINGS_MAX_BYTES: u64 = MAX_SETTINGS_BYTES;
const PORTABLE_SETTINGS_FORMAT: &str = "prisena.portable-connection-settings";
const PORTABLE_SETTINGS_SCHEMA_VERSION: u64 = 7;
const PORTABLE_V6_SCHEMA_VERSION: u64 = 6;
const PORTABLE_V5_SCHEMA_VERSION: u64 = 5;

/// A credential-free portable desired-settings document was invalid.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PortableSettingsError {
    TooLarge,
    Invalid,
    UnsupportedHdfsV2,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableSettingsDocumentV1 {
    format: String,
    schema_version: u64,
    pub(crate) connections: Vec<PortableConnectionV1>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PortableSettingsDocumentV2 {
    format: String,
    schema_version: u64,
    connections: Vec<PortableConnectionV1>,
    #[serde(default)]
    appearance: Option<AppearanceSection>,
    #[serde(default)]
    query_engine: Option<QueryEngineSection>,
    #[serde(default)]
    open_budget: Option<OpenBudgetSection>,
    #[serde(default)]
    evidence: Option<EvidenceSection>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableSettingsDocumentV7 {
    format: String,
    schema_version: u64,
    pub(crate) connections: Vec<PortableConnectionV7>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) appearance: Option<AppearanceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) query_engine: Option<QueryEngineSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) open_budget: Option<OpenBudgetSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) evidence: Option<EvidenceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) worker_jobs: Option<WorkerJobsSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) plugin_defaults: Option<PluginDefaultsSection>,
}

impl PortableSettingsDocumentV7 {
    fn carries(
        &self,
        access: fn(&ConnectionAccess) -> bool,
        root: fn(&MountedRootScopeV1) -> bool,
    ) -> bool {
        self.connections.iter().any(|connection| {
            access(&connection.access)
                || connection
                    .mounted_roots
                    .iter()
                    .any(|mounted| root(&mounted.root))
        })
    }

    fn carries_sftp(&self) -> bool {
        self.carries(
            |access| access.sftp().is_some(),
            |root| root.sftp().is_some(),
        )
    }

    fn carries_ftps(&self) -> bool {
        self.carries(
            |access| access.ftps().is_some(),
            |root| root.ftps().is_some(),
        )
    }

    /// Portable V5 has V7's shape without an SFTP or FTPS Connection or Mount.
    fn migrate_v5(mut self) -> Option<Self> {
        if self.schema_version != PORTABLE_V5_SCHEMA_VERSION
            || self.carries_sftp()
            || self.carries_ftps()
        {
            return None;
        }
        self.schema_version = PORTABLE_SETTINGS_SCHEMA_VERSION;
        Some(self)
    }

    /// Portable V6 has V7's shape without an FTPS Connection or Mount.
    fn migrate_v6(mut self) -> Option<Self> {
        if self.schema_version != PORTABLE_V6_SCHEMA_VERSION || self.carries_ftps() {
            return None;
        }
        self.schema_version = PORTABLE_SETTINGS_SCHEMA_VERSION;
        Some(self)
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableSettingsDocumentV3 {
    format: String,
    schema_version: u64,
    pub(crate) connections: Vec<PortableConnectionV1>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) appearance: Option<AppearanceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) query_engine: Option<QueryEngineSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) open_budget: Option<OpenBudgetSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) evidence: Option<EvidenceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) worker_jobs: Option<WorkerJobsSection>,
}

impl PortableSettingsDocumentV1 {
    fn migrate(self) -> PortableSettingsDocumentV2 {
        PortableSettingsDocumentV2 {
            format: self.format,
            schema_version: 2,
            connections: self.connections,
            appearance: None,
            query_engine: None,
            open_budget: None,
            evidence: None,
        }
    }
}

impl PortableSettingsDocumentV2 {
    fn migrate(self) -> PortableSettingsDocumentV3 {
        PortableSettingsDocumentV3 {
            format: self.format,
            schema_version: 3,
            connections: self.connections,
            appearance: self.appearance,
            query_engine: self.query_engine,
            open_budget: self.open_budget,
            evidence: self.evidence,
            worker_jobs: None,
        }
    }
}

impl PortableSettingsDocumentV3 {
    fn migrate(self) -> PortableSettingsDocumentV7 {
        PortableSettingsDocumentV7 {
            format: self.format,
            schema_version: PORTABLE_SETTINGS_SCHEMA_VERSION,
            connections: self
                .connections
                .into_iter()
                .map(PortableConnectionV7::from)
                .collect(),
            appearance: self.appearance,
            query_engine: self.query_engine,
            open_budget: self.open_budget,
            evidence: self.evidence,
            worker_jobs: self.worker_jobs,
            plugin_defaults: None,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableConnectionV1 {
    pub(crate) display_name: String,
    pub(crate) presentation_order: u32,
    pub(crate) endpoint: ConnectionEndpoint,
    pub(crate) addressing: Addressing,
    pub(crate) transport: TransportSecurity,
    pub(crate) mounted_roots: Vec<PortableMountedRootV1>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableMountedRootV1 {
    pub(crate) display_name: String,
    pub(crate) bucket: String,
    pub(crate) prefix: String,
    pub(crate) region_binding: RegionBinding,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableSettingsDocumentV4 {
    format: String,
    schema_version: u64,
    pub(crate) connections: Vec<PortableConnectionV1>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) appearance: Option<AppearanceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) query_engine: Option<QueryEngineSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) open_budget: Option<OpenBudgetSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) evidence: Option<EvidenceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) worker_jobs: Option<WorkerJobsSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) plugin_defaults: Option<PluginDefaultsSection>,
}
impl PortableSettingsDocumentV4 {
    fn migrate(self) -> PortableSettingsDocumentV7 {
        PortableSettingsDocumentV7 {
            format: self.format,
            schema_version: PORTABLE_SETTINGS_SCHEMA_VERSION,
            connections: self
                .connections
                .into_iter()
                .map(PortableConnectionV7::from)
                .collect(),
            appearance: self.appearance,
            query_engine: self.query_engine,
            open_budget: self.open_budget,
            evidence: self.evidence,
            worker_jobs: self.worker_jobs,
            plugin_defaults: self.plugin_defaults,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableConnectionV7 {
    pub(crate) display_name: String,
    pub(crate) presentation_order: u32,
    pub(crate) access: ConnectionAccess,
    pub(crate) mounted_roots: Vec<PortableMountedRootV7>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableMountedRootV7 {
    pub(crate) display_name: String,
    pub(crate) root: MountedRootScopeV1,
}

impl From<PortableConnectionV1> for PortableConnectionV7 {
    fn from(old: PortableConnectionV1) -> Self {
        Self {
            display_name: old.display_name,
            presentation_order: old.presentation_order,
            access: ConnectionAccess::S3(S3ConnectionAccess {
                endpoint: old.endpoint,
                addressing: old.addressing,
                transport: old.transport,
            }),
            mounted_roots: old
                .mounted_roots
                .into_iter()
                .map(|root| PortableMountedRootV7 {
                    display_name: root.display_name,
                    root: MountedRootScopeV1::S3(S3MountedRootV1 {
                        bucket: root.bucket,
                        prefix: root.prefix,
                        region_binding: root.region_binding,
                    }),
                })
                .collect(),
        }
    }
}

impl NativeSettings {
    /// Serializes portable non-secret preferences and desired Connection/Mount
    /// configuration. Local identity, bindings and tombstones never enter it.
    pub fn export_portable_settings(&self) -> Result<Vec<u8>, PortableSettingsError> {
        if minimum_schema_version(&self.snapshot.connections) == V9_SCHEMA_VERSION {
            return Err(PortableSettingsError::UnsupportedHdfsV2);
        }
        let mut connections = self.snapshot.connections.iter().collect::<Vec<_>>();
        connections.sort_by(|left, right| {
            left.presentation_order
                .cmp(&right.presentation_order)
                .then_with(|| left.connection_id.cmp(&right.connection_id))
        });
        let connections = connections
            .into_iter()
            .map(|connection| {
                let mut mounted_roots = self
                    .snapshot
                    .mounted_roots
                    .iter()
                    .filter(|mounted| mounted.connection_id == connection.connection_id)
                    .collect::<Vec<_>>();
                mounted_roots.sort_by(|left, right| left.mount_id.cmp(&right.mount_id));
                PortableConnectionV7 {
                    display_name: connection.display_name.clone(),
                    presentation_order: connection.presentation_order,
                    access: connection.access.clone(),
                    mounted_roots: mounted_roots
                        .into_iter()
                        .map(|mounted| PortableMountedRootV7 {
                            display_name: mounted.display_name.clone(),
                            root: mounted.root.clone(),
                        })
                        .collect(),
                }
            })
            .collect();
        let document = PortableSettingsDocumentV7 {
            format: PORTABLE_SETTINGS_FORMAT.to_owned(),
            schema_version: PORTABLE_SETTINGS_SCHEMA_VERSION,
            connections,
            appearance: Some(self.snapshot.appearance.clone())
                .filter(|section| !section.is_default()),
            query_engine: Some(self.snapshot.query_engine.clone())
                .filter(|section| !section.is_default()),
            open_budget: Some(self.snapshot.open_budget.clone())
                .filter(|section| !section.is_default()),
            evidence: Some(self.snapshot.evidence).filter(|section| !section.is_default()),
            worker_jobs: Some(self.snapshot.worker_jobs.clone())
                .filter(|section| !section.is_default()),
            plugin_defaults: Some(self.snapshot.plugin_defaults.clone())
                .filter(|section| !section.is_default()),
        };
        let serialized =
            serde_json::to_vec_pretty(&document).map_err(|_| PortableSettingsError::Invalid)?;
        if serialized.len() as u64 > MAX_SETTINGS_BYTES {
            return Err(PortableSettingsError::TooLarge);
        }
        Ok(serialized)
    }

    pub(crate) fn decode_portable_settings(
        bytes: &[u8],
    ) -> Result<PortableSettingsDocumentV7, PortableSettingsError> {
        if bytes.len() as u64 > MAX_SETTINGS_BYTES {
            return Err(PortableSettingsError::TooLarge);
        }
        let probe: SettingsDocumentProbe =
            serde_json::from_slice(bytes).map_err(|_| PortableSettingsError::Invalid)?;
        if probe.format != PORTABLE_SETTINGS_FORMAT
            || probe.schema_version > PORTABLE_SETTINGS_SCHEMA_VERSION
        {
            return Err(PortableSettingsError::Invalid);
        }
        let document = match probe.schema_version {
            PORTABLE_SETTINGS_SCHEMA_VERSION => {
                serde_json::from_slice(bytes).map_err(|_| PortableSettingsError::Invalid)?
            }
            PORTABLE_V6_SCHEMA_VERSION => {
                serde_json::from_slice::<PortableSettingsDocumentV7>(bytes)
                    .map_err(|_| PortableSettingsError::Invalid)?
                    .migrate_v6()
                    .ok_or(PortableSettingsError::Invalid)?
            }
            PORTABLE_V5_SCHEMA_VERSION => {
                serde_json::from_slice::<PortableSettingsDocumentV7>(bytes)
                    .map_err(|_| PortableSettingsError::Invalid)?
                    .migrate_v5()
                    .ok_or(PortableSettingsError::Invalid)?
            }
            4 => serde_json::from_slice::<PortableSettingsDocumentV4>(bytes)
                .map_err(|_| PortableSettingsError::Invalid)?
                .migrate(),
            3 => serde_json::from_slice::<PortableSettingsDocumentV3>(bytes)
                .map_err(|_| PortableSettingsError::Invalid)?
                .migrate(),
            2 => {
                let document = serde_json::from_slice::<PortableSettingsDocumentV2>(bytes)
                    .map_err(|_| PortableSettingsError::Invalid)?;
                if document.schema_version != 2 || document.format != PORTABLE_SETTINGS_FORMAT {
                    return Err(PortableSettingsError::Invalid);
                }
                document.migrate().migrate()
            }
            1 => serde_json::from_slice::<PortableSettingsDocumentV1>(bytes)
                .map_err(|_| PortableSettingsError::Invalid)?
                .migrate()
                .migrate()
                .migrate(),
            _ => return Err(PortableSettingsError::Invalid),
        };
        if !is_valid_portable_settings_document(&document) {
            return Err(PortableSettingsError::Invalid);
        }
        Ok(document)
    }
}

impl fmt::Display for PortableSettingsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => formatter.write_str("portable settings exceed the 8 MiB limit"),
            Self::Invalid => formatter.write_str("portable settings are invalid"),
            Self::UnsupportedHdfsV2 => {
                formatter.write_str("portable settings V7 cannot represent HDFS V2")
            }
        }
    }
}

impl std::error::Error for PortableSettingsError {}

fn is_valid_portable_settings_document(document: &PortableSettingsDocumentV7) -> bool {
    if document
        .plugin_defaults
        .as_ref()
        .is_some_and(|section| section.validate().is_err())
    {
        return false;
    }
    if document.format != PORTABLE_SETTINGS_FORMAT
        || document.schema_version != PORTABLE_SETTINGS_SCHEMA_VERSION
        || document.connections.len() > MAX_CONNECTIONS
    {
        return false;
    }
    if document
        .query_engine
        .as_ref()
        .is_some_and(|section| section.validate().is_err())
        || document
            .open_budget
            .as_ref()
            .is_some_and(|section| section.validate().is_err())
        || document
            .evidence
            .as_ref()
            .is_some_and(|section| section.validate().is_err())
        || document
            .worker_jobs
            .as_ref()
            .is_some_and(|section| section.validate().is_err())
    {
        return false;
    }
    let mut total_mounted_roots = 0usize;
    for connection in &document.connections {
        if connection.access.hdfs_v2().is_some()
            || !is_valid_display_name(&connection.display_name)
            || !is_valid_sftp_connection_name(&connection.access, &connection.display_name)
            || !is_valid_ftps_connection_name(&connection.access, &connection.display_name)
            || !match &connection.access {
                ConnectionAccess::S3(config) => {
                    is_valid_endpoint(&config.endpoint, config.transport)
                }
                ConnectionAccess::Hdfs(_)
                | ConnectionAccess::Sftp(_)
                | ConnectionAccess::Ftps(_) => true,
            }
            || connection.mounted_roots.len() > MAX_MOUNTS_PER_CONNECTION
        {
            return false;
        }
        total_mounted_roots = match total_mounted_roots.checked_add(connection.mounted_roots.len())
        {
            Some(total) if total <= MAX_MOUNTED_ROOTS => total,
            _ => return false,
        };
        for mounted_root in &connection.mounted_roots {
            if !is_valid_display_name(&mounted_root.display_name)
                || !is_valid_mounted_scope(&mounted_root.root, &connection.access)
            {
                return false;
            }
        }
    }
    true
}
