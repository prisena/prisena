//! Finder's local document intents. This queue retains unclaimed AppKit
//! paths. A Workbench can redeem its own head without supplying a path.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use prisena_core::host_api::{
    FinderOpenClaimRequest, FinderOpenState, FinderOpenStateRequest, LocalOpenSourceRequest,
    LocalOpenSourceResponse, LocalPickKind, MAX_FINDER_INTENT_ID_BYTES,
};
use prisena_format_plugin_host::contract::grpc::valid_wire_id;
use tauri::{Runtime, State, Url, WebviewWindow};

use crate::SelectedHostState;
use crate::format_plugin_runtime::FormatPluginRuntime;
use crate::local_source_picker::{self, PickerGuard};

pub(crate) const PENDING_EVENT: &str = "prisena:finder-open-pending";
const MAX_PENDING: usize = 32;
const MAX_PATH_BYTES: usize = 4_096;
const MAX_ENCODED_URL_BYTES: usize = 3 * MAX_PATH_BYTES + 32;
const PARQUET: &str = "parquet";

struct Intent {
    id: String,
    path: PathBuf,
    owner: Option<String>,
}

#[derive(Default)]
struct Pending {
    intents: VecDeque<Intent>,
    unassigned_drops: u32,
    owner_drops: BTreeMap<String, u32>,
    next_id: u64,
    ready: bool,
    scheduled: bool,
    stopped: bool,
}

impl Pending {
    fn head_index(&self, owner: &str) -> Option<usize> {
        self.intents
            .iter()
            .position(|intent| intent.owner.as_deref() == Some(owner))
    }
}

#[derive(Default)]
pub(crate) struct FinderOpenQueue(Mutex<Pending>);

impl FinderOpenQueue {
    pub(crate) fn receive(&self, urls: &[Url]) {
        let Ok(mut pending) = self.0.lock() else {
            return;
        };
        if pending.stopped {
            return;
        }
        for path in urls.iter().filter_map(local_parquet_path) {
            let new_id = pending.next_id.checked_add(1);
            match new_id {
                Some(id) if pending.intents.len() < MAX_PENDING => {
                    pending.next_id = id;
                    pending.intents.push_back(Intent {
                        id: format!("finder-open-{id}"),
                        path,
                        owner: None,
                    });
                }
                _ => pending.unassigned_drops = pending.unassigned_drops.saturating_add(1),
            }
        }
    }

    pub(crate) fn mark_ready(&self) {
        if let Ok(mut pending) = self.0.lock() {
            pending.ready = true;
        }
    }

    /// At most one main-queue callback is posted, even during an Open burst.
    pub(crate) fn schedule_delivery(&self) -> bool {
        let Ok(mut pending) = self.0.lock() else {
            return false;
        };
        if pending.stopped
            || !pending.ready
            || pending.scheduled
            || (pending.unassigned_drops == 0
                && pending.intents.iter().all(|intent| intent.owner.is_some()))
        {
            return false;
        }
        pending.scheduled = true;
        true
    }

    pub(crate) fn delivery_is_scheduled(&self) -> bool {
        self.0.lock().is_ok_and(|pending| pending.scheduled)
    }

    /// A dispatched intent keeps the same owner until claim or retirement.
    pub(crate) fn assign_pending(&self, owner: Option<&str>) -> bool {
        let Ok(mut pending) = self.0.lock() else {
            return false;
        };
        pending.scheduled = false;
        let Some(owner) = owner else {
            return false;
        };
        let mut assigned = false;
        for intent in &mut pending.intents {
            if intent.owner.is_none() {
                intent.owner = Some(owner.to_owned());
                assigned = true;
            }
        }
        let dropped = std::mem::take(&mut pending.unassigned_drops);
        if dropped > 0 {
            let owner_drops = pending.owner_drops.entry(owner.into()).or_default();
            *owner_drops = owner_drops.saturating_add(dropped);
        }
        assigned || dropped > 0
    }

    pub(crate) fn retire_owner(&self, owner: &str) {
        if let Ok(mut pending) = self.0.lock() {
            pending
                .intents
                .retain(|intent| intent.owner.as_deref() != Some(owner));
            pending.owner_drops.remove(owner);
        }
    }

    pub(crate) fn stop(&self) {
        if let Ok(mut pending) = self.0.lock() {
            *pending = Pending {
                stopped: true,
                ..Pending::default()
            };
        }
    }

    fn snapshot(&self, owner: &str, finished: Option<&str>) -> Result<FinderOpenState, String> {
        let mut pending = self.0.lock().map_err(|_| "finderOpenStateUnavailable")?;
        if let Some(index) = pending.head_index(owner)
            && finished == Some(pending.intents[index].id.as_str())
        {
            pending.intents.remove(index);
        }
        Ok(FinderOpenState {
            next_intent_id: pending
                .head_index(owner)
                .map(|index| pending.intents[index].id.clone()),
            dropped: pending.owner_drops.remove(owner).unwrap_or_default(),
        })
    }

    fn claim<T>(
        &self,
        owner: &str,
        id: &str,
        reserve: impl FnOnce() -> Result<Option<T>, String>,
    ) -> Result<Option<(PathBuf, T)>, String> {
        let mut pending = self.0.lock().map_err(|_| "finderOpenStateUnavailable")?;
        let index = pending
            .head_index(owner)
            .filter(|&index| pending.intents[index].id == id)
            .ok_or("finderOpenIntentUnavailable")?;
        // Reserve the existing Open cancellation fence only for this owner's
        // actual head. No filesystem work runs under the queue lock.
        let Some(guard) = reserve()? else {
            return Ok(None);
        };
        let intent = pending
            .intents
            .remove(index)
            .ok_or("finderOpenIntentUnavailable")?;
        Ok(Some((intent.path, guard)))
    }
}

fn local_parquet_path(url: &Url) -> Option<PathBuf> {
    if url.scheme() != "file"
        || url.host_str().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.as_str().len() > MAX_ENCODED_URL_BYTES
    {
        return None;
    }
    let path = url.to_file_path().ok()?;
    let bytes = path.as_os_str().as_encoded_bytes();
    (path.is_absolute()
        && bytes.len() <= MAX_PATH_BYTES
        && !bytes.contains(&0)
        && has_parquet_suffix(&path))
    .then_some(path)
}

fn has_parquet_suffix(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("parquet") || extension.eq_ignore_ascii_case("pq")
    })
}

#[tauri::command]
pub(crate) fn next_finder_open<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: FinderOpenStateRequest,
) -> Result<FinderOpenState, String> {
    let finished = request.finished_intent_id.as_deref();
    if finished.is_some_and(|id| !valid_wire_id(id, MAX_FINDER_INTENT_ID_BYTES)) {
        return Err("finderOpenRequestInvalid".into());
    }
    let workbench = state.source_workbench(&window)?;
    state
        .finder_opens()
        .snapshot(workbench.window_id(), finished)
}

fn validate_claim(request: &LocalOpenSourceRequest) -> Result<(), String> {
    if request.kind != LocalPickKind::File
        || request.presenting_window.is_some()
        || request.operation_keys.len() != 1
        || !request.operation_keys.contains_key(PARQUET)
        || request.worker_group_ids.len() != 1
        || !request.worker_group_ids.contains_key(PARQUET)
    {
        return Err("finderOpenRequestInvalid".into());
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn claim_finder_open<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, FormatPluginRuntime>,
    request: FinderOpenClaimRequest,
) -> Result<LocalOpenSourceResponse, String> {
    let FinderOpenClaimRequest { intent_id, source } = request;
    if !valid_wire_id(&intent_id, MAX_FINDER_INTENT_ID_BYTES) {
        return Err("finderOpenRequestInvalid".into());
    }
    validate_claim(&source)?;
    let workbench = state.source_workbench(&window)?;
    let Some((path, guard)) =
        state
            .finder_opens()
            .claim(workbench.window_id(), &intent_id, || {
                let guard = PickerGuard::reserve(&workbench, &source.open_request_id)?;
                Ok((!guard.canceled()?).then_some(guard))
            })?
    else {
        return Ok(LocalOpenSourceResponse::Canceled);
    };

    local_source_picker::accept_finder_file(
        workbench,
        format_plugins.inner().clone(),
        source,
        path,
        guard,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(path: &str) -> Url {
        Url::from_file_path(path).unwrap()
    }

    fn ready_queue() -> FinderOpenQueue {
        let queue = FinderOpenQueue::default();
        queue.mark_ready();
        queue
    }

    #[test]
    fn local_urls_decode_filenames_and_admit_only_parquet_suffixes() {
        let path = "/Users/test/a b #数据.PARQUET";
        assert_eq!(local_parquet_path(&url(path)), Some(PathBuf::from(path)));
        assert!(local_parquet_path(&url("/tmp/data.pq")).is_some());
        for ignored in [
            "http://example.com/data.parquet",
            "file://example.com/data.parquet",
            "file:///tmp/data.parquet?x",
            "file:///tmp/data.parquet#x",
            "file:///tmp/data%00.parquet",
            "file:///tmp/data.parquet.txt",
        ] {
            assert!(local_parquet_path(&Url::parse(ignored).unwrap()).is_none());
        }
    }

    #[test]
    fn cold_requests_wait_then_warm_requests_keep_the_assigned_owner() {
        let queue = FinderOpenQueue::default();
        queue.receive(&[url("/tmp/first.parquet")]);
        assert!(!queue.schedule_delivery());
        assert!(
            queue
                .snapshot("main", None)
                .unwrap()
                .next_intent_id
                .is_none()
        );
        queue.mark_ready();
        assert!(queue.schedule_delivery());
        assert!(!queue.schedule_delivery());
        assert!(queue.assign_pending(Some("main")));

        queue.receive(&[url("/tmp/second.parquet")]);
        assert!(queue.schedule_delivery());
        assert!(queue.assign_pending(Some("other")));
        let first_id = queue
            .snapshot("main", None)
            .unwrap()
            .next_intent_id
            .unwrap();
        assert!(
            queue
                .claim::<()>("other", &first_id, || panic!("wrong owner reserved"))
                .is_err()
        );
        assert_eq!(
            queue
                .claim("main", &first_id, || Ok(Some(())))
                .unwrap()
                .unwrap()
                .0,
            Path::new("/tmp/first.parquet")
        );
        assert!(
            queue
                .claim::<()>("main", &first_id, || panic!("duplicate reserved"))
                .is_err()
        );
        assert!(
            queue
                .snapshot("other", None)
                .unwrap()
                .next_intent_id
                .is_some()
        );
        queue.retire_owner("other");
        assert!(
            queue
                .snapshot("other", None)
                .unwrap()
                .next_intent_id
                .is_none()
        );
    }

    #[test]
    fn overflow_is_bounded_and_reported_once_to_the_receiving_owner() {
        let queue = ready_queue();
        let urls = vec![url("/tmp/data.parquet"); MAX_PENDING + 2];
        queue.receive(&urls);
        assert!(queue.assign_pending(Some("main")));
        assert_eq!(queue.snapshot("other", None).unwrap().dropped, 0);
        assert_eq!(queue.snapshot("main", None).unwrap().dropped, 2);
        assert_eq!(queue.snapshot("main", None).unwrap().dropped, 0);

        for _ in 0..MAX_PENDING {
            let id = queue
                .snapshot("main", None)
                .unwrap()
                .next_intent_id
                .unwrap();
            assert!(queue.claim("main", &id, || Ok(Some(()))).unwrap().is_some());
        }
        assert!(
            queue
                .snapshot("main", None)
                .unwrap()
                .next_intent_id
                .is_none()
        );
    }

    #[test]
    fn cancellation_and_finished_ids_cannot_advance_another_intent() {
        let queue = ready_queue();
        queue.receive(&[url("/tmp/first.parquet"), url("/tmp/second.parquet")]);
        assert!(queue.assign_pending(Some("main")));
        let first = queue
            .snapshot("main", None)
            .unwrap()
            .next_intent_id
            .unwrap();
        assert!(
            queue
                .claim("main", &first, || Ok(None::<()>))
                .unwrap()
                .is_none()
        );
        assert_eq!(
            queue
                .snapshot("main", Some("invalid"))
                .unwrap()
                .next_intent_id
                .as_deref(),
            Some(first.as_str())
        );
        let second = queue
            .snapshot("main", Some(&first))
            .unwrap()
            .next_intent_id
            .unwrap();
        assert_ne!(first, second);
        assert_eq!(
            queue
                .snapshot("main", Some(&first))
                .unwrap()
                .next_intent_id
                .as_deref(),
            Some(second.as_str())
        );
        queue.stop();
        queue.receive(&[url("/tmp/late.parquet")]);
        assert!(!queue.schedule_delivery());
        assert!(
            queue
                .snapshot("main", None)
                .unwrap()
                .next_intent_id
                .is_none()
        );
    }
}
