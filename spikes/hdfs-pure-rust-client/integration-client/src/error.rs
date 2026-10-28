//! Public errors contain fixed source-defined codes only.
#[derive(Debug)]
pub struct Error(pub &'static str);
pub type Result<T> = std::result::Result<T, Error>;
