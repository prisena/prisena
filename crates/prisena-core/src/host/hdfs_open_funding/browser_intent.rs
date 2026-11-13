//! HD15's actual native Root/Entry intent and fresh file Activation. A listed
//! name or an extension hint never authorizes a Source or substitutes a Check.
use super::*;
use crate::connection_registry::hdfs_access::file_activation::HdfsFileActivationRequest;
use crate::host_api::BrowserSourceIntent;
use crate::workspace_browser::application::{BrowserMountAccess, BrowserOpenSource};

pub struct PreparedBrowserHdfsSource {
    source: BrowserOpenSource,
    observation: HdfsFileObservation,
    intention: crate::hdfs_reader_startup::NativeReadingIntent,
    route: OpeningRoute,
    bound_selection: Option<ValidatedOperationSelection>,
    open: String,
    intent: BrowserSourceIntent,
}
impl Workbench {
    pub async fn prepare_browser_hdfs_source_qualified(
        self: &Arc<Self>,
        selection: ValidatedOperationSelection,
        open: &str,
        source: BrowserOpenSource,
        intent: Option<BrowserSourceIntent>,
        registry: &impl BrowserMountAccess,
    ) -> Result<PreparedBrowserHdfsSource, SelectedHostError> {
        self.ensure_open()?;
        let qualified = crate::hdfs_reader_startup::inspect_selected()
            .require_complete()
            .map_err(|_| {
                SelectedHostError::new(
                    SelectedHostErrorCode::InvalidAuthority,
                    "hdfs-native-source-unqualified",
                )
            })?;
        let seed = source
            .hdfs_seed()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
        if source.is_directory() {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        }
        let intention = qualified
            .freeze_reading_intent(seed.started_at())
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
        let facts = self
            .workspace
            .remote_root(source.root_id())?
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        if !seed.mount_scope().matches(
            &facts.mount_id,
            &facts.connection_id,
            &facts.connection_revision,
            &seed.binding().binding,
        ) {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        let route = self
            .process
            .workers
            .opening_route_provider(ProviderOperation::verified(&selection))?;
        let bound_selection = route.bound().is_some().then_some(selection);
        let observed = registry
            .activate_hdfs_file(
                HdfsFileActivationRequest::new(self.clone(), &facts.mount_id, seed)
                    .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?,
            )
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?
            .await
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?
            .into_observation();
        if !seed.matches_observation(&observed) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "storageBrowserEntryChanged",
            ));
        }
        Ok(PreparedBrowserHdfsSource {
            source,
            observation: observed,
            intention,
            route,
            bound_selection,
            open: open.into(),
            intent: intent.unwrap_or_default(),
        })
    }
    pub fn accept_browser_hdfs_source(
        &self,
        prepared: PreparedBrowserHdfsSource,
    ) -> Result<SourceAcceptance, SelectedHostError> {
        let PreparedBrowserHdfsSource {
            source,
            observation,
            intention,
            route,
            bound_selection,
            open,
            intent,
        } = prepared;
        let browser = self
            .existing_storage_browser()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        // Workbench→Browser is the existing publication order. There is no IO
        // inside these locks; the actual original activation already drained.
        let mut state = lock(&self.state)?;
        browser.accept_open(&source, || {
            if self.closed.load(Ordering::Acquire)
                || std::time::Instant::now() >= intention.expires_at()
                || state.openings.contains_key(&open)
                || state
                    .revoked_connection_revisions
                    .contains(&observation.identity().connection_revision)
            {
                return Err(funding_error(SelectedHostErrorCode::InvalidState));
            }
            if intent == BrowserSourceIntent::FocusOrOpen
                && let Some(session) = state.sessions().find(|session| {
                    session.presentation.state == SessionPresentationState::Live
                        && session.route.connection.is_live()
                        && route.can_bind(&session.route)
                        && session
                            .source
                            .retained_reader()
                            .is_some_and(|old| same_activation(old.observation(), &observation))
                })
            {
                return Ok(SourceAcceptance::FocusSession {
                    attachment: session.presentation.attachment.clone(),
                });
            }
            let frozen = intention
                .begin_after_activation()
                .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
            let reference = mint_private_identity("source")?;
            let funding = HdfsOpenFundingOwner::reserve_accepted(
                &self.window_id,
                &open,
                &reference,
                observation,
                frozen,
                bound_selection,
            )?;
            state.openings.insert(
                open.clone(),
                OpeningRecord {
                    route,
                    open_request_id: open.clone(),
                    source: None,
                    source_reference: reference.clone(),
                    capture_intent: None,
                    capture_factory: None,
                    capture_stop: None,
                    capture_request: None,
                    capture_job: None,
                    capture_session: None,
                    capture_preparation: None,
                    prepared_sequence: None,
                    job_id: None,
                    hdfs_funding: Some(funding),
                },
            );
            Ok(SourceAcceptance::Opening {
                source_reference: reference,
                open_request_id: open,
                source_access: HostOpeningSourceAccess::Direct,
            })
        })
    }
}
fn same_activation(old: &HdfsFileObservation, fresh: &HdfsFileObservation) -> bool {
    let a = old.identity();
    let b = fresh.identity();
    a.connection_id == b.connection_id
        && a.connection_revision == b.connection_revision
        && a.credential_binding_id == b.credential_binding_id
        && old.configuration() == fresh.configuration()
        && old.root() == fresh.root()
        && old.path() == fresh.path()
        && old
            .content()
            .ok()
            .flatten()
            .zip(fresh.content().ok().flatten())
            .is_some_and(|(a, b)| a.same_content(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fresh_activation_reuse_compares_complete_content_and_exact_binding() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        crate::connection_registry::hdfs_access::file_activation::with_file_activation_comparison_fixture(|old,fresh,changed,foreign| {
            assert!(same_activation(&old,&fresh));
            // Same Root/path/fileId is insufficient: length/full block vector
            // changed in the independently decoded fresh observation.
            assert_eq!(old.path(),changed.path());
            assert_eq!(old.content().unwrap().unwrap().file_id(),changed.content().unwrap().unwrap().file_id());
            assert!(!same_activation(&old,&changed));
            // Equal content under another immutable native Binding cannot reuse.
            assert!(old.content().unwrap().unwrap().same_content(foreign.content().unwrap().unwrap()));
            assert_ne!(old.identity().credential_binding_id,foreign.identity().credential_binding_id);
            assert!(!same_activation(&old,&foreign));
        });
    }
}
