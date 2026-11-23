use prisena_core::Workbench;
use std::sync::Arc;
use tauri::{EventId, Listener, Runtime, WebviewWindow};
use tokio::sync::watch;

use crate::SelectedHostState;

/// The Window and Workbench that own a native Connections sheet.
pub(super) struct ConnectionWindow<R: Runtime> {
    window: WebviewWindow<R>,
    host: SelectedHostState,
    workbench: Arc<Workbench>,
    destroyed: watch::Receiver<bool>,
    listener: EventId,
}

impl<R: Runtime> ConnectionWindow<R> {
    pub(super) fn new(window: WebviewWindow<R>, host: &SelectedHostState) -> Result<Self, String> {
        let workbench = host.source_workbench(&window)?;
        let (closed, destroyed) = watch::channel(false);
        let listener = window.listen("tauri://destroyed", move |_| {
            closed.send_replace(true);
        });
        Ok(Self {
            window,
            host: host.clone(),
            workbench,
            destroyed,
            listener,
        })
    }

    pub(super) fn window(&self) -> &WebviewWindow<R> {
        &self.window
    }

    pub(super) fn is_live(&self) -> bool {
        !*self.destroyed.borrow()
            && self
                .host
                .source_workbench(&self.window)
                .is_ok_and(|current| Arc::ptr_eq(&current, &self.workbench))
    }

    pub(super) async fn closed(&self) {
        let mut destroyed = self.destroyed.clone();
        let _ = destroyed.wait_for(|value| *value).await;
    }
}

impl<R: Runtime> Drop for ConnectionWindow<R> {
    fn drop(&mut self) {
        self.window.unlisten(self.listener);
    }
}
