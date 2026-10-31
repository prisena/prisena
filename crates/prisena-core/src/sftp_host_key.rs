//! Native SFTP host-key observations (WP10b; owner D6 on map #912).
//!
//! The Driver reports every key exchange's observed key and decision through
//! `SftpBindingSource::report_host_key`. This process-wide, bounded store
//! keeps the latest actionable observation (first contact, a changed key or
//! a refused certificate) of each Connection, addressed by an opaque native
//! reference, and when its trusted key last matched. The WebView can ask
//! to confirm or clear a reference; it can never supply a key, fingerprint or
//! endpoint. Confirmation rechecks the reference against the current
//! Connection, Revision, endpoint and trust epoch, in a native sheet. While a
//! current observation is unresolved, no new connection is attempted for that
//! Connection (`blocking`): neither a retry nor an automatic refresh can pass
//! a changed key. Nothing here is persisted; a restart forgets observations.

use schemars::JsonSchema;
use serde::Serialize;
use std::sync::{Arc, Mutex};

/// One actionable observation per Connection, bounded by the registry size.
pub const MAX_SFTP_HOST_KEY_OBSERVATIONS: usize = 256;
const OBSERVATION_ID_PREFIX: &str = "sftp-host-key-observation-";

/// The decisions that stop a connection before authentication.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SftpHostKeyObservationKind {
    /// No key is trusted for this endpoint yet.
    FirstContact,
    /// The server presented another key than the trusted one.
    Changed,
    /// The server presented an OpenSSH certificate; v1 trusts no CA.
    CertificateRefused,
}

/// The facts the WebView may show; the reference is opaque and native-minted.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SftpHostKeyObservationProjection {
    #[schemars(regex(pattern = r"^sftp-host-key-observation-[0-9a-f]{32}$"))]
    pub observation_id: String,
    pub kind: SftpHostKeyObservationKind,
    #[schemars(length(min = 1, max = 253))]
    pub host: String,
    #[schemars(range(min = 1, max = 65535))]
    pub port: u16,
    #[schemars(length(min = 1, max = 64))]
    pub algorithm: String,
    #[schemars(regex(pattern = r"^SHA256:[A-Za-z0-9+/]{43}$"))]
    pub fingerprint: String,
    /// The trust epoch of the Binding that observed it (0: nothing trusted).
    #[schemars(range(min = 0, max = 9007199254740991u64))]
    pub trust_epoch: u64,
    #[schemars(range(min = 0, max = 9007199254740991u64))]
    pub observed_at_unix_ms: u64,
}

/// One native observation, correlated with the Binding that made it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SftpHostKeyObservation {
    pub id: String,
    pub connection_id: String,
    pub connection_revision: String,
    pub trust_epoch: u64,
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    pub sha256: [u8; 32],
    pub fingerprint: String,
    pub kind: SftpHostKeyObservationKind,
    pub observed_at_unix_ms: u64,
}

impl SftpHostKeyObservation {
    pub(crate) fn projection(&self) -> SftpHostKeyObservationProjection {
        SftpHostKeyObservationProjection {
            observation_id: self.id.clone(),
            kind: self.kind,
            host: self.host.clone(),
            port: self.port,
            algorithm: self.algorithm.clone(),
            fingerprint: self.fingerprint.clone(),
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

#[derive(Default)]
struct State {
    pending: Vec<SftpHostKeyObservation>,
    /// (connection, revision, trust epoch, when) of the latest match.
    matched: Vec<(String, String, u64, u64)>,
}

/// The process-wide observation store; cheap to share with every Driver.
#[derive(Default)]
pub struct SftpHostKeyObservations {
    state: Mutex<State>,
    notifier: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl SftpHostKeyObservations {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// The native shell's change hint (an event telling Windows to reread).
    /// It must not block: it is called from the Driver's operation task.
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

    /// Keep the latest actionable observation of its Connection (replacing
    /// an older one); the oldest other Connection's entry leaves at capacity.
    pub(crate) fn record(&self, observation: SftpHostKeyObservation) {
        {
            let mut state = self.state();
            state
                .pending
                .retain(|pending| pending.connection_id != observation.connection_id);
            if state.pending.len() >= MAX_SFTP_HOST_KEY_OBSERVATIONS {
                state.pending.remove(0);
            }
            state.pending.push(observation);
        }
        self.notify();
    }

    /// The trusted key matched: the Connection's observation at that epoch
    /// is resolved by the server itself, and the match time is recorded.
    pub(crate) fn matched(
        &self,
        connection_id: &str,
        connection_revision: &str,
        trust_epoch: u64,
        at_unix_ms: u64,
    ) {
        let changed = {
            let mut state = self.state();
            let before = state.pending.len();
            state.pending.retain(|pending| {
                pending.connection_id != connection_id
                    || pending.connection_revision != connection_revision
                    || pending.trust_epoch != trust_epoch
            });
            let first = !state
                .matched
                .iter()
                .any(|(connection, revision, epoch, _)| {
                    connection == connection_id
                        && revision == connection_revision
                        && *epoch == trust_epoch
                });
            state
                .matched
                .retain(|(connection, ..)| connection != connection_id);
            if state.matched.len() >= MAX_SFTP_HOST_KEY_OBSERVATIONS {
                state.matched.remove(0);
            }
            state.matched.push((
                connection_id.to_owned(),
                connection_revision.to_owned(),
                trust_epoch,
                at_unix_ms,
            ));
            first || state.pending.len() != before
        };
        if changed {
            self.notify();
        }
    }

    pub(crate) fn pending(&self, connection_id: &str) -> Option<SftpHostKeyObservation> {
        self.state()
            .pending
            .iter()
            .find(|pending| pending.connection_id == connection_id)
            .cloned()
    }

    /// When the current trusted key last matched in this process.
    pub(crate) fn matched_at(
        &self,
        connection_id: &str,
        connection_revision: &str,
        trust_epoch: u64,
    ) -> Option<u64> {
        self.state()
            .matched
            .iter()
            .find(|(connection, revision, epoch, _)| {
                connection == connection_id
                    && revision == connection_revision
                    && *epoch == trust_epoch
            })
            .map(|(.., at)| *at)
    }

    /// Remove exactly this reference of this Connection (confirm/clear).
    pub(crate) fn take(
        &self,
        connection_id: &str,
        observation_id: &str,
    ) -> Option<SftpHostKeyObservation> {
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

impl std::fmt::Debug for SftpHostKeyObservations {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SftpHostKeyObservations")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    pub(crate) fn observation(
        connection: &str,
        kind: SftpHostKeyObservationKind,
        epoch: u64,
    ) -> SftpHostKeyObservation {
        SftpHostKeyObservation {
            id: SftpHostKeyObservations::mint_id().unwrap(),
            connection_id: connection.into(),
            connection_revision: "revision".into(),
            trust_epoch: epoch,
            host: "sftp.example.com".into(),
            port: 22,
            algorithm: "ssh-ed25519".into(),
            sha256: [9; 32],
            fingerprint: russh::keys::ssh_key::Fingerprint::Sha256([9; 32]).to_string(),
            kind,
            observed_at_unix_ms: 1,
        }
    }

    #[test]
    fn the_store_keeps_one_bounded_observation_per_connection_and_notifies() {
        let store = SftpHostKeyObservations::new();
        let notified = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&notified);
        store.set_notifier(Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        }));
        let first = observation("a", SftpHostKeyObservationKind::FirstContact, 0);
        store.record(first.clone());
        let replacement = observation("a", SftpHostKeyObservationKind::FirstContact, 0);
        store.record(replacement.clone());
        assert_eq!(store.pending("a"), Some(replacement.clone()));
        assert!(
            store.take("a", &first.id).is_none(),
            "a replaced reference is gone"
        );
        assert!(
            store.take("b", &replacement.id).is_none(),
            "another Connection's reference"
        );
        assert_eq!(store.take("a", &replacement.id), Some(replacement));
        assert!(store.pending("a").is_none());
        assert_eq!(notified.load(Ordering::SeqCst), 3);
        for index in 0..MAX_SFTP_HOST_KEY_OBSERVATIONS + 5 {
            store.record(observation(
                &format!("c{index}"),
                SftpHostKeyObservationKind::Changed,
                1,
            ));
        }
        assert_eq!(store.state().pending.len(), MAX_SFTP_HOST_KEY_OBSERVATIONS);
        assert!(store.pending("c0").is_none());
        let id = SftpHostKeyObservations::mint_id().unwrap();
        assert_eq!(id.len(), OBSERVATION_ID_PREFIX.len() + 32);
    }

    #[test]
    fn a_match_resolves_only_its_own_epoch_and_records_when() {
        let store = SftpHostKeyObservations::new();
        let changed = observation("a", SftpHostKeyObservationKind::Changed, 2);
        store.record(changed.clone());
        store.matched("a", "revision", 1, 10);
        assert_eq!(
            store.pending("a"),
            Some(changed),
            "an older epoch's match does not resolve a newer observation"
        );
        store.matched("a", "revision", 2, 11);
        assert!(store.pending("a").is_none());
        assert_eq!(store.matched_at("a", "revision", 2), Some(11));
        assert_eq!(store.matched_at("a", "revision", 1), None);
        assert_eq!(store.matched_at("a", "other", 2), None);
    }
}
