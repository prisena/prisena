//! Compile the selected native acquisition future without polling it or doing IO.

use super::*;
use std::future::Future;
use std::pin::Pin;

type BoxedCheck<'a> = Pin<Box<dyn Future<Output = Result<HdfsCheckResult>> + 'a>>;

fn erase_check(operation: &mut HdfsCheckOperation) -> BoxedCheck<'_> {
    Box::pin(operation.run())
}

/// Force the native AcquisitionIo<KdcIo> monomorphization so the provider's
/// 8 KiB run-layout gate is checked. Keeping a function pointer forces its poll
/// vtable to be generated; the function is never invoked and allocates nothing.
#[test]
fn hdfs_native_acquisition_future_instantiates_the_layout_gate() {
    let pointer: fn(&mut HdfsCheckOperation) -> BoxedCheck<'_> = erase_check;
    std::hint::black_box(pointer);
}
