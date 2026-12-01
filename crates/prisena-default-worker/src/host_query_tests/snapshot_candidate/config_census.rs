//! Conditional public TableOptions payload census for datafusion-common56.0.0.
//! The map helper requires source-proven insertion-only/clear-reset allocation
//! history. Public capacity alone is insufficient after deleted tombstones.
//! The fresh snapshot entry separately requires all these map capacities zero.
//! The parent pays the containing SessionState Box, supplies checked arithmetic
//! and the selected std/hashbrown String-key map-clone storage proof.
//! No whole clone, entries(), parsing, format/default constructors, or opaque
//! extension callbacks execute in the census functions below.

use super::{Result, SnapshotError, add, map_clone_bytes};
use datafusion::common::config::{ParquetOptions, TableOptions};

fn optional_len(value: &Option<String>) -> usize {
    value.as_ref().map_or(0, String::len)
}

fn parquet_global_strings(value: &ParquetOptions) -> Result<usize> {
    // DataFusion 56 keeps coerce_int96, compression, statistics_enabled and
    // encoding as Copy enums with no payload; the validated time zone still
    // clones its String.
    let time_zone = value
        .coerce_int96_tz
        .as_ref()
        .map_or(0, |time_zone| time_zone.as_str().len());
    add(value.created_by.len(), time_zone)
}

/// Out-of-line requested clone payload only. The inline TableOptions and every
/// nested String/HashMap header already live in the parent's SessionState Box.
/// Selected String clone source requests UTF-8 len, not original capacity.
/// map_clone_bytes includes the backing table and each String key once.
pub(super) fn table_options_clone_bytes(options: &TableOptions) -> Result<usize> {
    // ExtensionBox::clone invokes arbitrary ExtensionOptions::cloned(). Refuse
    // BEFORE any deep-clone callback/entries getter can run. Empty BTreeMap owns
    // no nodes; this policy accepts no hidden deep extension body or storage.
    if options.extensions.iter().next().is_some() {
        return Err(SnapshotError::OpaqueTableExtension);
    }
    let csv = &options.csv;
    let mut bytes = optional_len(&csv.date_format);
    bytes = add(bytes, optional_len(&csv.datetime_format))?;
    bytes = add(bytes, optional_len(&csv.timestamp_format))?;
    bytes = add(bytes, optional_len(&csv.timestamp_tz_format))?;
    bytes = add(bytes, optional_len(&csv.time_format))?;
    bytes = add(bytes, optional_len(&csv.null_value))?;
    bytes = add(bytes, optional_len(&csv.null_regex))?;

    let parquet = &options.parquet;
    bytes = add(bytes, parquet_global_strings(&parquet.global)?)?;
    bytes = add(bytes, map_clone_bytes(&parquet.column_specific_options)?)?;
    for column in parquet.column_specific_options.values() {
        bytes = add(bytes, optional_len(&column.encoding))?;
        bytes = add(bytes, optional_len(&column.compression))?;
        bytes = add(bytes, optional_len(&column.statistics_enabled))?;
    }
    bytes = add(bytes, map_clone_bytes(&parquet.key_value_metadata)?)?;
    for value in parquet.key_value_metadata.values() {
        bytes = add(bytes, optional_len(value))?;
    }

    // These public structs/maps exist in DF-common55.1.0 regardless of the
    // parquet_encryption writer feature. Counting retained clone bytes does
    // not construct/enable a writer, encryption backend or factory callback.
    let crypto = &parquet.crypto;
    if let Some(encryption) = &crypto.file_encryption {
        bytes = add(bytes, encryption.footer_key_as_hex.len())?;
        bytes = add(bytes, encryption.footer_key_metadata_as_hex.len())?;
        bytes = add(bytes, encryption.aad_prefix_as_hex.len())?;
        bytes = add(
            bytes,
            map_clone_bytes(&encryption.column_encryption_properties)?,
        )?;
        for value in encryption.column_encryption_properties.values() {
            bytes = add(bytes, value.column_key_as_hex.len())?;
            bytes = add(bytes, optional_len(&value.column_metadata_as_hex))?;
        }
    }
    if let Some(decryption) = &crypto.file_decryption {
        bytes = add(bytes, decryption.footer_key_as_hex.len())?;
        bytes = add(bytes, decryption.aad_prefix_as_hex.len())?;
        bytes = add(
            bytes,
            map_clone_bytes(&decryption.column_decryption_properties)?,
        )?;
        for value in decryption.column_decryption_properties.values() {
            bytes = add(bytes, value.column_key_as_hex.len())?;
        }
    }
    bytes = add(bytes, optional_len(&crypto.factory_id))?;
    bytes = add(bytes, map_clone_bytes(&crypto.factory_options.options)?)?;
    for value in crypto.factory_options.options.values() {
        bytes = add(bytes, value.len())?;
    }
    // JsonOptions, current_format and every remaining field are inline enums/
    // scalars. No separate bytes for their already boxed inline storage.
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datafusion::common::config::{
        ColumnDecryptionProperties, ColumnEncryptionProperties, ConfigEntry, ConfigExtension,
        ConfigFileDecryptionProperties, ConfigFileEncryptionProperties, ConfigOptions,
        ConfigTimeZone, ExtensionOptions, ParquetColumnOptions,
    };
    use datafusion::common::parquet_config::{
        DFParquetCompression, DFParquetEncoding, DFParquetStatistics, DFTimeUnit,
    };
    use datafusion::prelude::SessionConfig;
    use std::any::Any;
    use std::sync::Arc;

    fn blank_table_strings() -> TableOptions {
        let mut value = TableOptions::default();
        value.parquet.global.created_by.clear();
        value.parquet.global.compression = None;
        value.parquet.global.statistics_enabled = None;
        value
    }

    #[test]
    fn default_table_clone_has_three_global_payloads_and_no_map_backing() {
        let value = TableOptions::default();
        assert_eq!(table_options_clone_bytes(&value).unwrap(), 25);
        // Only "datafusion version 56.0.0"=25; compression and statistics
        // defaults are Copy enums.
        assert_eq!(
            map_clone_bytes(&value.parquet.column_specific_options).unwrap(),
            0
        );
        assert_eq!(
            map_clone_bytes(&value.parquet.key_value_metadata).unwrap(),
            0
        );
        assert_eq!(
            map_clone_bytes(&value.parquet.crypto.factory_options.options).unwrap(),
            0
        );
    }

    #[test]
    fn csv_utf8_payload_uses_clone_length_not_existing_capacity() {
        let mut value = blank_table_strings();
        let mut date = String::with_capacity(4096);
        date.push('é');
        value.csv.date_format = Some(date);
        value.csv.datetime_format = Some("dt".into());
        value.csv.timestamp_format = Some("ts".into());
        value.csv.timestamp_tz_format = Some("tz".into());
        value.csv.time_format = Some("tm".into());
        value.csv.null_value = Some("∅".into());
        value.csv.null_regex = Some("n+".into());
        assert_eq!(table_options_clone_bytes(&value).unwrap(), 15);
        assert!(value.csv.date_format.as_ref().unwrap().capacity() >= 4096);
    }

    #[test]
    fn parquet_value_strings_are_added_once_beside_map_backing_and_keys() {
        let mut value = blank_table_strings();
        let global = &mut value.parquet.global;
        global.coerce_int96 = Some(DFTimeUnit::Millisecond);
        global.coerce_int96_tz = Some("UTC".parse::<ConfigTimeZone>().unwrap());
        global.compression = Some(DFParquetCompression::Gzip(6));
        global.statistics_enabled = Some(DFParquetStatistics::Page);
        global.created_by = "maker".into();
        global.encoding = Some(DFParquetEncoding::Plain);
        value.parquet.column_specific_options.reserve(64);
        value.parquet.column_specific_options.insert(
            "x.y".into(),
            ParquetColumnOptions {
                encoding: Some("rle".into()),
                compression: Some("zstd".into()),
                statistics_enabled: Some("chunk".into()),
                ..Default::default()
            },
        );
        value
            .parquet
            .key_value_metadata
            .insert("meta".into(), Some("v".into()));
        value
            .parquet
            .key_value_metadata
            .insert("noval".into(), None);
        // Globals8 ("maker", "UTC") + column VALUE strings12 + metadata VALUE
        // string1; the typed globals have no payload.
        let expected = add(
            21,
            add(
                map_clone_bytes(&value.parquet.column_specific_options).unwrap(),
                map_clone_bytes(&value.parquet.key_value_metadata).unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(table_options_clone_bytes(&value).unwrap(), expected);
    }

    #[test]
    fn cleared_map_capacity_stays_part_of_the_clone_quote() {
        let mut value = blank_table_strings();
        value.parquet.key_value_metadata.reserve(32);
        value
            .parquet
            .key_value_metadata
            .insert("old".into(), Some("payload".into()));
        value.parquet.key_value_metadata.clear();
        assert!(value.parquet.key_value_metadata.capacity() >= 32);
        let map = map_clone_bytes(&value.parquet.key_value_metadata).unwrap();
        assert!(map > 0);
        assert_eq!(table_options_clone_bytes(&value).unwrap(), map);
    }

    #[test]
    fn crypto_strings_are_quoted_without_parsing_or_creating_a_crypto_writer() {
        let mut value = blank_table_strings();
        let mut encryption = ConfigFileEncryptionProperties {
            footer_key_as_hex: "ff".into(),
            footer_key_metadata_as_hex: "fm".into(),
            aad_prefix_as_hex: "aa".into(),
            ..Default::default()
        };
        encryption.column_encryption_properties.insert(
            "col".into(),
            ColumnEncryptionProperties {
                column_key_as_hex: "ck".into(),
                column_metadata_as_hex: Some("cm".into()),
            },
        );
        let mut decryption = ConfigFileDecryptionProperties {
            footer_key_as_hex: "df".into(),
            aad_prefix_as_hex: "da".into(),
            ..Default::default()
        };
        decryption.column_decryption_properties.insert(
            "dec".into(),
            ColumnDecryptionProperties {
                column_key_as_hex: "dk".into(),
            },
        );
        let encrypted_map = map_clone_bytes(&encryption.column_encryption_properties).unwrap();
        let decrypted_map = map_clone_bytes(&decryption.column_decryption_properties).unwrap();
        value.parquet.crypto.file_encryption = Some(encryption);
        value.parquet.crypto.file_decryption = Some(decryption);
        value.parquet.crypto.factory_id = Some("factory".into());
        value
            .parquet
            .crypto
            .factory_options
            .options
            .insert("k".into(), "opt".into());
        let factory_map = map_clone_bytes(&value.parquet.crypto.factory_options.options).unwrap();
        // Non-key strings26; keys col/dec/k are paid by map_clone_bytes.
        let expected = add(
            26,
            add(encrypted_map, add(decrypted_map, factory_map).unwrap()).unwrap(),
        )
        .unwrap();
        assert_eq!(table_options_clone_bytes(&value).unwrap(), expected);
    }

    #[derive(Debug)]
    struct NeverCloneOrEnumerate;
    impl ConfigExtension for NeverCloneOrEnumerate {
        const PREFIX: &'static str = "snapshot_census_test";
    }
    impl ExtensionOptions for NeverCloneOrEnumerate {
        fn as_any(&self) -> &dyn Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
        fn cloned(&self) -> Box<dyn ExtensionOptions> {
            panic!("opaque deep clone was called")
        }
        fn set(&mut self, _: &str, _: &str) -> datafusion::common::Result<()> {
            panic!("opaque setter was called")
        }
        fn entries(&self) -> Vec<ConfigEntry> {
            panic!("opaque entries was called")
        }
    }

    #[test]
    fn nonempty_table_extensions_refuse_before_any_extension_callback() {
        let mut value = TableOptions::default();
        value.extensions.insert(NeverCloneOrEnumerate);
        assert!(matches!(
            table_options_clone_bytes(&value),
            Err(SnapshotError::OpaqueTableExtension)
        ));
    }

    #[test]
    fn config_options_arc_is_shared_not_added_to_table_options_clone_bytes() {
        let mut config = SessionConfig::new();
        config.options_mut().format.null = "x".repeat(4096);
        config
            .options_mut()
            .extensions
            .insert(NeverCloneOrEnumerate);
        // DISTINCT opaque SessionConfig map is deliberately populated. This
        // function makes NO claim that it can inspect/quote that hidden map.
        config.set_extension(Arc::new(vec![1_u8; 128]));
        let config_clone = config.clone();
        assert!(Arc::ptr_eq(config.options(), config_clone.options()));
        assert_eq!(
            table_options_clone_bytes(&TableOptions::default()).unwrap(),
            25
        );
    }

    #[test]
    fn declared_json_and_inline_format_changes_add_no_dynamic_payload() {
        let mut value = blank_table_strings();
        value.json.newline_delimited = false;
        value.json.schema_infer_max_rec = Some(999);
        value.csv.has_header = Some(true);
        value.csv.compression_level = Some(7);
        assert_eq!(table_options_clone_bytes(&value).unwrap(), 0);
        // ConfigOptions is a separate shared body in the actual snapshot.
        let config = ConfigOptions::default();
        assert_eq!(config.catalog.default_catalog, "datafusion");
    }
}

#[cfg(test)]
mod actual_clone_witness {
    use super::*;
    use datafusion::common::config::{
        ColumnEncryptionProperties, ConfigFileEncryptionProperties, ParquetColumnOptions,
    };

    #[test]
    fn rich_insert_only_public_table_options_quote_matches_actual_clone_requests() {
        let mut options = TableOptions::default();
        options.csv.null_value = Some("∅".repeat(8));
        options.csv.timestamp_format = Some("%Y-%m-%d".into());
        options.parquet.column_specific_options.reserve(64);
        options.parquet.column_specific_options.insert(
            "a.b".into(),
            ParquetColumnOptions {
                encoding: Some("plain".into()),
                compression: Some("zstd(3)".into()),
                statistics_enabled: Some("chunk".into()),
                ..Default::default()
            },
        );
        options.parquet.key_value_metadata.reserve(32);
        options
            .parquet
            .key_value_metadata
            .insert("key".into(), Some("值".repeat(7)));
        let mut encryption = ConfigFileEncryptionProperties {
            footer_key_as_hex: "ff".repeat(4),
            footer_key_metadata_as_hex: "ab".into(),
            aad_prefix_as_hex: "cd".into(),
            ..Default::default()
        };
        encryption.column_encryption_properties.insert(
            "secret_column".into(),
            ColumnEncryptionProperties {
                column_key_as_hex: "ee".repeat(8),
                column_metadata_as_hex: Some("beef".into()),
            },
        );
        options.parquet.crypto.file_encryption = Some(encryption);
        options.parquet.crypto.factory_id = Some("factory".into());
        options
            .parquet
            .crypto
            .factory_options
            .options
            .insert("mode".into(), "synthetic".into());
        let quote = table_options_clone_bytes(&options).unwrap();
        let (cloned, observed) =
            super::super::super::trace::capture(|| std::hint::black_box(options.clone()));
        assert_eq!(
            observed.bytes, quote,
            "a public TableOptions clone family is missing"
        );
        assert_eq!(
            cloned.parquet.key_value_metadata,
            options.parquet.key_value_metadata
        );
    }
}
