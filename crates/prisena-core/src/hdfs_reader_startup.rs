//! Core-owned selection of the native Reader's complete original startup plan.
//! The known Layout report is not payment or partial qualification. This module
//! has no I/O, default payer, Source/Job constructor or successful qualification.
#![forbid(unsafe_code)]

mod qualification;
pub(crate) use qualification::{NativeReadingIntent, SelectedNativeStartupQualification};
mod open;
pub(crate) use open::SourceImportSelection;

pub(crate) const fn inspect_selected() -> qualification::CensusReport {
    qualification::inspect_selected()
}
