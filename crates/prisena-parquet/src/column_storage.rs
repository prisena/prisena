//! What each leaf column stores across every Row Group of one retained
//! Parquet subject.
//!
//! A leaf column is stored as one Column Chunk per Row Group. This module
//! folds those chunks into one account per leaf — bytes, values, nulls,
//! codecs, encodings, statistics coverage and auxiliary index presence — so
//! a schema view can say what each column costs on disk and how it is
//! stored. Like the Quick Look Account it is a projection, never a read:
//! everything comes from the footer metadata and the Column Chunk arena the
//! Session retained at Open, in O(Row Groups × leaf columns). Page counts
//! are not folded: they come from the physical Page scan, not the footer.

use serde::Serialize;

use crate::{ColumnChunk, ParquetSubject};

/// One leaf column's maximum definition and repetition levels, as its column
/// descriptor states them.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeafLevels {
    pub max_definition_level: i16,
    pub max_repetition_level: i16,
}

/// What one leaf column stores across every Row Group of its file.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeafColumnStorage {
    /// The leaf's column ordinal: its position among the schema's leaves,
    /// which is also the ordinal of its Column Chunk in every Row Group.
    pub ordinal: usize,
    /// The dotted path its column descriptor states.
    pub path: String,
    pub levels: LeafLevels,
    /// Column Chunks folded: one per Row Group.
    pub chunks: usize,
    pub compressed_bytes: u64,
    pub uncompressed_bytes: u64,
    /// Values the chunks declare (`num_values`: every definition-level
    /// entry, nulls included).
    pub values: u64,
    /// The chunks' null counts summed, only when every chunk reports one.
    pub null_count: Option<u64>,
    /// Chunks whose statistics report a null count.
    pub null_count_chunks: usize,
    /// Chunks whose statistics report both a minimum and a maximum.
    pub min_max_chunks: usize,
    /// Each distinct codec label, in the order the Row Groups first use it;
    /// more than one means the Row Groups disagree.
    pub codecs: Vec<String>,
    /// Every encoding any chunk declares, in first-declared order.
    pub encodings: Vec<String>,
    /// Chunks that declare a Column Index, an Offset Index and a Bloom
    /// filter, whether or not the Open retained its content.
    pub column_index_chunks: usize,
    pub offset_index_chunks: usize,
    pub bloom_filter_chunks: usize,
}

impl LeafColumnStorage {
    fn new(ordinal: usize, path: String, levels: LeafLevels) -> Self {
        Self {
            ordinal,
            path,
            levels,
            chunks: 0,
            compressed_bytes: 0,
            uncompressed_bytes: 0,
            values: 0,
            null_count: Some(0),
            null_count_chunks: 0,
            min_max_chunks: 0,
            codecs: Vec::new(),
            encodings: Vec::new(),
            column_index_chunks: 0,
            offset_index_chunks: 0,
            bloom_filter_chunks: 0,
        }
    }

    fn fold(&mut self, chunk: &ColumnChunk) {
        self.chunks += 1;
        self.compressed_bytes = self.compressed_bytes.saturating_add(chunk.compressed_bytes);
        self.uncompressed_bytes = self
            .uncompressed_bytes
            .saturating_add(chunk.uncompressed_bytes);
        self.values = self.values.saturating_add(chunk.values);
        self.null_count = match (self.null_count, chunk.null_count) {
            (Some(sum), Some(nulls)) => {
                self.null_count_chunks += 1;
                Some(sum.saturating_add(nulls))
            }
            (None, Some(_)) => {
                self.null_count_chunks += 1;
                None
            }
            (_, None) => None,
        };
        if !chunk.min.is_empty() && !chunk.max.is_empty() {
            self.min_max_chunks += 1;
        }
        if !self.codecs.contains(&chunk.codec) {
            self.codecs.push(chunk.codec.clone());
        }
        for encoding in &chunk.encodings {
            if !self.encodings.contains(encoding) {
                self.encodings.push(encoding.clone());
            }
        }
        self.column_index_chunks += usize::from(declared(chunk.column_index));
        self.offset_index_chunks += usize::from(declared(chunk.offset_index));
        self.bloom_filter_chunks += usize::from(declared(chunk.bloom_filter));
    }

    /// The one codec every chunk uses, or `None` when the Row Groups
    /// disagree or there is no chunk.
    pub fn codec(&self) -> Option<&str> {
        match self.codecs.as_slice() {
            [one] => Some(one),
            _ => None,
        }
    }
}

/// A Column Chunk's `Loaded` / `NotLoaded` / `NotPresent` state says whether
/// the footer declares the structure; only `NotPresent` says it does not.
fn declared(availability: &str) -> bool {
    availability != "NotPresent"
}

/// Fold every retained Column Chunk of `subject` into one account per leaf
/// column, in column order. Reads nothing: the footer and the Column Chunk
/// arena were retained at Open.
pub fn leaf_column_storage(subject: &ParquetSubject) -> Vec<LeafColumnStorage> {
    let leaves = subject
        .metadata
        .file_metadata()
        .schema_descr()
        .columns()
        .iter()
        .map(|column| {
            (
                column.path().string(),
                LeafLevels {
                    max_definition_level: column.max_def_level(),
                    max_repetition_level: column.max_rep_level(),
                },
            )
        })
        .collect::<Vec<_>>();
    fold_leaf_columns(&leaves, &subject.structure.column_chunks)
}

/// The fold behind [`leaf_column_storage`]: `leaves` names each leaf's path
/// and levels in column order, `row_groups` each Row Group's Column Chunks.
/// A chunk whose ordinal names no leaf is not folded.
pub fn fold_leaf_columns(
    leaves: &[(String, LeafLevels)],
    row_groups: &[Vec<ColumnChunk>],
) -> Vec<LeafColumnStorage> {
    let mut storage = leaves
        .iter()
        .enumerate()
        .map(|(ordinal, (path, levels))| LeafColumnStorage::new(ordinal, path.clone(), *levels))
        .collect::<Vec<_>>();
    for chunk in row_groups.iter().flatten() {
        if let Some(leaf) = storage.get_mut(chunk.ordinal) {
            leaf.fold(chunk);
        }
    }
    storage
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use prisena_model::{DataTypeFamily, OpenBudgetPolicy};

    use super::*;
    use crate::{get_column_chunks, inspect_parquet_file_with_policy};

    fn chunk(row_group: usize, ordinal: usize, codec: &str, nulls: Option<u64>) -> ColumnChunk {
        ColumnChunk {
            row_group,
            ordinal,
            path: format!("c{ordinal}"),
            physical_type: "INT64".into(),
            physical_type_family: DataTypeFamily::Number,
            logical_type: "INT64".into(),
            logical_type_family: DataTypeFamily::Number,
            codec: codec.into(),
            encodings: if row_group == 0 {
                vec!["PLAIN".into(), "RLE".into()]
            } else {
                vec!["RLE".into(), "RLE_DICTIONARY".into()]
            },
            values: 100,
            null_count: nulls,
            compressed_bytes: 40,
            uncompressed_bytes: 100,
            data_offset: 4,
            min: if nulls.is_some() {
                "1".into()
            } else {
                String::new()
            },
            max: if nulls.is_some() {
                "9".into()
            } else {
                String::new()
            },
            column_index: "NotLoaded",
            offset_index: if row_group == 0 {
                "Loaded"
            } else {
                "NotPresent"
            },
            bloom_filter: "NotPresent",
        }
    }

    fn levels(definition: i16, repetition: i16) -> LeafLevels {
        LeafLevels {
            max_definition_level: definition,
            max_repetition_level: repetition,
        }
    }

    #[test]
    fn a_leaf_folds_its_chunks_and_says_where_they_disagree() {
        let leaves = [
            ("c0".to_owned(), levels(1, 0)),
            ("c1".to_owned(), levels(3, 1)),
        ];
        let row_groups = [
            vec![
                chunk(0, 0, "SNAPPY", Some(2)),
                chunk(0, 1, "ZSTD(ZstdLevel(1))", Some(1)),
            ],
            vec![chunk(1, 0, "SNAPPY", Some(3)), chunk(1, 1, "SNAPPY", None)],
            // A chunk naming no leaf is not folded.
            vec![chunk(2, 7, "GZIP", Some(1))],
        ];
        let [first, second] = fold_leaf_columns(&leaves, &row_groups)
            .try_into()
            .expect("one account per leaf");
        assert_eq!((first.ordinal, first.path.as_str()), (0, "c0"));
        assert_eq!(first.levels, levels(1, 0));
        assert_eq!(first.chunks, 2);
        assert_eq!(
            (
                first.compressed_bytes,
                first.uncompressed_bytes,
                first.values
            ),
            (80, 200, 200)
        );
        assert_eq!(first.null_count, Some(5));
        assert_eq!((first.null_count_chunks, first.min_max_chunks), (2, 2));
        assert_eq!(first.codec(), Some("SNAPPY"));
        assert_eq!(first.encodings, ["PLAIN", "RLE", "RLE_DICTIONARY"]);
        assert_eq!(
            (
                first.column_index_chunks,
                first.offset_index_chunks,
                first.bloom_filter_chunks
            ),
            (2, 1, 0)
        );
        // The Row Groups disagree on the codec, and one chunk reports no
        // statistics: the sum of nulls is not stated.
        assert_eq!(second.codecs, ["ZSTD(ZstdLevel(1))", "SNAPPY"]);
        assert_eq!(second.codec(), None);
        assert_eq!(second.null_count, None);
        assert_eq!((second.null_count_chunks, second.min_max_chunks), (1, 1));
        assert_eq!(second.levels, levels(3, 1));
        // With no chunk at all there is no codec to name, and no null.
        let [empty] = fold_leaf_columns(&leaves[..1], &[])
            .try_into()
            .expect("one leaf");
        assert_eq!(
            (empty.chunks, empty.codec(), empty.null_count),
            (0, None, Some(0))
        );
    }

    #[test]
    fn the_demo_file_folds_to_the_sums_of_its_row_group_tables() {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet");
        let (subject, overview) =
            inspect_parquet_file_with_policy(&path, 0, &OpenBudgetPolicy::default().parquet)
                .unwrap();
        let storage = leaf_column_storage(&subject);
        assert_eq!(storage.len(), overview.leaf_column_count);
        for leaf in &storage {
            let chunks = (0..overview.row_group_count)
                .map(|row_group| {
                    get_column_chunks(&subject, row_group, leaf.ordinal, 1)
                        .unwrap()
                        .items
                        .remove(0)
                })
                .collect::<Vec<_>>();
            assert_eq!(leaf.chunks, overview.row_group_count);
            assert_eq!(
                leaf.compressed_bytes,
                chunks
                    .iter()
                    .map(|chunk| chunk.compressed_bytes)
                    .sum::<u64>()
            );
            assert_eq!(
                leaf.uncompressed_bytes,
                chunks
                    .iter()
                    .map(|chunk| chunk.uncompressed_bytes)
                    .sum::<u64>()
            );
            assert_eq!(
                leaf.values,
                chunks.iter().map(|chunk| chunk.values).sum::<u64>()
            );
            assert_eq!(
                leaf.null_count,
                chunks
                    .iter()
                    .map(|chunk| chunk.null_count)
                    .sum::<Option<u64>>()
            );
            assert!(chunks.iter().all(|chunk| chunk.path == leaf.path));
        }
        let borough = storage
            .iter()
            .find(|leaf| leaf.path == "pickup_location.borough")
            .expect("the demo nests a borough");
        assert_eq!(borough.levels, levels(1, 0));
        let element = storage
            .iter()
            .find(|leaf| leaf.path.starts_with("route_segments."))
            .expect("the demo holds a list");
        assert_eq!(element.levels.max_repetition_level, 1);
        assert_eq!(element.codec(), Some("ZSTD(ZstdLevel(1))"));
    }
}
