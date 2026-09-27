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
}

impl OutputFormat {
    pub const ALL: [Self; 1] = [Self::Parquet];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Parquet => "parquet",
        }
    }

    pub fn target_kind(self) -> &'static str {
        match self {
            Self::Parquet => "parquetFile",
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

    /// Validate the standalone Parquet writer request.
    pub fn validate_parquet(&self) -> Result<(), GenerationError> {
        self.validate_selection()?;
        if self.formats.as_slice() != [OutputFormat::Parquet] {
            return Err(GenerationError::new(
                "invalidRequest",
                "The Parquet writer accepts only the Parquet output format.",
            ));
        }
        self.format_options.validate(self)
    }

    fn validate_selection(&self) -> Result<(), GenerationError> {
        if self.tables.is_empty()
            || self.tables.len() > 8
            || self.formats.is_empty()
            || self.formats.len() > OutputFormat::ALL.len()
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
