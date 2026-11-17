//! ReadyRead probes use a private assembled catalog and the original Runtime.

use std::os::unix::fs::MetadataExt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use prisena_plugin_iceberg::capture_probe::CaptureProbe;
use prisena_plugin_sdk::session_admission::SessionAdmission;

use super::*;
use crate::plugin_host_tests::plugin_iceberg::document::NEXT;
use crate::plugin_host_tests::plugin_iceberg::document::complete_capture::{
    CompleteSource, assert_failed, full, submit,
};

#[path = "iceberg_ready_read_tests.rs"]
mod ready_reads;
