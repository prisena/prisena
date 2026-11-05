//! The Browser is the application path. Only optional protocols retain a
//! process-frozen opt-in; renderer input never selects it.
use std::ffi::OsStr;
use std::sync::OnceLock;

fn select_protocol_opt_in(browser: Option<&OsStr>, legacy_present: bool) -> bool {
    // Retain the old marker as a negative protocol-admission guard. Removing
    // the legacy Explorer must not silently enable HDFS/SFTP/FTPS for a
    // process that previously requested the legacy path alongside `=1`.
    !legacy_present && browser == Some(OsStr::new("1"))
}

/// Existing HDFS/SFTP/FTPS entry points retain their explicit process opt-in.
/// Local/S3 availability grants no authority to another protocol.
pub fn opt_in_enabled() -> bool {
    static OPT_IN: OnceLock<bool> = OnceLock::new();
    *OPT_IN.get_or_init(|| {
        select_protocol_opt_in(
            std::env::var_os("PRISENA_STORAGE_BROWSER").as_deref(),
            std::env::var_os("PRISENA_STORAGE_BROWSER_LEGACY").is_some(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_one_without_a_legacy_marker_enables_protocols() {
        assert!(select_protocol_opt_in(Some(OsStr::new("1")), false));
        for value in [
            None,
            Some(OsStr::new("")),
            Some(OsStr::new("0")),
            Some(OsStr::new("invalid")),
        ] {
            assert!(!select_protocol_opt_in(value, false));
        }
    }

    #[test]
    fn legacy_marker_retains_negative_protocol_admission() {
        for value in [
            None,
            Some(OsStr::new("0")),
            Some(OsStr::new("1")),
            Some(OsStr::new("invalid")),
        ] {
            assert!(!select_protocol_opt_in(value, true));
        }
    }
}
