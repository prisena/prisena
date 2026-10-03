//! Parquet and Arrow decoders assert some facts of the bytes they read
//! instead of returning an error: that a bit width fits its value type, that
//! an embedded Arrow schema names only known types. A malformed file can so
//! panic them. Every entry point that decodes source bytes runs under one of
//! these, and such a file fails that one read with a message instead.

use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};

use futures::FutureExt;

use crate::CommandResult;

fn broken(read: &str) -> String {
    format!("The {read} failed: the file's bytes break an invariant of the Parquet decoder")
}

pub(crate) fn contained<T>(
    read: &str,
    decode: impl FnOnce() -> CommandResult<T>,
) -> CommandResult<T> {
    catch_unwind(AssertUnwindSafe(decode)).unwrap_or_else(|_| Err(broken(read)))
}

pub(crate) async fn contained_async<T>(
    read: &str,
    decode: impl Future<Output = CommandResult<T>>,
) -> CommandResult<T> {
    AssertUnwindSafe(decode)
        .catch_unwind()
        .await
        .unwrap_or_else(|_| Err(broken(read)))
}
