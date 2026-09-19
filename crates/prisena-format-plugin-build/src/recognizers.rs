use prisena_format_plugin_contract::{
    DirectoryEntryBody, DirectoryMarkerKind, RecognitionCandidateKind, RecognitionRuleV1,
    RecognizerDeclarationV1,
};

use crate::model::{BuildFailure, BuildFailureCode};

/// The fixed recognizer declarations of the Default Format Worker package.
/// They mirror the host's current discovery rules (extension plus magic for
/// files, marker entries for table directories) so the inventory can keep
/// recognizing a format while its Worker is unstarted, checking or failed
/// (ADR-0139). A rule here never reads bytes itself; the host evaluates it.
pub(crate) fn recognizers_for(
    format_id: &str,
) -> Result<Vec<RecognizerDeclarationV1>, BuildFailure> {
    let file = |all: Vec<RecognitionRuleV1>| RecognizerDeclarationV1 {
        candidate_kind: RecognitionCandidateKind::File,
        all,
    };
    let directory = |all: Vec<RecognitionRuleV1>| RecognizerDeclarationV1 {
        candidate_kind: RecognitionCandidateKind::Directory,
        all,
    };
    let extension = |extension: &str| RecognitionRuleV1::Extension {
        extension: extension.into(),
    };
    Ok(match format_id {
        "parquet" => [".parquet", ".pq"]
            .into_iter()
            .map(|suffix| {
                file(vec![
                    extension(suffix),
                    RecognitionRuleV1::StartMagic {
                        offset: 0,
                        bytes_hex: "50415231".into(),
                    },
                    RecognitionRuleV1::EndMagic {
                        offset_from_end: 0,
                        bytes_hex: "50415231".into(),
                    },
                ])
            })
            .collect(),
        "orc" => vec![file(vec![
            extension(".orc"),
            RecognitionRuleV1::StartMagic {
                offset: 0,
                bytes_hex: "4f5243".into(),
            },
        ])],
        "avro" => vec![file(vec![
            extension(".avro"),
            RecognitionRuleV1::StartMagic {
                offset: 0,
                bytes_hex: "4f626a01".into(),
            },
        ])],
        "csv" => vec![file(vec![extension(".csv")])],
        "paimon" => vec![directory(vec![RecognitionRuleV1::DirectoryEntryName {
            directory_path: "schema".into(),
            entry_kind: DirectoryMarkerKind::File,
            prefix: "schema-".into(),
            suffix: String::new(),
            body: DirectoryEntryBody::Decimal,
        }])],
        // Metadata files are recognized by their JSON extension exactly as the
        // host discovers them today; the Worker's Open decides validity.
        "iceberg" => vec![file(vec![extension(".json")])],
        "delta" => vec![directory(vec![RecognitionRuleV1::DirectoryEntryName {
            directory_path: "_delta_log".into(),
            entry_kind: DirectoryMarkerKind::File,
            prefix: String::new(),
            suffix: ".json".into(),
            body: DirectoryEntryBody::Decimal,
        }])],
        "hudi" => vec![directory(vec![RecognitionRuleV1::DirectoryMarker {
            path: ".hoodie/hoodie.properties".into(),
            marker_kind: DirectoryMarkerKind::File,
        }])],
        other => {
            return Err(BuildFailure::new(
                BuildFailureCode::InvalidCatalog,
                format!("recognizer:{other}"),
            ));
        }
    })
}

/// The two trusted counts the fixed inventory declares for every entry.
pub(crate) fn recognition_bounds(recognizers: &[RecognizerDeclarationV1]) -> (usize, usize) {
    let mut rules = 0;
    let mut magic_bytes = 0;
    for recognizer in recognizers {
        rules += recognizer.all.len();
        for rule in &recognizer.all {
            match rule {
                RecognitionRuleV1::StartMagic { bytes_hex, .. }
                | RecognitionRuleV1::EndMagic { bytes_hex, .. } => {
                    magic_bytes += bytes_hex.len() / 2;
                }
                _ => {}
            }
        }
    }
    (rules, magic_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_managed_format_declares_a_bounded_recognizer_set() {
        let mut total_rules = 0;
        for format in [
            "parquet", "orc", "avro", "csv", "paimon", "iceberg", "delta", "hudi",
        ] {
            let recognizers = recognizers_for(format).unwrap();
            assert!(!recognizers.is_empty(), "{format}");
            let (rules, _) = recognition_bounds(&recognizers);
            assert!(rules >= 1);
            total_rules += rules;
        }
        assert_eq!(total_rules, 15);
        assert_eq!(
            recognition_bounds(&recognizers_for("parquet").unwrap()),
            (6, 16)
        );
        assert_eq!(recognition_bounds(&recognizers_for("orc").unwrap()), (2, 3));
        assert_eq!(
            recognition_bounds(&recognizers_for("avro").unwrap()),
            (2, 4)
        );
        assert_eq!(
            recognition_bounds(&recognizers_for("hudi").unwrap()),
            (1, 0)
        );
        assert!(recognizers_for("xlsx").is_err());
    }
}
