//! Preserve the shared Worker identity of the supervised COW and MOR gates.
use super::*;
use std::os::unix::fs::PermissionsExt;

#[path = "hudi_cow_spawned_tests.rs"]
mod spawned_cow;
