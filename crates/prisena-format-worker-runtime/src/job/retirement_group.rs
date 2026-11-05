//! Independently owned role slots; Source lifetime never pins Format control.
use crate::reader_retirement::ReaderRetirement;
use prisena_format_plugin_contract::reader_retirement::Role;
use std::sync::Arc;

pub(crate) struct RetirementGroup {
    pub(crate) channel: u64,
    pub(crate) source: Option<Arc<ReaderRetirement>>,
    pub(crate) import: Option<Arc<ReaderRetirement>>,
    pub(crate) format: Option<Arc<ReaderRetirement>>,
    pub(crate) format_reserved: bool,
}
impl RetirementGroup {
    pub(crate) fn actor(&self, role: Role) -> Option<&Arc<ReaderRetirement>> {
        match role {
            Role::SourceRoot => self.source.as_ref(),
            Role::OpenImport => self.import.as_ref(),
            Role::Format => self.format.as_ref(),
        }
    }
    pub(crate) fn slot(&mut self, role: Role) -> &mut Option<Arc<ReaderRetirement>> {
        match role {
            Role::SourceRoot => &mut self.source,
            Role::OpenImport => &mut self.import,
            Role::Format => &mut self.format,
        }
    }
    pub(crate) fn empty(&self) -> bool {
        self.source.is_none()
            && self.import.is_none()
            && self.format.is_none()
            && !self.format_reserved
    }
}
