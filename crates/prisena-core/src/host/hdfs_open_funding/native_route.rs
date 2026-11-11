//! One actual Task's route copy, paid before construction. This removes the
//! redundant ProviderOperation/tuple-key copies from the selected native path.
//! It does not qualify cold registration, later record clones or std map nodes.
use super::*;
use crate::hdfs_account::reading::OriginalReaderHostTask;
use std::{alloc::Layout, ops::Deref};

struct ClonePlan<'a> {
    source: &'a RoutedOperation,
    backings: [Option<Layout>; 7],
}
impl<'a> ClonePlan<'a> {
    fn for_open(route: &'a RoutedOperation) -> Result<Self, SelectedHostError> {
        // The Reader path is a remote Open. Local-file lease and Query-owned
        // schemas have separate source contracts and cannot enter this copier.
        if route.declaration.class != OperationClassV1::Open
            || route.declaration.query.is_some()
            || route.declaration.local_file_read_lease.is_some()
            || route.declaration.opened_target_kind.is_none()
        {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        }
        let mut backings = [None; 7];
        for (index, value) in [
            route.worker.worker_group_id.as_str(),
            route.worker.entry_reference.as_str(),
            route.worker.epoch_reference.as_str(),
            route.declaration.operation_key.as_str(),
            route.declaration.function_id.as_str(),
            route
                .declaration
                .opened_target_kind
                .as_ref()
                .expect("checked Open target")
                .as_str(),
        ]
        .into_iter()
        .enumerate()
        {
            if !value.is_empty() {
                backings[index] = Some(
                    Layout::array::<u8>(value.len())
                        .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?,
                );
            }
        }
        if !route.declaration.required_authority.is_empty() {
            backings[6] = Some(
                Layout::array::<prisena_format_plugin_contract::OperationAuthorityKindV1>(
                    route.declaration.required_authority.len(),
                )
                .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?,
            );
        }
        Ok(Self {
            source: route,
            backings,
        })
    }
    fn bytes(&self) -> Result<usize, SelectedHostError> {
        self.backings
            .iter()
            .flatten()
            .try_fold(Layout::new::<NativeOwnedRoute>().size(), |total, layout| {
                total.checked_add(layout.size())
            })
            .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))
    }
    fn construct(&self) -> Result<RoutedOperation, SelectedHostError> {
        // Exhaustive real-source destructuring catches new owning fields.
        let RoutedOperation {
            worker,
            declaration,
            connection,
        } = self.source;
        let WorkerPresentationBinding {
            worker_group_id,
            entry_reference,
            epoch_reference,
        } = worker;
        let OperationDeclarationV1 {
            operation_key,
            function_id,
            class,
            max_request_bytes,
            max_response_bytes,
            cancellable,
            requires_execution_permit,
            required_authority,
            local_file_read_lease: _,
            opened_target_kind,
            query: _,
        } = declaration;
        let target = opened_target_kind
            .as_ref()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidCatalog))?;
        // These source-visible constructors have exact len-sized String/Vec
        // requests. The Cow target is deliberately rebuilt as one paid String,
        // so a hidden borrowed/owned representation is never guessed.
        Ok(RoutedOperation {
            worker: WorkerPresentationBinding {
                worker_group_id: worker_group_id.to_owned(),
                entry_reference: entry_reference.to_owned(),
                epoch_reference: epoch_reference.to_owned(),
            },
            declaration: OperationDeclarationV1 {
                operation_key: operation_key.to_owned(),
                function_id: function_id.to_owned(),
                class: *class,
                max_request_bytes: *max_request_bytes,
                max_response_bytes: *max_response_bytes,
                cancellable: *cancellable,
                requires_execution_permit: *requires_execution_permit,
                required_authority: required_authority.to_vec(),
                local_file_read_lease: None,
                opened_target_kind: Some(
                    InspectionTargetKindV1::new(target.as_str().to_owned())
                        .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidCatalog))?,
                ),
                query: None,
            },
            connection: Arc::clone(connection),
        })
    }
}
/// Stack-owned source copy. No Clone/export of its loan exists. Any later deep
/// record copy requires its own exact source invoice; this owner does not pay it.
pub(super) struct NativeOwnedRoute {
    route: Option<RoutedOperation>,
    payment: Option<Permit>,
    task: Option<OriginalReaderHostTask>,
}
impl Deref for NativeOwnedRoute {
    type Target = RoutedOperation;
    fn deref(&self) -> &RoutedOperation {
        self.route.as_ref().expect("one paid native route")
    }
}
impl Drop for NativeOwnedRoute {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(task) = &self.task {
                #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
                task.poison_reader_test_native();
                #[cfg(not(all(feature = "hdfs-reader-test-barriers", target_os = "macos")))]
                task.original().close_admission();
            }
            std::mem::forget(self.route.take());
            std::mem::forget(self.payment.take());
            std::mem::forget(self.task.take());
            return;
        }
        // Every String/Vec (including target Cow) frees before original credit.
        // The shared ordinary connection's persistent invoice is independent.
        drop(self.route.take());
        drop(self.payment.take());
        drop(self.task.take());
    }
}
impl FormatWorkerRegistry {
    fn borrow_native_open_route<'a>(
        state: &'a WorkerRegistryState,
        selection: &ValidatedOperationSelection,
    ) -> Result<&'a RoutedOperation, SelectedHostError> {
        // Borrow the actual existing keys; no owned lookup tuple is created.
        let route = state
            .operations
            .iter()
            .find(|((group, operation), _)| {
                group == selection.worker_group_id() && operation == selection.operation_key()
            })
            .map(|(_, route)| route)
            .ok_or_else(|| funding_error(SelectedHostErrorCode::UnknownOperation))?;
        if route.worker.worker_group_id != selection.worker_group_id()
            || route.worker.entry_reference != selection.entry_reference()
            || route.declaration.operation_key != selection.operation_key()
            || route.declaration.function_id != selection.function_id()
            || route.declaration.class != selection.class()
            || route.declaration.local_file_read_lease.as_ref() != selection.local_file_read_lease()
        {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        if !route.connection.is_live() {
            return Err(funding_error(SelectedHostErrorCode::WorkerEpochFailed));
        }
        ensure_worker_policy(state, route)?;
        Ok(route)
    }

    /// Revalidate the same already-paid route against the live registration
    /// before Source import, without building another owned key or route.
    pub(super) fn validate_current_native_open_route(
        &self,
        selection: &ValidatedOperationSelection,
        paid: &NativeOwnedRoute,
    ) -> Result<(), SelectedHostError> {
        let state = lock(&self.state)?;
        let current = Self::borrow_native_open_route(&state, selection)?;
        if !same_worker_epoch(current, paid) || current.declaration != paid.declaration {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        Ok(())
    }

    pub(super) fn native_route_provider_open(
        &self,
        selection: &ValidatedOperationSelection,
        task: &OriginalReaderHostTask,
    ) -> Result<NativeOwnedRoute, SelectedHostError> {
        task.checkpoint()
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
        let quote_work = task
            .original()
            .reserve_owned(Layout::new::<ClonePlan<'_>>().size())
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let state = lock(&self.state)?;
        let route = Self::borrow_native_open_route(&state, selection)?;
        let owner = {
            let quote = ClonePlan::for_open(route)?;
            let payment = task
                .original()
                .reserve_owned(quote.bytes()?)
                .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
            let mut owner = NativeOwnedRoute {
                route: None,
                payment: Some(payment),
                task: Some(task.retain()),
            };
            owner.route = Some(quote.construct()?);
            owner
        };
        // The actual borrowed quote ends lexically before its registry guard
        // and its separately paid working span; no drop(non-Drop) workaround.
        drop(state);
        drop(quote_work);
        Ok(owner)
    }
}

/// Exact dynamic backing of one admitted native Open route copy. The caller
/// separately pays its containing native record/work span.
pub(super) fn deep_copy_bytes(route: &RoutedOperation) -> Result<usize, SelectedHostError> {
    ClonePlan::for_open(route)?
        .backings
        .iter()
        .flatten()
        .try_fold(0usize, |total, layout| total.checked_add(layout.size()))
        .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))
}

pub(super) fn copy_route(route: &RoutedOperation) -> Result<RoutedOperation, SelectedHostError> {
    ClonePlan::for_open(route)?.construct()
}

pub(super) fn deep_copy_work_layout() -> Layout {
    Layout::new::<ClonePlan<'static>>()
}
