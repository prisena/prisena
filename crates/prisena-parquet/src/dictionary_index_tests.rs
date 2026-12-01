//! Page Detail's dictionary indices on Pages a trusted writer produced: Data
//! Page V1 and V2, nulls, repeated indices, nested levels and a `PLAIN`
//! fallback Page after dictionary-encoded ones in the same Column Chunk.

use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use datafusion::arrow::array::{ArrayRef, ListBuilder, StringArray, StringBuilder};
use datafusion::arrow::datatypes::{Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::parquet::arrow::ArrowWriter;
use datafusion::parquet::basic::{Compression, Encoding};
use datafusion::parquet::file::properties::{WriterProperties, WriterVersion};

use crate::{
    PageDecodedEntries, PageDecodedEntry, PageDictionaryIndices, ParquetPage, ParquetPageKind,
    ParquetSubject, get_parquet_pages, inspect_parquet_file, inspect_parquet_page_detail,
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(1);

struct Fixture {
    path: PathBuf,
    subject: ParquetSubject,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// One Row Group of `column` written in Pages of at most `rows_per_page` rows.
fn fixture(column: ArrayRef, properties: WriterProperties) -> Fixture {
    let path = std::env::temp_dir().join(format!(
        "prisena-dictionary-index-{}-{}.parquet",
        std::process::id(),
        NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed)
    ));
    let schema = Arc::new(Schema::new(vec![Field::new(
        "value",
        column.data_type().clone(),
        true,
    )]));
    let batch = RecordBatch::try_new(Arc::clone(&schema), vec![column]).unwrap();
    let mut writer =
        ArrowWriter::try_new(File::create(&path).unwrap(), schema, Some(properties)).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    let (subject, _) = inspect_parquet_file(&path, 41).expect("the fixture opens");
    Fixture { path, subject }
}

fn properties(version: WriterVersion, rows_per_page: usize) -> WriterProperties {
    WriterProperties::builder()
        .set_writer_version(version)
        .set_compression(Compression::UNCOMPRESSED)
        .set_dictionary_enabled(true)
        .set_write_batch_size(rows_per_page)
        .set_data_page_row_count_limit(rows_per_page)
        .build()
}

fn pages(fixture: &Fixture) -> Vec<ParquetPage> {
    get_parquet_pages(&fixture.subject, 0, 0, 0, 100)
        .unwrap()
        .items
}

/// The decoded entries of one Page and what its value stream says about
/// dictionary indices.
fn entries(fixture: &Fixture, page: usize) -> (Vec<PageDecodedEntry>, PageDictionaryIndices) {
    match inspect_parquet_page_detail(&fixture.subject, 0, 0, page)
        .unwrap()
        .decoded_entries
    {
        PageDecodedEntries::Available {
            items,
            dictionary_indices,
            ..
        } => (items, dictionary_indices),
        PageDecodedEntries::Unavailable { code, message } => {
            panic!("Page {page} decodes its entries: {code} {message}")
        }
    }
}

/// Each position as (physical value ordinal, dictionary index, decoded value).
fn consumed(items: &[PageDecodedEntry]) -> Vec<(Option<u64>, Option<u32>, Option<&str>)> {
    items
        .iter()
        .map(|entry| {
            (
                entry.physical_value_ordinal,
                entry.dictionary_index,
                entry.decoded_physical_value.as_deref(),
            )
        })
        .collect()
}

#[test]
fn each_present_value_states_the_dictionary_index_it_consumed_in_v1_and_v2_pages() {
    for version in [WriterVersion::PARQUET_1_0, WriterVersion::PARQUET_2_0] {
        // x, y, z enter the dictionary as 0, 1, 2; the second Page repeats
        // them out of dictionary order around a null.
        let values = StringArray::from(vec![
            Some("x"),
            None,
            Some("y"),
            Some("z"),
            Some("z"),
            Some("z"),
            None,
            Some("x"),
        ]);
        let fixture = fixture(Arc::new(values), properties(version, 4));
        let kinds = pages(&fixture)
            .iter()
            .map(|page| page.kind)
            .collect::<Vec<_>>();
        let data = match version {
            WriterVersion::PARQUET_1_0 => ParquetPageKind::DataPageV1,
            WriterVersion::PARQUET_2_0 => ParquetPageKind::DataPageV2,
        };
        assert_eq!(
            kinds,
            [ParquetPageKind::Dictionary, data, data],
            "{version:?}"
        );

        let (first, indices) = entries(&fixture, 1);
        assert!(
            matches!(indices, PageDictionaryIndices::Decoded { bit_width: 2 }),
            "{version:?}: {indices:?}"
        );
        assert_eq!(
            consumed(&first),
            [
                (Some(0), Some(0), Some("0x78")),
                (None, None, None),
                (Some(1), Some(1), Some("0x79")),
                (Some(2), Some(2), Some("0x7a")),
            ],
            "{version:?}"
        );
        // Ordinals 0, 1, 2 consume indices 2, 2, 0: a repeated value repeats
        // its index while its ordinal advances, and a null consumes neither.
        let (second, indices) = entries(&fixture, 2);
        assert!(matches!(
            indices,
            PageDictionaryIndices::Decoded { bit_width: 2 }
        ));
        assert_eq!(
            consumed(&second),
            [
                (Some(0), Some(2), Some("0x7a")),
                (Some(1), Some(2), Some("0x7a")),
                (None, None, None),
                (Some(2), Some(0), Some("0x78")),
            ],
            "{version:?}"
        );
    }
}

#[test]
fn nested_levels_give_an_index_only_to_positions_at_the_maximum_definition_level() {
    let mut lists = ListBuilder::new(StringBuilder::new());
    lists.append_value([Some("a"), Some("b")]);
    lists.append_null();
    lists.append_value(Vec::<Option<&str>>::new());
    lists.append_value([Some("b"), None, Some("a")]);
    let fixture = fixture(
        Arc::new(lists.finish()),
        properties(WriterVersion::PARQUET_1_0, 16),
    );
    let (items, indices) = entries(&fixture, 1);
    assert!(matches!(
        indices,
        PageDictionaryIndices::Decoded { bit_width: 1 }
    ));
    let levels = items
        .iter()
        .map(|entry| {
            (
                entry.repetition_level,
                entry.definition_level,
                entry.dictionary_index,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        levels,
        [
            (Some(0), Some(3), Some(0)),
            (Some(1), Some(3), Some(1)),
            // A null list and an empty list consume no value.
            (Some(0), Some(0), None),
            (Some(0), Some(1), None),
            (Some(0), Some(3), Some(1)),
            // A null element consumes no value either.
            (Some(1), Some(2), None),
            (Some(1), Some(3), Some(0)),
        ]
    );
}

#[test]
fn a_plain_fallback_page_has_no_index_after_dictionary_encoded_pages() {
    // Distinct values overflow a tiny dictionary, so later Pages fall back
    // to PLAIN within the same Column Chunk.
    let values = StringArray::from_iter_values((0..64).map(|value| format!("value-{value:02}")));
    let properties = WriterProperties::builder()
        .set_writer_version(WriterVersion::PARQUET_1_0)
        .set_compression(Compression::UNCOMPRESSED)
        .set_encoding(Encoding::PLAIN)
        .set_dictionary_enabled(true)
        .set_dictionary_page_size_limit(64)
        .set_write_batch_size(4)
        .set_data_page_row_count_limit(4)
        .build();
    let fixture = fixture(Arc::new(values), properties);
    let pages = pages(&fixture);
    assert_eq!(pages[0].kind, ParquetPageKind::Dictionary);
    let encoded = |names: &[&str]| {
        pages
            .iter()
            .filter(|page| page.data_page_ordinal.is_some())
            .filter(|page| names.contains(&page.encoding.as_deref().unwrap_or_default()))
            .map(|page| page.ordinal)
            .collect::<Vec<_>>()
    };
    let dictionary_encoded = encoded(&["PLAIN_DICTIONARY", "RLE_DICTIONARY"]);
    let plain = encoded(&["PLAIN"]);
    assert!(!dictionary_encoded.is_empty() && !plain.is_empty());
    assert!(dictionary_encoded.iter().max() < plain.iter().min());

    for page in dictionary_encoded {
        let (items, indices) = entries(&fixture, page);
        assert!(matches!(indices, PageDictionaryIndices::Decoded { .. }));
        assert!(items.iter().all(|entry| entry.dictionary_index.is_some()));
    }
    for page in plain {
        let (items, indices) = entries(&fixture, page);
        assert!(
            matches!(indices, PageDictionaryIndices::NotEncoded),
            "{indices:?}"
        );
        assert!(items.iter().all(|entry| entry.dictionary_index.is_none()));
        assert!(
            items
                .iter()
                .all(|entry| entry.physical_value_ordinal.is_some())
        );
    }
}

#[test]
fn indices_are_kept_for_every_retained_entry_of_a_page_past_the_entry_limit() {
    // 300 present values cycling through three dictionary entries.
    let values = StringArray::from_iter_values((0..300).map(|value| ["p", "q", "r"][value % 3]));
    let fixture = fixture(
        Arc::new(values),
        properties(WriterVersion::PARQUET_2_0, 300),
    );
    let detail = inspect_parquet_page_detail(&fixture.subject, 0, 0, 1).unwrap();
    let PageDecodedEntries::Available {
        total,
        items,
        truncated,
        dictionary_indices,
        ..
    } = detail.decoded_entries
    else {
        panic!("the Page decodes its entries");
    };
    assert_eq!((total, items.len(), truncated), (300, 100, true));
    assert!(matches!(
        dictionary_indices,
        PageDictionaryIndices::Decoded { bit_width: 2 }
    ));
    for (position, entry) in items.iter().enumerate() {
        assert_eq!(entry.dictionary_index, Some((position % 3) as u32));
    }
}
