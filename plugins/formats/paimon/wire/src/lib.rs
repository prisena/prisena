//! Engine-free requests carried by the generic Inspection Document protocol.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PaimonPageSection {
    #[default]
    Overview,
    Schema,
    Snapshot,
    Manifests,
    Files,
    Index,
    Raw,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PaimonPageRequest {
    #[serde(default)]
    pub section: PaimonPageSection,
    #[serde(default)]
    pub offset: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 64))]
    pub field: Option<String>,
    #[serde(default)]
    pub raw_offset: u32,
    #[serde(default)]
    pub outline: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PaimonOpenRequest {}

/// The logical table's rows, or one append data file's; window fields belong
/// to DocumentRowsRequestV1. No source path, Snapshot, schema projection or
/// execution policy crosses here.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PaimonPreviewRequest {
    /// The append data file whose rows the window reads, by its manifest
    /// entry ordinal as the Data files page lists it; absent for the whole
    /// table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<u32>,
}

pub type PageRequest = PaimonPageRequest;
pub type Section = PaimonPageSection;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_requests_preserve_defaults_and_optional_fields() {
        let request: PageRequest = serde_json::from_str("{}").unwrap();
        assert_eq!(request.section, Section::Overview);
        assert_eq!(request.offset, 0);
        let value = serde_json::to_value(request).unwrap();
        assert!(value.get("member").is_none());
        assert!(value.get("rawOffset").is_some());
        assert!(serde_json::from_str::<PageRequest>(r#"{"member":-1}"#).is_err());
        assert!(serde_json::from_str::<PageRequest>(r#"{"unknown":1}"#).is_err());
        assert!(serde_json::from_str::<PaimonOpenRequest>(r#"{"snapshot":1}"#).is_err());
        assert!(serde_json::from_str::<PaimonPreviewRequest>("{}").is_ok());
        for request in [
            r#"{"scope":{}}"#,
            r#"{"snapshot":1}"#,
            r#"{"columns":[0]}"#,
            r#"{"entry":-1}"#,
            r#"{"entry":"0"}"#,
        ] {
            assert!(serde_json::from_str::<PaimonPreviewRequest>(request).is_err());
        }
    }
    #[test]
    fn a_preview_names_one_file_only_when_asked() {
        // The whole table's request stays `{}`; one file's names its entry.
        let whole: PaimonPreviewRequest = serde_json::from_str("{}").unwrap();
        assert_eq!(whole.entry, None);
        assert_eq!(serde_json::to_value(&whole).unwrap(), serde_json::json!({}));
        let file: PaimonPreviewRequest = serde_json::from_str(r#"{"entry":3}"#).unwrap();
        assert_eq!(file.entry, Some(3));
        assert_eq!(
            serde_json::to_value(&file).unwrap(),
            serde_json::json!({ "entry": 3 })
        );
    }
}
