use prisena_core::Workbench;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tauri::{EventId, Listener, Runtime, WebviewWindow};

use crate::SelectedHostState;

/// The Window and Workbench that own a native Connections sheet.
pub(super) struct ConnectionWindow<R: Runtime> {
    window: WebviewWindow<R>,
    host: SelectedHostState,
    workbench: Arc<Workbench>,
    destroyed: Arc<AtomicBool>,
    listener: EventId,
}

impl<R: Runtime> ConnectionWindow<R> {
    pub(super) fn new(window: WebviewWindow<R>, host: &SelectedHostState) -> Result<Self, String> {
        let workbench = host.source_workbench(&window)?;
        let destroyed = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&destroyed);
        let listener = window.listen("tauri://destroyed", move |_| {
            flag.store(true, Ordering::Release)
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
        !self.destroyed.load(Ordering::Acquire)
            && self
                .host
                .source_workbench(&self.window)
                .is_ok_and(|current| Arc::ptr_eq(&current, &self.workbench))
    }
}

impl<R: Runtime> Drop for ConnectionWindow<R> {
    fn drop(&mut self) {
        self.window.unlisten(self.listener);
    }
}
