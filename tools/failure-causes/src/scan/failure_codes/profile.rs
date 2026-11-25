use serde::Deserialize;
use syn::{Attribute, Expr, Lit, Meta};

use super::super::cfg_value;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ProductSelection {
    pub plugins: Vec<String>,
    pub query: bool,
    pub generate: Vec<String>,
    #[serde(default)]
    pub test_controls: bool,
    #[serde(default)]
    pub developer_detail: bool,
    #[serde(default)]
    pub remote_sources: bool,
}

impl ProductSelection {
    pub(super) fn includes(&self, package: &str) -> bool {
        if package == "crates/prisena-generator" {
            return !self.generate.is_empty();
        }
        plugin_id(package).is_none_or(|id| self.plugins.iter().any(|plugin| plugin == id))
    }

    pub(super) fn includes_module(&self, module: &[String]) -> bool {
        if !self.includes(&module[0]) {
            return false;
        }
        // These producers serve jobs after admission of a remote Range Channel.
        self.remote_sources
            || !matches!(
                (
                    module[0].as_str(),
                    module.get(1).map(String::as_str),
                    module.get(2).map(String::as_str)
                ),
                ("crates/prisena-core", Some("range_job"), _)
                    | (
                        "crates/prisena-format-plugin-host",
                        Some("range_service"),
                        _
                    )
                    | (
                        "crates/prisena-format-worker-runtime",
                        Some("source_range"),
                        _
                    )
                    | (
                        "crates/prisena-format-worker-runtime",
                        Some("job"),
                        Some("range_supply")
                    )
                    | ("crates/prisena-plugin-sdk", Some("range_source"), _)
            )
    }

    pub(super) fn includes_attrs<'a>(
        &self,
        package: &str,
        attributes: impl IntoIterator<Item = &'a Attribute>,
    ) -> bool {
        attributes.into_iter().all(|attr| {
            !attr.path().is_ident("cfg")
                || attr.parse_args::<Meta>().ok().and_then(|condition| {
                    cfg_value(&condition, &|leaf| self.cfg_leaf(package, leaf))
                }) != Some(false)
        })
    }

    pub(super) fn cfg_expression(&self, package: &str, expr: &Expr) -> Option<bool> {
        let Expr::Macro(expression) = expr else {
            return None;
        };
        if !expression.mac.path.is_ident("cfg") {
            return None;
        }
        let condition = expression.mac.parse_body::<Meta>().ok()?;
        cfg_value(&condition, &|leaf| self.cfg_leaf(package, leaf))
    }

    fn cfg_leaf(&self, package: &str, condition: &Meta) -> Option<bool> {
        match condition {
            Meta::Path(path) if path.is_ident("test") => Some(false),
            Meta::Path(path) if path.is_ident("unix") => Some(true),
            Meta::Path(path) if path.is_ident("windows") => Some(false),
            Meta::Path(path)
                if package == "src-tauri" && path.is_ident("prisena_remote_sources") =>
            {
                Some(self.remote_sources)
            }
            Meta::NameValue(value) => {
                let Expr::Lit(value_expr) = &value.value else {
                    return None;
                };
                let Lit::Str(literal) = &value_expr.lit else {
                    return None;
                };
                let literal = literal.value();
                if value.path.is_ident("feature") {
                    return self.feature(package, &literal);
                }
                if value.path.is_ident("target_os") {
                    return Some(literal == "macos");
                }
                if value.path.is_ident("target_family") {
                    return Some(literal == "unix");
                }
                if value.path.is_ident("target_pointer_width") {
                    return Some(literal == "64");
                }
                None
            }
            _ => None,
        }
    }

    fn feature(&self, package: &str, name: &str) -> Option<bool> {
        Some(match name {
            "query" => self.query,
            "generate" => match plugin_id(package) {
                Some(id) => self.generate.iter().any(|plugin| plugin == id),
                None => !self.generate.is_empty(),
            },
            "developer-detail" => self.developer_detail,
            "query-test-controls" => self.test_controls,
            "remote-sources" => self.remote_sources,
            "hdfs" | "hdfs-kerberos" | "s3" | "sftp" | "ftps"
                if package == "crates/prisena-core" =>
            {
                self.remote_sources
            }
            // The default product disables these separately selected test, CLI
            // and remote profiles. Unknown cfg axes stay in the coverage set.
            "default"
            | "test-support"
            | "host-test-support"
            | "lifecycle-test-adapter"
            | "harness-inherit-stderr"
            | "development-loopback"
            | "storage-browser-measurements" => false,
            name => {
                let id = name.strip_prefix("plugin-")?;
                self.plugins.iter().any(|plugin| plugin == id)
            }
        })
    }
}

pub(super) fn plugin_id(package: &str) -> Option<&str> {
    package
        .strip_prefix("plugins/formats/")?
        .strip_suffix("/native")
}

pub(super) fn package_name(package: &str) -> String {
    if package == "src-tauri" {
        return "prisena".into();
    }
    match plugin_id(package) {
        Some(id) => format!("prisena-plugin-{id}"),
        None => package
            .strip_prefix("crates/")
            .unwrap_or(package)
            .to_owned(),
    }
}
