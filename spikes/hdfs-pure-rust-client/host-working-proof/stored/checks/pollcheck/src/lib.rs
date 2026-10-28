//! Compile-only monomorphization; this library is never executed.
#![forbid(unsafe_code)]

use prisena_core::connection_registry::hdfs_access::HdfsCheckOperation;
use std::future::Future;
use std::task::Context;

fn concrete_poll(operation: &mut HdfsCheckOperation, context: &mut Context<'_>) {
    let mut future = std::pin::pin!(operation.run());
    let outcome = Future::poll(future.as_mut(), context);
    drop(outcome);
}

#[used]
static FORCE_CONCRETE_POLL_CODEGEN: fn(&mut HdfsCheckOperation, &mut Context<'_>) = concrete_poll;
