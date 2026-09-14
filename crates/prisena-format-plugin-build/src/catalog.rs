use std::collections::{BTreeMap, BTreeSet};

use prisena_format_plugin_contract::{
    CoarseBuildGroupKind, Sha256Digest, managed_function_catalog_v1,
};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::model::{BuildFailure, BuildFailureCode};

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BuildFunctionDefinition {
    pub function_id: String,
    pub owner_format_id: String,
    pub requires: Vec<String>,
    pub build_group: CoarseBuildGroupKind,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FormatBuildDefinition {
    pub format_id: &'static str,
    pub migrated: bool,
    pub inspect_roles: &'static [&'static str],
    pub query_roles: &'static [&'static str],
    pub generate_roles: &'static [&'static str],
    pub generate_helper: Option<&'static str>,
}

impl FormatBuildDefinition {
    pub fn roles(&self, group: CoarseBuildGroupKind) -> Vec<String> {
        let roles = match group {
            CoarseBuildGroupKind::Inspect => self.inspect_roles,
            CoarseBuildGroupKind::Query => self.query_roles,
            CoarseBuildGroupKind::Generate => self.generate_roles,
        };
        roles.iter().map(|role| (*role).to_owned()).collect()
    }
}

#[derive(Clone, Debug)]
pub(crate) struct BuildCatalog {
    formats: Vec<FormatBuildDefinition>,
    functions: Vec<BuildFunctionDefinition>,
}

impl BuildCatalog {
    pub fn managed() -> Self {
        Self {
            formats: vec![
                definition(
                    "parquet",
                    &[
                        "parquet.reader",
                        "parquet.capture",
                        "parquet.quick-look",
                        "parquet.preview",
                        "parquet.page-introspect",
                    ],
                    &["parquet.query-engine", "parquet.provider"],
                    &["parquet.tpch", "parquet.writer"],
                    None,
                ),
                definition(
                    "orc",
                    &[
                        "orc.reader",
                        "orc.capture",
                        "orc.quick-look",
                        "orc.preview",
                        "orc.stream-introspect",
                    ],
                    &["orc.query-engine", "orc.provider"],
                    &["orc.tpch", "orc.writer", "orc.helper-client"],
                    Some("generator.orc-native"),
                ),
                definition(
                    "avro",
                    &[
                        "avro.reader",
                        "avro.capture",
                        "avro.quick-look",
                        "avro.preview",
                        "avro.block-detail",
                    ],
                    &["avro.query-engine", "avro.provider"],
                    &["avro.tpch", "avro.writer"],
                    None,
                ),
                definition(
                    "csv",
                    &["csv.reader", "csv.capture", "csv.quick-look", "csv.preview"],
                    &["csv.query-engine", "csv.provider"],
                    &["csv.tpch", "csv.writer"],
                    None,
                ),
                definition(
                    "paimon",
                    &[
                        "paimon.reader",
                        "paimon.capture",
                        "paimon.provider-inventory",
                        "paimon.quick-look",
                        "paimon.logical-preview",
                        "paimon.child.parquet",
                        "paimon.child.orc",
                        "paimon.child.avro",
                    ],
                    &["paimon.query-engine", "paimon.provider"],
                    &["paimon.tpch", "paimon.writer", "paimon.writer.parquet"],
                    None,
                ),
                definition(
                    "iceberg",
                    &[
                        "iceberg.reader",
                        "iceberg.capture",
                        "iceberg.provider-inventory",
                        "iceberg.quick-look",
                        "iceberg.child.parquet",
                        "iceberg.child.orc",
                        "iceberg.child.avro",
                    ],
                    &["iceberg.query-engine", "iceberg.provider"],
                    &["iceberg.tpch", "iceberg.writer", "iceberg.writer.parquet"],
                    None,
                ),
                definition(
                    "delta",
                    &[
                        "delta.reader",
                        "delta.capture",
                        "delta.provider-inventory",
                        "delta.quick-look",
                        "delta.child.parquet",
                    ],
                    &["delta.query-engine", "delta.provider"],
                    &["delta.tpch", "delta.writer", "delta.writer.parquet"],
                    None,
                ),
                definition(
                    "hudi",
                    &[
                        "hudi.reader",
                        "hudi.capture",
                        "hudi.provider-inventory",
                        "hudi.quick-look",
                        "hudi.child.parquet",
                        "hudi.log-reader",
                    ],
                    &["hudi.query-engine", "hudi.provider"],
                    &[
                        "hudi.tpch",
                        "hudi.writer",
                        "hudi.writer.parquet",
                        "hudi.helper-client",
                    ],
                    Some("generator.hudi-jvm"),
                ),
            ],
            functions: planned_function_catalog(),
        }
    }

    #[cfg(test)]
    pub fn with_migrated(migrated: &[&str]) -> Self {
        let migrated = migrated.iter().copied().collect::<BTreeSet<_>>();
        let mut catalog = Self::managed();
        for format in &mut catalog.formats {
            format.migrated = migrated.contains(format.format_id);
        }
        catalog
    }

    pub fn get(&self, format_id: &str) -> Option<&FormatBuildDefinition> {
        self.formats
            .iter()
            .find(|format| format.format_id == format_id)
    }

    pub fn all(&self) -> impl Iterator<Item = &FormatBuildDefinition> {
        self.formats.iter()
    }

    pub fn functions(&self) -> impl Iterator<Item = &BuildFunctionDefinition> {
        self.functions.iter()
    }

    pub fn validate(&self) -> Result<(), BuildFailure> {
        let formats = self
            .formats
            .iter()
            .map(|format| format.format_id)
            .collect::<BTreeSet<_>>();
        if formats.len() != self.formats.len() {
            return Err(invalid_catalog("duplicate-format"));
        }
        for format in &self.formats {
            if !valid_id(format.format_id)
                || [
                    format.inspect_roles,
                    format.query_roles,
                    format.generate_roles,
                ]
                .into_iter()
                .flatten()
                .any(|role| !valid_id(role))
                || format
                    .generate_helper
                    .is_some_and(|helper| !valid_id(helper))
            {
                return Err(invalid_catalog("format-definition"));
            }
        }

        let functions = self
            .functions
            .iter()
            .map(|function| (function.function_id.as_str(), function))
            .collect::<BTreeMap<_, _>>();
        if functions.len() != self.functions.len() {
            return Err(invalid_catalog("duplicate-function"));
        }
        for format in &formats {
            for (suffix, group) in [
                ("recognize", CoarseBuildGroupKind::Inspect),
                ("open", CoarseBuildGroupKind::Inspect),
                ("query", CoarseBuildGroupKind::Query),
                ("generate", CoarseBuildGroupKind::Generate),
            ] {
                let function_id = format!("{format}.{suffix}");
                if functions
                    .get(function_id.as_str())
                    .is_none_or(|function| function.build_group != group)
                {
                    return Err(invalid_catalog("missing-base-function"));
                }
            }
        }
        for function in functions.values() {
            if !valid_id(&function.function_id)
                || !formats.contains(function.owner_format_id.as_str())
                || !function
                    .function_id
                    .starts_with(&format!("{}.", function.owner_format_id))
            {
                return Err(invalid_catalog("function-definition"));
            }
            for required in &function.requires {
                let Some(required) = functions.get(required.as_str()) else {
                    return Err(invalid_catalog("unknown-prerequisite"));
                };
                if required.owner_format_id != function.owner_format_id {
                    return Err(invalid_catalog("cross-format-prerequisite"));
                }
            }
        }
        let mut resolved = BTreeSet::new();
        loop {
            let before = resolved.len();
            for function in functions.values() {
                if function
                    .requires
                    .iter()
                    .all(|required| resolved.contains(required.as_str()))
                {
                    resolved.insert(function.function_id.as_str());
                }
            }
            if resolved.len() == functions.len() {
                return Ok(());
            }
            if resolved.len() == before {
                return Err(invalid_catalog("function-cycle"));
            }
        }
    }

    pub fn sha256(&self) -> Result<Sha256Digest, BuildFailure> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Material<'a> {
            formats: &'a [FormatBuildDefinition],
            functions: &'a [BuildFunctionDefinition],
        }
        let bytes = serde_json::to_vec(&Material {
            formats: &self.formats,
            functions: &self.functions,
        })
        .map_err(|_| invalid_catalog("catalog-identity"))?;
        let digest = Sha256::digest(bytes);
        let mut value = String::with_capacity(64);
        use std::fmt::Write as _;
        for byte in digest {
            write!(&mut value, "{byte:02x}").expect("writing to a String cannot fail");
        }
        Ok(Sha256Digest(value))
    }
}

fn invalid_catalog(subject: &str) -> BuildFailure {
    BuildFailure::new(BuildFailureCode::InvalidCatalog, subject)
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 160
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-')
        })
}

fn definition(
    format_id: &'static str,
    inspect_roles: &'static [&'static str],
    query_roles: &'static [&'static str],
    generate_roles: &'static [&'static str],
    generate_helper: Option<&'static str>,
) -> FormatBuildDefinition {
    FormatBuildDefinition {
        format_id,
        migrated: false,
        inspect_roles,
        query_roles,
        generate_roles,
        generate_helper,
    }
}

fn planned_function_catalog() -> Vec<BuildFunctionDefinition> {
    // Reuse every descriptor that has reached startup admission. The explicit
    // definitions below are plan-only handoff data for unmigrated formats; a
    // cutover moves that format into the managed runtime catalog and removes
    // its matching block here. Duplicate IDs fail catalog validation.
    let mut functions = managed_function_catalog_v1()
        .functions
        .into_iter()
        .map(|function| BuildFunctionDefinition {
            function_id: function.function_id,
            owner_format_id: function.owner_format_id,
            requires: function.requires,
            build_group: function.build_group,
        })
        .collect::<Vec<_>>();

    add_format_functions(
        &mut functions,
        "orc",
        &[
            ("schema", "open"),
            ("stripes", "open"),
            ("streams", "stripes"),
            ("quick-look", "open"),
            ("preview", "open"),
            ("stream-introspect", "streams"),
        ],
    );
    add_format_functions(
        &mut functions,
        "avro",
        &[
            ("header", "open"),
            ("schema", "open"),
            ("blocks", "open"),
            ("quick-look", "open"),
            ("preview", "open"),
            ("block-detail", "blocks"),
        ],
    );
    add_format_functions(
        &mut functions,
        "csv",
        &[
            ("contract", "open"),
            ("quick-look", "open"),
            ("preview", "open"),
        ],
    );
    add_format_functions(
        &mut functions,
        "iceberg",
        &[
            ("snapshot", "open"),
            ("schema", "open"),
            ("partition-specs", "open"),
            ("sort-orders", "open"),
            ("manifests", "open"),
            ("files", "open"),
            ("retained-values", "open"),
            ("quick-look", "open"),
        ],
    );
    for (family, detail) in [
        ("parquet", "page-introspect"),
        ("orc", "stream-introspect"),
        ("avro", "block-detail"),
    ] {
        add_child_functions(&mut functions, "iceberg", family, "files", detail);
    }
    add_format_functions(
        &mut functions,
        "delta",
        &[
            ("revision", "open"),
            ("log", "open"),
            ("files", "open"),
            ("change-data", "open"),
            ("tombstones", "open"),
            ("provider-inventory", "open"),
            ("quick-look", "open"),
        ],
    );
    add_child_functions(
        &mut functions,
        "delta",
        "parquet",
        "files",
        "page-introspect",
    );
    add_format_functions(
        &mut functions,
        "hudi",
        &[
            ("revision", "open"),
            ("timeline", "open"),
            ("layout", "open"),
            ("artifacts", "open"),
            ("files", "open"),
            ("retained-values", "open"),
            ("provider-inventory", "open"),
            ("quick-look", "open"),
        ],
    );
    add_child_functions(
        &mut functions,
        "hudi",
        "parquet",
        "files",
        "page-introspect",
    );

    functions.sort_by(|left, right| left.function_id.cmp(&right.function_id));
    functions
}

fn add_format_functions(
    functions: &mut Vec<BuildFunctionDefinition>,
    format_id: &str,
    inspect_functions: &[(&str, &str)],
) {
    let recognize = format!("{format_id}.recognize");
    let open = format!("{format_id}.open");
    add_function(
        functions,
        &recognize,
        format_id,
        &[],
        CoarseBuildGroupKind::Inspect,
    );
    add_function(
        functions,
        &open,
        format_id,
        &[&recognize],
        CoarseBuildGroupKind::Inspect,
    );
    for (function, prerequisite) in inspect_functions {
        add_function(
            functions,
            &format!("{format_id}.{function}"),
            format_id,
            &[&format!("{format_id}.{prerequisite}")],
            CoarseBuildGroupKind::Inspect,
        );
    }
    add_function(
        functions,
        &format!("{format_id}.query"),
        format_id,
        &[&open],
        CoarseBuildGroupKind::Query,
    );
    add_function(
        functions,
        &format!("{format_id}.generate"),
        format_id,
        &[],
        CoarseBuildGroupKind::Generate,
    );
}

fn add_child_functions(
    functions: &mut Vec<BuildFunctionDefinition>,
    parent: &str,
    family: &str,
    parent_prerequisite: &str,
    detail: &str,
) {
    let structure = format!("{parent}.child.{family}.structure");
    add_function(
        functions,
        &structure,
        parent,
        &[&format!("{parent}.{parent_prerequisite}")],
        CoarseBuildGroupKind::Inspect,
    );
    for function in ["preview", detail] {
        add_function(
            functions,
            &format!("{parent}.child.{family}.{function}"),
            parent,
            &[&structure],
            CoarseBuildGroupKind::Inspect,
        );
    }
}

fn add_function(
    functions: &mut Vec<BuildFunctionDefinition>,
    function_id: &str,
    owner_format_id: &str,
    requires: &[&str],
    build_group: CoarseBuildGroupKind,
) {
    functions.push(BuildFunctionDefinition {
        function_id: function_id.into(),
        owner_format_id: owner_format_id.into(),
        requires: requires.iter().map(|value| (*value).into()).collect(),
        build_group,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planned_function_catalog_is_complete_unique_and_acyclic() {
        let catalog = BuildCatalog::managed();
        catalog.validate().unwrap();
        assert_eq!(
            catalog.sha256().unwrap(),
            BuildCatalog::managed().sha256().unwrap()
        );
        assert_ne!(
            catalog.sha256().unwrap(),
            BuildCatalog::with_migrated(&["parquet"]).sha256().unwrap()
        );
        let formats = catalog
            .all()
            .map(|format| format.format_id)
            .collect::<BTreeSet<_>>();
        assert_eq!(formats.len(), 8);
        let functions = catalog
            .functions()
            .map(|function| (function.function_id.as_str(), function))
            .collect::<BTreeMap<_, _>>();
        assert_eq!(functions.len(), 110);
        assert_eq!(functions.len(), catalog.functions().count());

        for format in &formats {
            for suffix in ["recognize", "open", "query", "generate"] {
                assert!(functions.contains_key(format!("{format}.{suffix}").as_str()));
            }
        }
        for function in functions.values() {
            assert!(formats.contains(function.owner_format_id.as_str()));
            assert!(
                function
                    .function_id
                    .starts_with(&format!("{}.", function.owner_format_id))
            );
            for prerequisite in &function.requires {
                let required = functions
                    .get(prerequisite.as_str())
                    .unwrap_or_else(|| panic!("unknown prerequisite {prerequisite}"));
                assert_eq!(required.owner_format_id, function.owner_format_id);
            }
        }

        let mut resolved = BTreeSet::new();
        loop {
            let before = resolved.len();
            for function in functions.values() {
                if function
                    .requires
                    .iter()
                    .all(|required| resolved.contains(required.as_str()))
                {
                    resolved.insert(function.function_id.as_str());
                }
            }
            if resolved.len() == functions.len() {
                break;
            }
            assert_ne!(resolved.len(), before, "function prerequisite cycle");
        }
    }

    #[test]
    fn invalid_planning_catalog_fails_closed() {
        let mut catalog = BuildCatalog::managed();
        let function_id = catalog.functions[0].function_id.clone();
        catalog.functions[0].requires = vec![function_id];
        assert_eq!(
            catalog.validate().unwrap_err().code,
            BuildFailureCode::InvalidCatalog
        );
    }
}
