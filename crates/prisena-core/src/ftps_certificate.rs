//! Native FTPS certificate observations (WP11b; owner D7 on map #912).
//!
//! The Driver's leaf verifier reports every end-entity certificate it decides
//! on through `FtpsCertificateReporter`. This process-wide, bounded store
//! keeps the latest actionable observation (a first contact or a changed
//! certificate) of each Connection, addressed by an opaque native reference,
//! and when its trusted certificate last matched. The WebView can ask to
//! confirm or clear a reference; it can never supply a certificate,
//! fingerprint or endpoint. Confirmation rechecks the reference against the
//! current Connection, Revision, endpoint and trust epoch, in a native sheet.
//! While a current observation is unresolved, no new connection is attempted
//! for that Connection: neither a retry nor an automatic refresh can pass a
//! changed certificate. Nothing here is persisted; a restart forgets
//! observations.
//!
//! The registry synchronizes the current Binding (Revision and trust epoch)
//! of every FTPS Connection after each committed change. A report about any
//! other Binding (a late operation of an older Revision or epoch, a deleted
//! or replaced Connection) is dropped, and synchronization removes what no
//! longer describes a current Binding. A changed certificate stays under
//! review until the user confirms or dismisses it: no later match or report
//! replaces it, and capacity never evicts it. This mirrors the WP10b SFTP
//! host-key store rule for rule; the two stores are deliberately separate.

use crate::application_settings::{SettingsMutation, SettingsSnapshot};
use crate::connection_registry::{
    FtpsCertificateObservationKind, FtpsCertificateObservationProjection, FtpsCertificateRequest,
    FtpsTrustView,
};
use crate::ftps_settings::{FtpsCertificateFactsV1, FtpsModeV1, certificate_fingerprint};
use crate::workspace_root::{
    CertificateDecision, FtpsCertificateTrustV1, FtpsConnectionBinding, ObservedCertificate,
    StorageFailure, StorageSessionKey,
};
use prisena_storage_access::FtpsFailure;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// One actionable observation per Connection, bounded by the registry size
/// (D8 value adopted 2026-10-31, revisable by measurement; the SFTP store's value).
pub const MAX_FTPS_CERTIFICATE_OBSERVATIONS: usize = 256;
/// A later match of the same trusted certificate hints the Windows at most
/// this often per Connection (D8 value adopted 2026-10-31, revisable by measurement).
pub const FTPS_MATCH_HINT_INTERVAL_MS: u64 = 60_000;
const OBSERVATION_ID_PREFIX: &str = "ftps-certificate-observation-";

impl FtpsCertificateObservationKind {
    fn under_review(self) -> bool {
        self == Self::Changed
    }
}

/// One native observation, correlated with the Binding that made it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FtpsCertificateObservation {
    pub id: String,
    pub connection_id: String,
    pub connection_revision: String,
    pub trust_epoch: u64,
    pub host: String,
    pub port: u16,
    pub mode: FtpsModeV1,
    pub sha256: [u8; 32],
    pub fingerprint: String,
    pub facts: FtpsCertificateFactsV1,
    pub kind: FtpsCertificateObservationKind,
    pub observed_at_unix_ms: u64,
}

impl FtpsCertificateObservation {
    pub(crate) fn projection(&self) -> FtpsCertificateObservationProjection {
        FtpsCertificateObservationProjection {
            observation_id: self.id.clone(),
            kind: self.kind,
            host: self.host.clone(),
            port: self.port,
            mode: self.mode,
            fingerprint: self.fingerprint.clone(),
            facts: self.facts.clone(),
            trust_epoch: self.trust_epoch,
            observed_at_unix_ms: self.observed_at_unix_ms,
        }
    }

    /// Still about the Connection as it is now: same Revision, endpoint and
    /// trust epoch. Anything older can be neither shown nor confirmed.
    pub(crate) fn is_current(
        &self,
        connection_revision: &str,
        host: &str,
        port: u16,
        trust_epoch: u64,
    ) -> bool {
        self.connection_revision == connection_revision
            && self.host == host
            && self.port == port
            && self.trust_epoch == trust_epoch
    }
}

/// What `record` did with one report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RecordOutcome {
    /// Kept as the Connection's actionable observation.
    Recorded,
    /// A changed certificate of this Binding is still under review; the
    /// report does not replace it.
    UnderReview,
    /// Not about a current Binding: dropped.
    Stale,
    /// No room without evicting an observation under review: refused.
    Full,
}

struct Match {
    connection_id: String,
    trust_epoch: u64,
    at_unix_ms: u64,
    hinted_at_unix_ms: u64,
}

#[derive(Default)]
struct State {
    /// Each FTPS Connection's current (Revision, trust epoch).
    current: HashMap<String, (String, u64)>,
    pending: Vec<FtpsCertificateObservation>,
    matched: Vec<Match>,
}

impl State {
    fn is_current(&self, connection_id: &str, revision: &str, trust_epoch: u64) -> bool {
        self.current
            .get(connection_id)
            .is_some_and(|(current, epoch)| current == revision && *epoch == trust_epoch)
    }

    /// The oldest observation that may leave at capacity: one no longer
    /// about a current Binding, else a first contact (it recurs on the next
    /// connection). Nothing under review of a current Binding ever leaves.
    fn evictable(&self) -> Option<usize> {
        self.pending
            .iter()
            .position(|pending| {
                !self.is_current(
                    &pending.connection_id,
                    &pending.connection_revision,
                    pending.trust_epoch,
                )
            })
            .or_else(|| {
                self.pending
                    .iter()
                    .position(|pending| !pending.kind.under_review())
            })
    }
}

/// The process-wide observation store; cheap to share with every Driver.
pub struct FtpsCertificateObservations {
    state: Mutex<State>,
    notifier: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    capacity: usize,
}

impl FtpsCertificateObservations {
    pub fn new() -> Arc<Self> {
        Self::with_capacity(MAX_FTPS_CERTIFICATE_OBSERVATIONS)
    }

    pub(crate) fn with_capacity(capacity: usize) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::default(),
            notifier: Mutex::default(),
            capacity,
        })
    }

    /// The native shell's change hint (an event telling Windows to reread).
    /// It must not block: it is called from inside a TLS handshake.
    pub fn set_notifier(&self, notifier: Arc<dyn Fn() + Send + Sync>) {
        *self
            .notifier
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(notifier);
    }

    fn notify(&self) {
        let notifier = self
            .notifier
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if let Some(notifier) = notifier {
            notifier();
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(crate) fn mint_id() -> Option<String> {
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).ok()?;
        Some(format!("{OBSERVATION_ID_PREFIX}{}", hex::encode(random)))
    }

    /// The registry's current FTPS Bindings (Connection, Revision, trust
    /// epoch), after every committed change. Observations and matches of
    /// anything else leave: a deleted or replaced (import, reset) Connection,
    /// an older Revision or epoch. The registry's own change event already
    /// tells Windows to reread, so this sends no hint.
    pub(crate) fn sync_current(&self, current: impl IntoIterator<Item = (String, String, u64)>) {
        let mut state = self.state();
        state.current = current
            .into_iter()
            .map(|(connection, revision, epoch)| (connection, (revision, epoch)))
            .collect();
        let State {
            current,
            pending,
            matched,
        } = &mut *state;
        pending.retain(|pending| {
            current
                .get(&pending.connection_id)
                .is_some_and(|(revision, epoch)| {
                    *revision == pending.connection_revision && *epoch == pending.trust_epoch
                })
        });
        matched.retain(|matched| {
            current
                .get(&matched.connection_id)
                .is_some_and(|(_, epoch)| *epoch == matched.trust_epoch)
        });
    }

    /// Keep one actionable observation of a current Binding. A first contact
    /// replaces the Connection's previous first contact; a changed
    /// certificate under review is never replaced. At capacity the oldest
    /// evictable observation leaves; when none may, the report is refused.
    pub(crate) fn record(&self, observation: FtpsCertificateObservation) -> RecordOutcome {
        let outcome = {
            let mut state = self.state();
            if !state.is_current(
                &observation.connection_id,
                &observation.connection_revision,
                observation.trust_epoch,
            ) {
                return RecordOutcome::Stale;
            }
            match state
                .pending
                .iter()
                .position(|pending| pending.connection_id == observation.connection_id)
            {
                Some(index) if state.pending[index].kind.under_review() => {
                    return RecordOutcome::UnderReview;
                }
                Some(index) => {
                    state.pending[index] = observation;
                }
                None => {
                    if state.pending.len() >= self.capacity {
                        let Some(index) = state.evictable() else {
                            return RecordOutcome::Full;
                        };
                        state.pending.remove(index);
                    }
                    state.pending.push(observation);
                }
            }
            RecordOutcome::Recorded
        };
        self.notify();
        outcome
    }

    /// Whether a report about this Connection could be kept now. An
    /// acquisition refuses (Limit) rather than connect when it could not.
    pub(crate) fn can_record(&self, connection_id: &str) -> bool {
        let state = self.state();
        state.pending.len() < self.capacity
            || state
                .pending
                .iter()
                .any(|pending| pending.connection_id == connection_id)
            || state.evictable().is_some()
    }

    /// The current trusted certificate matched. Only the time is recorded
    /// (per Connection and trust epoch, so a same-endpoint access edit keeps
    /// it); an observation under review stays until the user resolves it.
    /// The first match, and later ones at most every
    /// `FTPS_MATCH_HINT_INTERVAL_MS`, send the change hint.
    pub(crate) fn matched(
        &self,
        connection_id: &str,
        connection_revision: &str,
        trust_epoch: u64,
        at_unix_ms: u64,
    ) {
        let hint = {
            let mut state = self.state();
            if !state.is_current(connection_id, connection_revision, trust_epoch) {
                return;
            }
            match state.matched.iter_mut().find(|matched| {
                matched.connection_id == connection_id && matched.trust_epoch == trust_epoch
            }) {
                Some(matched) => {
                    matched.at_unix_ms = matched.at_unix_ms.max(at_unix_ms);
                    let due = at_unix_ms
                        >= matched
                            .hinted_at_unix_ms
                            .saturating_add(FTPS_MATCH_HINT_INTERVAL_MS);
                    if due {
                        matched.hinted_at_unix_ms = at_unix_ms;
                    }
                    due
                }
                None => {
                    state
                        .matched
                        .retain(|matched| matched.connection_id != connection_id);
                    state.matched.push(Match {
                        connection_id: connection_id.to_owned(),
                        trust_epoch,
                        at_unix_ms,
                        hinted_at_unix_ms: at_unix_ms,
                    });
                    true
                }
            }
        };
        if hint {
            self.notify();
        }
    }

    pub(crate) fn pending(&self, connection_id: &str) -> Option<FtpsCertificateObservation> {
        self.state()
            .pending
            .iter()
            .find(|pending| pending.connection_id == connection_id)
            .cloned()
    }

    /// When the trusted certificate of this epoch last matched in this process.
    pub(crate) fn matched_at(&self, connection_id: &str, trust_epoch: u64) -> Option<u64> {
        self.state()
            .matched
            .iter()
            .find(|matched| {
                matched.connection_id == connection_id && matched.trust_epoch == trust_epoch
            })
            .map(|matched| matched.at_unix_ms)
    }

    /// Remove exactly this reference of this Connection (confirm/clear).
    pub(crate) fn take(
        &self,
        connection_id: &str,
        observation_id: &str,
    ) -> Option<FtpsCertificateObservation> {
        let taken = {
            let mut state = self.state();
            let index = state.pending.iter().position(|pending| {
                pending.connection_id == connection_id && pending.id == observation_id
            })?;
            state.pending.remove(index)
        };
        self.notify();
        Some(taken)
    }
}

impl std::fmt::Debug for FtpsCertificateObservations {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("FtpsCertificateObservations")
    }
}

/// A native sheet's facts and the private observation it freezes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FtpsCertificateReview {
    pub connection_name: String,
    pub username: String,
    pub trusted: Option<FtpsCertificateTrustV1>,
    pub observed: FtpsCertificateObservationProjection,
    key: StorageSessionKey,
    original: FtpsCertificateObservation,
}

impl FtpsCertificateObservations {
    pub fn sync_settings(&self, settings: &SettingsSnapshot) {
        self.sync_current(settings.connections().iter().filter_map(|row| {
            row.access.ftps()?;
            Some((
                row.connection_id.clone(),
                row.connection_revision.clone(),
                row.certificate_trust
                    .as_deref()
                    .map_or(0, FtpsCertificateTrustV1::trust_epoch),
            ))
        }));
    }

    /// Resolve the current Binding and any pending trust review before a
    /// native caller reads a credential.
    pub fn authorize(
        &self,
        settings: &SettingsSnapshot,
        key: &StorageSessionKey,
    ) -> Result<FtpsConnectionBinding, StorageFailure> {
        let binding = FtpsConnectionBinding::select(settings, &key.connection_id)
            .map_err(|_| StorageFailure::Revoked)?;
        if &binding.key != key {
            return Err(StorageFailure::Revoked);
        }
        self.sync_settings(settings);
        if self.pending(&key.connection_id).is_some() {
            return Err(StorageFailure::Ftps(FtpsFailure::CertificateAwaitingReview));
        }
        if !self.can_record(&key.connection_id) {
            return Err(StorageFailure::Ftps(
                FtpsFailure::CertificateObservationCapacity,
            ));
        }
        Ok(binding)
    }

    pub fn report(
        &self,
        settings: &SettingsSnapshot,
        key: &StorageSessionKey,
        observed: ObservedCertificate,
        decision: CertificateDecision,
        now_ms: u64,
    ) -> Result<(), StorageFailure> {
        let binding = FtpsConnectionBinding::select(settings, &key.connection_id)
            .map_err(|_| StorageFailure::Revoked)?;
        if &binding.key != key {
            return Err(StorageFailure::Revoked);
        }
        self.sync_settings(settings);
        let kind = match decision {
            CertificateDecision::Matched => {
                if self.pending(&key.connection_id).is_some() {
                    return Err(StorageFailure::TrustChanged);
                }
                self.matched(
                    &key.connection_id,
                    &key.connection_revision,
                    key.trust_epoch,
                    now_ms,
                );
                return Ok(());
            }
            CertificateDecision::FirstContact => FtpsCertificateObservationKind::FirstContact,
            CertificateDecision::Changed => FtpsCertificateObservationKind::Changed,
        };
        let outcome = self.record(FtpsCertificateObservation {
            id: Self::mint_id().ok_or(StorageFailure::Internal)?,
            connection_id: key.connection_id.clone(),
            connection_revision: key.connection_revision.clone(),
            trust_epoch: key.trust_epoch,
            host: binding.configuration.host().to_owned(),
            port: binding.configuration.port(),
            mode: binding.configuration.mode(),
            sha256: observed.sha256,
            fingerprint: certificate_fingerprint(observed.sha256),
            facts: FtpsCertificateFactsV1::from_observed(&observed.facts),
            kind,
            observed_at_unix_ms: now_ms,
        });
        match outcome {
            RecordOutcome::Recorded | RecordOutcome::UnderReview => Ok(()),
            RecordOutcome::Stale => Err(StorageFailure::Revoked),
            RecordOutcome::Full => Err(StorageFailure::Ftps(
                FtpsFailure::CertificateObservationCapacity,
            )),
        }
    }

    pub fn view(&self, settings: &SettingsSnapshot, id: &str) -> Option<FtpsTrustView> {
        let row = settings
            .connections()
            .iter()
            .find(|row| row.connection_id == id)?;
        let binding = FtpsConnectionBinding::select(settings, id).ok()?;
        self.sync_settings(settings);
        Some(FtpsTrustView {
            trusted: row.certificate_trust.as_deref().cloned(),
            pending: self.pending(id).map(|value| value.projection()),
            last_match_unix_ms: self.matched_at(id, binding.key.trust_epoch),
        })
    }

    pub fn review(
        &self,
        settings: &SettingsSnapshot,
        request: &FtpsCertificateRequest,
    ) -> Option<FtpsCertificateReview> {
        if settings.document_revision() != request.expected_document_revision {
            return None;
        }
        let view = self.view(settings, &request.connection_id)?;
        let binding = FtpsConnectionBinding::select(settings, &request.connection_id).ok()?;
        let original = self.pending(&request.connection_id)?;
        if original.id != request.observation_id
            || original.mode != binding.configuration.mode()
            || !original.is_current(
                &binding.key.connection_revision,
                binding.configuration.host(),
                binding.configuration.port(),
                binding.key.trust_epoch,
            )
        {
            return None;
        }
        Some(FtpsCertificateReview {
            connection_name: binding.display_name,
            username: binding.configuration.username().to_owned(),
            trusted: view.trusted,
            observed: original.projection(),
            key: binding.key,
            original,
        })
    }

    pub fn confirmation_mutation(
        &self,
        settings: &SettingsSnapshot,
        request: &FtpsCertificateRequest,
        frozen: &FtpsCertificateReview,
        now_ms: u64,
    ) -> Option<SettingsMutation> {
        if self.review(settings, request).as_ref() != Some(frozen) {
            return None;
        }
        let original = &frozen.original;
        let trust = FtpsCertificateTrustV1::new(
            &original.host,
            original.port,
            original.sha256,
            original.facts.clone(),
            original.trust_epoch.checked_add(1)?,
            now_ms,
        )
        .ok()?;
        Some(SettingsMutation::SetFtpsCertificateTrust {
            connection_id: original.connection_id.clone(),
            expected_connection_revision: original.connection_revision.clone(),
            expected_trust_epoch: original.trust_epoch,
            trust,
        })
    }

    pub fn dismiss(&self, settings: &SettingsSnapshot, request: &FtpsCertificateRequest) -> bool {
        self.review(settings, request).is_some()
            && self
                .take(&request.connection_id, &request.observation_id)
                .is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ftps_settings::{certificate_fingerprint, sample_certificate_facts};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn observation(
        connection: &str,
        kind: FtpsCertificateObservationKind,
        epoch: u64,
    ) -> FtpsCertificateObservation {
        FtpsCertificateObservation {
            id: FtpsCertificateObservations::mint_id().unwrap(),
            connection_id: connection.into(),
            connection_revision: "revision".into(),
            trust_epoch: epoch,
            host: "ftp.example.com".into(),
            port: 21,
            mode: FtpsModeV1::Explicit,
            sha256: [9; 32],
            fingerprint: certificate_fingerprint([9; 32]),
            facts: sample_certificate_facts("ftp.example.com"),
            kind,
            observed_at_unix_ms: 1,
        }
    }

    fn current(store: &FtpsCertificateObservations, bindings: &[(&str, u64)]) {
        store.sync_current(
            bindings
                .iter()
                .map(|(connection, epoch)| ((*connection).into(), "revision".into(), *epoch)),
        );
    }

    fn counted(store: &FtpsCertificateObservations) -> Arc<AtomicUsize> {
        let notified = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&notified);
        store.set_notifier(Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        }));
        notified
    }

    #[test]
    fn the_store_keeps_one_observation_per_current_binding_and_notifies() {
        let store = FtpsCertificateObservations::new();
        let notified = counted(&store);
        current(&store, &[("a", 0)]);
        let first = observation("a", FtpsCertificateObservationKind::FirstContact, 0);
        assert_eq!(store.record(first.clone()), RecordOutcome::Recorded);
        let replacement = observation("a", FtpsCertificateObservationKind::FirstContact, 0);
        assert_eq!(store.record(replacement.clone()), RecordOutcome::Recorded);
        assert_eq!(store.pending("a"), Some(replacement.clone()));
        assert!(
            store.take("a", &first.id).is_none(),
            "a replaced reference is gone"
        );
        assert!(
            store.take("b", &replacement.id).is_none(),
            "another Connection's reference"
        );
        assert_eq!(
            store.pending("a").map(|pending| pending.projection().facts),
            Some(sample_certificate_facts("ftp.example.com"))
        );
        assert_eq!(store.take("a", &replacement.id), Some(replacement));
        assert!(store.pending("a").is_none());
        assert_eq!(notified.load(Ordering::SeqCst), 3);
        // Not a current Binding: an unknown Connection or another epoch.
        assert_eq!(
            store.record(observation(
                "b",
                FtpsCertificateObservationKind::FirstContact,
                0
            )),
            RecordOutcome::Stale
        );
        assert_eq!(
            store.record(observation("a", FtpsCertificateObservationKind::Changed, 1)),
            RecordOutcome::Stale
        );
        assert_eq!(notified.load(Ordering::SeqCst), 3);
        let id = FtpsCertificateObservations::mint_id().unwrap();
        assert_eq!(id.len(), OBSERVATION_ID_PREFIX.len() + 32);
    }

    #[test]
    fn a_changed_certificate_stays_until_the_user_resolves_it() {
        let store = FtpsCertificateObservations::new();
        current(&store, &[("a", 1)]);
        let changed = observation("a", FtpsCertificateObservationKind::Changed, 1);
        assert_eq!(store.record(changed.clone()), RecordOutcome::Recorded);
        // A later match of the trusted certificate (an operation that
        // acquired before the change was seen) and later reports never
        // replace it.
        store.matched("a", "revision", 1, 10);
        assert_eq!(
            store.record(observation("a", FtpsCertificateObservationKind::Changed, 1)),
            RecordOutcome::UnderReview
        );
        assert_eq!(
            store.record(observation(
                "a",
                FtpsCertificateObservationKind::FirstContact,
                1
            )),
            RecordOutcome::UnderReview
        );
        assert_eq!(store.pending("a"), Some(changed.clone()));
        assert_eq!(store.matched_at("a", 1), Some(10));
        assert_eq!(store.take("a", &changed.id), Some(changed));
    }

    #[test]
    fn synchronization_drops_deleted_replaced_and_older_bindings() {
        let store = FtpsCertificateObservations::new();
        current(&store, &[("a", 1), ("b", 1), ("c", 0)]);
        store.record(observation("a", FtpsCertificateObservationKind::Changed, 1));
        store.record(observation("b", FtpsCertificateObservationKind::Changed, 1));
        store.record(observation(
            "c",
            FtpsCertificateObservationKind::FirstContact,
            0,
        ));
        store.matched("a", "revision", 1, 5);
        store.matched("b", "revision", 1, 6);
        // "a" was deleted, "b" confirmed a new certificate; "c" is unchanged.
        current(&store, &[("b", 2), ("c", 0)]);
        assert!(store.pending("a").is_none());
        assert!(store.pending("b").is_none());
        assert!(store.pending("c").is_some());
        assert_eq!(store.matched_at("a", 1), None);
        assert_eq!(store.matched_at("b", 1), None);
        // A same-endpoint access edit keeps the epoch: the match time stays.
        store.matched("b", "revision", 2, 7);
        store.sync_current([("b".to_owned(), "edited".to_owned(), 2)]);
        assert_eq!(store.matched_at("b", 2), Some(7));
        assert_eq!(
            store.record(observation("a", FtpsCertificateObservationKind::Changed, 1)),
            RecordOutcome::Stale
        );
        assert_eq!(
            store.record(observation("b", FtpsCertificateObservationKind::Changed, 2)),
            RecordOutcome::Stale
        );
    }

    #[test]
    fn capacity_evicts_first_contacts_but_never_a_review_and_then_refuses() {
        let store = FtpsCertificateObservations::with_capacity(2);
        current(&store, &[("a", 1), ("b", 0), ("c", 1), ("d", 0)]);
        store.record(observation("a", FtpsCertificateObservationKind::Changed, 1));
        store.record(observation(
            "b",
            FtpsCertificateObservationKind::FirstContact,
            0,
        ));
        assert!(store.can_record("c"));
        assert_eq!(
            store.record(observation("c", FtpsCertificateObservationKind::Changed, 1)),
            RecordOutcome::Recorded
        );
        assert!(store.pending("b").is_none(), "the first contact left");
        assert!(store.pending("a").is_some(), "the review stays");
        assert!(!store.can_record("d"));
        assert!(store.can_record("a"), "its own observation is replaceable");
        assert_eq!(
            store.record(observation(
                "d",
                FtpsCertificateObservationKind::FirstContact,
                0
            )),
            RecordOutcome::Full
        );
        assert!(store.pending("a").is_some() && store.pending("c").is_some());
    }

    #[test]
    fn a_later_match_reaches_the_last_match_fact_with_a_throttled_hint() {
        let store = FtpsCertificateObservations::new();
        let notified = counted(&store);
        current(&store, &[("a", 1)]);
        store.matched("a", "revision", 1, 1_000);
        store.matched("a", "revision", 1, 601_000);
        assert_eq!(store.matched_at("a", 1), Some(601_000));
        assert_eq!(notified.load(Ordering::SeqCst), 2);
        store.matched("a", "revision", 1, 630_000);
        assert_eq!(store.matched_at("a", 1), Some(630_000));
        assert_eq!(notified.load(Ordering::SeqCst), 2);
        store.matched("a", "revision", 0, 700_000);
        store.matched("a", "other", 1, 700_000);
        assert_eq!(store.matched_at("a", 1), Some(630_000));
    }
}
