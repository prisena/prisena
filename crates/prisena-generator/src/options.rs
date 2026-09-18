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
option_enum!(OrcCompression, Zlib, None => "none", Zlib => "zlib", Snappy => "snappy", Zstd => "zstd");
option_enum!(AvroCodec, Null, Null => "null", Deflate => "deflate", Snappy => "snappy", Zstandard => "zstandard");
option_enum!(CsvLineEnding, Crlf, Lf => "lf", Crlf => "crlf");
option_enum!(CsvQuoteStyle, Necessary, Necessary => "necessary", Always => "always");
option_enum!(PaimonCompression, Zstd, None => "none", Snappy => "snappy", Zstd => "zstd", Gzip => "gzip", Lz4 => "lz4");
option_enum!(MetadataStats, Full, None => "none", Counts => "counts", Full => "full");
option_enum!(HudiIndexType, Simple, Simple => "simple", Bloom => "bloom");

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

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct OrcOptions {
    pub compression: OrcCompression,
    #[serde(rename = "stripeMiB")]
    pub stripe_mib: u32,
    #[serde(rename = "bufferKiB")]
    pub buffer_kib: u32,
    pub row_index_stride: u32,
    pub bloom_columns: BloomColumns,
    pub bloom_fpp: f64,
}

impl Default for OrcOptions {
    fn default() -> Self {
        Self {
            compression: OrcCompression::Zlib,
            stripe_mib: 64,
            buffer_kib: 256,
            row_index_stride: 10_000,
            bloom_columns: BloomColumns::None,
            bloom_fpp: 0.05,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct AvroOptions {
    #[serde(rename = "blockKiB")]
    pub block_kib: u32,
    pub codec: AvroCodec,
}

impl Default for AvroOptions {
    fn default() -> Self {
        Self {
            block_kib: 16,
            codec: AvroCodec::Null,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct CsvOptions {
    pub line_ending: CsvLineEnding,
    pub quote_style: CsvQuoteStyle,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct PaimonOptions {
    #[serde(rename = "targetFileMiB")]
    pub target_file_mib: u32,
    #[serde(rename = "parquetBufferMiB")]
    pub parquet_buffer_mib: u32,
    pub bucket_count: i32,
    pub compression: PaimonCompression,
    pub metadata_stats: MetadataStats,
}

impl Default for PaimonOptions {
    fn default() -> Self {
        Self {
            target_file_mib: 32,
            parquet_buffer_mib: 16,
            bucket_count: -1,
            compression: PaimonCompression::Zstd,
            metadata_stats: MetadataStats::Full,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct TableParquetOptions {
    pub data_file_rows: u32,
    pub parquet: ParquetOptions,
}

impl Default for TableParquetOptions {
    fn default() -> Self {
        Self {
            data_file_rows: 65_536,
            parquet: ParquetOptions::default(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct HudiOptions {
    pub index_type: HudiIndexType,
    pub compression: ParquetCompression,
    #[serde(rename = "rowGroupMiB")]
    pub row_group_mib: u32,
    #[serde(rename = "pageKiB")]
    pub page_kib: u32,
    #[serde(rename = "maxFileMiB")]
    pub max_file_mib: u32,
}

impl Default for HudiOptions {
    fn default() -> Self {
        Self {
            index_type: HudiIndexType::Simple,
            compression: ParquetCompression::None,
            row_group_mib: 8,
            page_kib: 1024,
            max_file_mib: 64,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatOptions {
    pub parquet: ParquetOptions,
    pub orc: OrcOptions,
    pub avro: AvroOptions,
    pub csv: CsvOptions,
    pub paimon: PaimonOptions,
    pub iceberg: TableParquetOptions,
    pub delta: TableParquetOptions,
    pub hudi: HudiOptions,
}

impl FormatOptions {
    pub(crate) fn validate_orc(&self) -> Result<(), GenerationError> {
        range("ORC stripe size (MiB)", self.orc.stripe_mib, 1, 128)?;
        range("ORC compression buffer (KiB)", self.orc.buffer_kib, 4, 1024)?;
        if self.orc.row_index_stride != 0 {
            range(
                "ORC Row Index stride",
                self.orc.row_index_stride,
                1000,
                1_000_000,
            )?;
        }
        if self.orc.row_index_stride == 0 && self.orc.bloom_columns != BloomColumns::None {
            return Err(invalid(
                "ORC Bloom Filters require a nonzero Row Index stride.",
            ));
        }
        fpp("ORC Bloom Filter", self.orc.bloom_fpp)
    }

    pub(crate) fn validate_paimon(&self) -> Result<(), GenerationError> {
        range(
            "Paimon target file size (MiB)",
            self.paimon.target_file_mib,
            1,
            256,
        )?;
        range(
            "Paimon Parquet buffer (MiB)",
            self.paimon.parquet_buffer_mib,
            1,
            128,
        )?;
        if self.paimon.bucket_count != -1 && !(1..=64).contains(&self.paimon.bucket_count) {
            return Err(invalid(
                "Paimon bucket count must be -1 for unaware append or between 1 and 64.",
            ));
        }
        if self.paimon.bucket_count.max(1) as u64 * u64::from(self.paimon.parquet_buffer_mib) > 256
        {
            return Err(invalid(
                "Reduce Paimon buckets or buffer size: their combined configured buffer must not exceed 256 MiB.",
            ));
        }
        Ok(())
    }

    pub(crate) fn validate_iceberg(&self, spec: &GenerationSpec) -> Result<(), GenerationError> {
        validate_parquet("Iceberg Parquet", &self.iceberg.parquet)?;
        range(
            "Iceberg data file rows",
            self.iceberg.data_file_rows,
            1,
            1_048_576,
        )?;
        for &table in &spec.tables {
            layout_guard(
                "Iceberg",
                table,
                upper_rows(table, spec.scale_factor),
                Some(self.iceberg.data_file_rows),
                &self.iceberg.parquet,
            )?;
        }
        Ok(())
    }

    pub(crate) fn validate_delta(&self, spec: &GenerationSpec) -> Result<(), GenerationError> {
        validate_parquet("Delta Parquet", &self.delta.parquet)?;
        range(
            "Delta data file rows",
            self.delta.data_file_rows,
            1,
            1_048_576,
        )?;
        for &table in &spec.tables {
            layout_guard(
                "Delta",
                table,
                upper_rows(table, spec.scale_factor),
                Some(self.delta.data_file_rows),
                &self.delta.parquet,
            )?;
        }
        Ok(())
    }

    pub(crate) fn validate_hudi(&self) -> Result<(), GenerationError> {
        range("Hudi Row Group size (MiB)", self.hudi.row_group_mib, 1, 64)?;
        range("Hudi page size (KiB)", self.hudi.page_kib, 4, 1024)?;
        range(
            "Hudi maximum file size (MiB)",
            self.hudi.max_file_mib,
            1,
            128,
        )?;
        if self.hudi.page_kib > self.hudi.row_group_mib * 1024
            || self.hudi.row_group_mib > self.hudi.max_file_mib
        {
            return Err(invalid(
                "Hudi page size must not exceed Row Group size, and Row Group size must not exceed maximum file size.",
            ));
        }
        Ok(())
    }

    pub fn validate(&self, spec: &GenerationSpec) -> Result<(), GenerationError> {
        validate_parquet("Parquet", &self.parquet)?;
        validate_parquet("Iceberg Parquet", &self.iceberg.parquet)?;
        validate_parquet("Delta Parquet", &self.delta.parquet)?;
        range(
            "Iceberg data file rows",
            self.iceberg.data_file_rows,
            1,
            1_048_576,
        )?;
        range(
            "Delta data file rows",
            self.delta.data_file_rows,
            1,
            1_048_576,
        )?;
        self.validate_orc()?;
        range("Avro block size (KiB)", self.avro.block_kib, 1, 1024)?;
        self.validate_paimon()?;
        self.validate_hudi()?;
        for &format in &spec.formats {
            for &table in &spec.tables {
                let rows = upper_rows(table, spec.scale_factor);
                match format {
                    OutputFormat::Parquet => {
                        layout_guard("Parquet", table, rows, None, &self.parquet)?
                    }
                    OutputFormat::Iceberg => layout_guard(
                        "Iceberg",
                        table,
                        rows,
                        Some(self.iceberg.data_file_rows),
                        &self.iceberg.parquet,
                    )?,
                    OutputFormat::Delta => layout_guard(
                        "Delta",
                        table,
                        rows,
                        Some(self.delta.data_file_rows),
                        &self.delta.parquet,
                    )?,
                    _ => {}
                }
            }
        }
        Ok(())
    }

    pub(crate) fn validate_parquet(&self, spec: &GenerationSpec) -> Result<(), GenerationError> {
        validate_parquet("Parquet", &self.parquet)?;
        for &table in &spec.tables {
            layout_guard(
                "Parquet",
                table,
                upper_rows(table, spec.scale_factor),
                None,
                &self.parquet,
            )?;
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
