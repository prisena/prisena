//! Core-owned selection of the native Reader's complete original startup plan.
//! The known Layout report is not payment or partial qualification. This module
//! has no default payer or Source/Job constructor. Only complete independently
//! compiled source/caller inputs can select its private qualification.
#![forbid(unsafe_code)]

mod qualification;
pub(crate) use qualification::{
    NativeReadingIntent, SelectedNativeStartupQualification,
    native_runtime_selection_working_layouts,
};
mod open;
pub(crate) use open::SourceImportSelection;

pub(crate) const fn inspect_selected() -> qualification::CensusReport {
    qualification::inspect_selected()
}

pub(crate) fn visit_native_source_rows(
    emit: impl FnMut(prisena_format_plugin_contract::native_source_layouts::SourceLayoutRow),
) -> Result<(), ()> {
    qualification::visit_core_source_rows(emit)
}

pub(crate) fn verify_compiled_source_selection() -> Result<(), &'static str> {
    qualification::verify_compiled_source_selection()
}
