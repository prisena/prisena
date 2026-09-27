//! Closed, format-native writer options frozen by each Generation Attempt.
//!
//! These are the controls actually consumed by the admitted writers. A string
//! property bag would both obscure ignored settings and expand write authority.

use crate::{GenerationError, GenerationSpec, OutputFormat, ScaleFactor, TpchTable};
use serde::{Deserialize, Serialize};

macro_rules! option_enum {
    ($name:ident, $default:ident, $($variant:ident => $wire:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
        pub enum $name { $(#[serde(rename = $wire)] $variant),+ }
        impl Default for $name { fn default() -> Self { Self::$default } }
        impl $name { pub fn as_str(self) -> &'static str { match self { $(Self::$variant => $wire),+ } } }
    };
}

option_enum!(ParquetCompression, Snappy, None => "none", Snappy => "snappy", Zstd => "zstd", Gzip => "gzip");
option_enum!(StatisticsLevel, Page, None => "none", Chunk => "chunk", Page => "page");
option_enum!(BloomColumns, None, None => "none", Keys => "keys", All => "all");

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ParquetOptions {
    pub row_group_rows: u32,
    #[serde(rename = "pageKiB")]
    pub page_kib: u32,
    pub page_rows: u32,
    pub compression: ParquetCompression,
    pub dictionary: bool,
    pub statistics: StatisticsLevel,
    pub offset_index: bool,
    pub bloom_columns: BloomColumns,
    pub bloom_fpp: f64,
}

impl Default for ParquetOptions {
    fn default() -> Self {
        Self {
            row_group_rows: 65_536,
            page_kib: 1024,
            page_rows: 20_000,
            compression: ParquetCompression::Snappy,
            dictionary: true,
            statistics: StatisticsLevel::Page,
            offset_index: true,
            bloom_columns: BloomColumns::None,
            bloom_fpp: 0.01,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatOptions {
    pub parquet: ParquetOptions,
}

impl FormatOptions {
    pub fn validate(&self, spec: &GenerationSpec) -> Result<(), GenerationError> {
        validate_parquet("Parquet", &self.parquet)?;
        for &format in &spec.formats {
            for &table in &spec.tables {
                let rows = upper_rows(table, spec.scale_factor);
                match format {
                    OutputFormat::Parquet => {
                        layout_guard("Parquet", table, rows, None, &self.parquet)?
                    }
                }
            }
        }
        Ok(())
    }
}

fn validate_parquet(label: &str, options: &ParquetOptions) -> Result<(), GenerationError> {
    range(
        &format!("{label} Row Group rows"),
        options.row_group_rows,
        1,
        1_048_576,
    )?;
    range(
        &format!("{label} page size (KiB)"),
        options.page_kib,
        1,
        1024,
    )?;
    range(&format!("{label} page rows"), options.page_rows, 1, 65_536)?;
    if options.statistics == StatisticsLevel::Page && !options.offset_index {
        return Err(invalid(format!(
            "{label} page statistics require Offset Index. Enable Offset Index or choose chunk/no statistics."
        )));
    }
    fpp(&format!("{label} Bloom Filter"), options.bloom_fpp)
}

fn range(label: &str, value: u32, minimum: u32, maximum: u32) -> Result<(), GenerationError> {
    if !(minimum..=maximum).contains(&value) {
        return Err(invalid(format!(
            "{label} must be between {minimum} and {maximum}."
        )));
    }
    Ok(())
}

fn fpp(label: &str, value: f64) -> Result<(), GenerationError> {
    if !value.is_finite() || !(0.0001..=0.1).contains(&value) {
        return Err(invalid(format!(
            "{label} false-positive probability must be between 0.0001 and 0.1."
        )));
    }
    Ok(())
}

fn upper_rows(table: TpchTable, scale: ScaleFactor) -> u64 {
    let thousandths = match scale {
        ScaleFactor::Tiny => 1,
        ScaleFactor::Small => 10,
        ScaleFactor::Medium => 100,
        ScaleFactor::Large => 1000,
    };
    let full_scale = match table {
        TpchTable::Region => return 5,
        TpchTable::Nation => return 25,
        TpchTable::Supplier => 10_000,
        TpchTable::Customer => 150_000,
        TpchTable::Part => 200_000,
        TpchTable::Partsupp => 800_000,
        TpchTable::Orders => 1_500_000,
        TpchTable::Lineitem => 1_500_000 * 7,
    };
    full_scale * thousandths / 1000
}

fn layout_guard(
    label: &str,
    table: TpchTable,
    rows: u64,
    file_rows: Option<u32>,
    options: &ParquetOptions,
) -> Result<(), GenerationError> {
    let per_file = file_rows.map(u64::from).unwrap_or(rows).min(rows);
    let files = rows.div_ceil(per_file);
    let per_group = u64::from(options.row_group_rows).min(per_file);
    let groups = files * per_file.div_ceil(per_group);
    // All TPC-H scalar values fit below this conservative per-column width.
    // Include a possible dictionary page rather than asserting an exact count.
    let pages_in_group = per_group
        .div_ceil(u64::from(options.page_rows))
        .max((per_group * 256).div_ceil(u64::from(options.page_kib) * 1024))
        + u64::from(options.dictionary);
    if files > 1024 || groups > 8192 || groups * pages_in_group > 16_384 {
        return Err(invalid(format!(
            "{label} layout for {} exceeds the bounded file/Row Group/page envelope at this scale. Increase file, Row Group or page size, lower scale, or select fewer large tables.",
            table.as_str()
        )));
    }
    Ok(())
}

fn invalid(message: impl Into<String>) -> GenerationError {
    GenerationError::new("invalidRequest", message)
}
