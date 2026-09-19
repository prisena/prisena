use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum ScaleFactor {
    #[serde(rename = "0.001")]
    Tiny,
    #[serde(rename = "0.01")]
    Small,
    #[serde(rename = "0.1")]
    Medium,
    #[serde(rename = "1")]
    Large,
}

impl ScaleFactor {
    pub fn value(self) -> f64 {
        match self {
            Self::Tiny => 0.001,
            Self::Small => 0.01,
            Self::Medium => 0.1,
            Self::Large => 1.0,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tiny => "0.001",
            Self::Small => "0.01",
            Self::Medium => "0.1",
            Self::Large => "1",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TpchTable {
    Region,
    Nation,
    Supplier,
    Customer,
    Part,
    Partsupp,
    Orders,
    Lineitem,
}

impl TpchTable {
    pub const ALL: [Self; 8] = [
        Self::Region,
        Self::Nation,
        Self::Supplier,
        Self::Customer,
        Self::Part,
        Self::Partsupp,
        Self::Orders,
        Self::Lineitem,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Region => "region",
            Self::Nation => "nation",
            Self::Supplier => "supplier",
            Self::Customer => "customer",
            Self::Part => "part",
            Self::Partsupp => "partsupp",
            Self::Orders => "orders",
            Self::Lineitem => "lineitem",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    Parquet,
    Orc,
    Avro,
    Csv,
    Paimon,
    Iceberg,
    Delta,
    Hudi,
}

impl OutputFormat {
    pub const ALL: [Self; 8] = [
        Self::Parquet,
        Self::Orc,
        Self::Avro,
        Self::Csv,
        Self::Paimon,
        Self::Iceberg,
        Self::Delta,
        Self::Hudi,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Parquet => "parquet",
            Self::Orc => "orc",
            Self::Avro => "avro",
            Self::Csv => "csv",
            Self::Paimon => "paimon",
            Self::Iceberg => "iceberg",
            Self::Delta => "delta",
            Self::Hudi => "hudi",
        }
    }

    pub fn target_kind(self) -> &'static str {
        match self {
            Self::Parquet => "parquetFile",
            Self::Orc => "orcFile",
            Self::Avro => "avroFile",
            Self::Csv => "csvFile",
            Self::Paimon => "paimonTable",
            Self::Iceberg => "icebergTable",
            Self::Delta => "deltaTable",
            Self::Hudi => "hudiTable",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GenerationSpec {
    pub scale_factor: ScaleFactor,
    pub tables: Vec<TpchTable>,
    pub formats: Vec<OutputFormat>,
    #[serde(default)]
    pub format_options: crate::FormatOptions,
}

impl GenerationSpec {
    pub fn validate(&self) -> Result<(), GenerationError> {
        self.validate_selection()?;
        self.format_options.validate(self)
    }

    /// Validate the standalone Parquet writer request without importing the
    /// validation policy of formats that are absent from its Worker closure.
    pub fn validate_parquet(&self) -> Result<(), GenerationError> {
        self.validate_selection()?;
        if self.formats.as_slice() != [OutputFormat::Parquet] {
            return Err(GenerationError::new(
                "invalidRequest",
                "The Parquet writer accepts only the Parquet output format.",
            ));
        }
        self.format_options.validate_parquet(self)
    }

    /// Validate the standalone CSV writer request without importing option
    /// policy or helper dependencies owned by absent formats.
    pub fn validate_csv(&self) -> Result<(), GenerationError> {
        self.validate_selection()?;
        if self.formats.as_slice() != [OutputFormat::Csv] {
            return Err(GenerationError::new(
                "invalidRequest",
                "The CSV writer accepts only the CSV output format.",
            ));
        }
        Ok(())
    }

    /// Validate the standalone Avro writer without importing option or helper
    /// policy owned by formats absent from the Avro Worker closure.
    pub fn validate_avro(&self) -> Result<(), GenerationError> {
        self.validate_selection()?;
        if self.formats.as_slice() != [OutputFormat::Avro] {
            return Err(GenerationError::new(
                "invalidRequest",
                "The Avro writer accepts only the Avro output format.",
            ));
        }
        if !(1..=1024).contains(&self.format_options.avro.block_kib) {
            return Err(GenerationError::new(
                "invalidOption",
                "Avro block size (KiB) must be between 1 and 1024.",
            ));
        }
        Ok(())
    }

    /// Validate the standalone ORC writer without importing the Hudi JVM or
    /// option policy owned by formats absent from the ORC Worker closure.
    pub fn validate_orc(&self) -> Result<(), GenerationError> {
        self.validate_selection()?;
        if self.formats.as_slice() != [OutputFormat::Orc] {
            return Err(GenerationError::new(
                "invalidRequest",
                "The ORC writer accepts only the ORC output format.",
            ));
        }
        self.format_options.validate_orc()
    }

    /// Validate the Paimon writer without importing option policy owned by
    /// unrelated table formats.
    pub fn validate_paimon(&self) -> Result<(), GenerationError> {
        self.validate_selection()?;
        if self.formats.as_slice() != [OutputFormat::Paimon] {
            return Err(GenerationError::new(
                "invalidRequest",
                "The Paimon writer accepts only the Paimon output format.",
            ));
        }
        self.format_options.validate_paimon()
    }

    /// Validate the Iceberg writer without importing unrelated table writers
    /// or their runtime and option policy.
    pub fn validate_iceberg(&self) -> Result<(), GenerationError> {
        self.validate_selection()?;
        if self.formats.as_slice() != [OutputFormat::Iceberg] {
            return Err(GenerationError::new(
                "invalidRequest",
                "The Iceberg writer accepts only the Iceberg output format.",
            ));
        }
        self.format_options.validate_iceberg(self)
    }

    /// Validate the Delta writer without importing unrelated table writers
    /// or their runtime and option policy.
    pub fn validate_delta(&self) -> Result<(), GenerationError> {
        self.validate_selection()?;
        if self.formats.as_slice() != [OutputFormat::Delta] {
            return Err(GenerationError::new(
                "invalidRequest",
                "The Delta writer accepts only the Delta output format.",
            ));
        }
        self.format_options.validate_delta(self)
    }

    /// Validate the Hudi writer without importing unrelated table writers or
    /// their option policy. Only the bundled JVM helper consumes these options.
    pub fn validate_hudi(&self) -> Result<(), GenerationError> {
        self.validate_selection()?;
        if self.formats.as_slice() != [OutputFormat::Hudi] {
            return Err(GenerationError::new(
                "invalidRequest",
                "The Hudi writer accepts only the Hudi output format.",
            ));
        }
        self.format_options.validate_hudi()
    }

    fn validate_selection(&self) -> Result<(), GenerationError> {
        if self.tables.is_empty()
            || self.tables.len() > 8
            || self.formats.is_empty()
            || self.formats.len() > 8
            || self.tables.iter().collect::<BTreeSet<_>>().len() != self.tables.len()
            || self.formats.iter().collect::<BTreeSet<_>>().len() != self.formats.len()
        {
            return Err(GenerationError::new(
                "invalidRequest",
                "Select at least one table and format, without duplicate selections.",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct JavaRuntime {
    pub java: PathBuf,
    pub helper_jar: PathBuf,
}

#[derive(Clone, Debug)]
pub struct WrittenTarget {
    pub table: TpchTable,
    pub format: OutputFormat,
    pub relative_path: PathBuf,
    pub open_relative_path: PathBuf,
    pub row_count: u64,
    pub byte_count: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct WriterProgress {
    pub table: TpchTable,
    pub format: OutputFormat,
    pub rows_written: u64,
    pub completed_outputs: u32,
}

pub trait GenerationObserver: Send + Sync {
    fn checkpoint(&self) -> Result<(), GenerationError>;
    fn update(&self, progress: WriterProgress);
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GenerationError {
    pub code: String,
    pub message: String,
}

impl GenerationError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            message: message.into().chars().take(4096).collect(),
        }
    }
}

impl fmt::Display for GenerationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for GenerationError {}
