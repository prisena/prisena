//! One process-frozen path selection. Protocol opt-in is narrower than the
//! default Local/S3 Browser and is never chosen by renderer input.
use std::ffi::OsStr;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Path {
    Legacy,
    Default,
    OptIn,
}

impl Path {
    fn select(browser: Option<&OsStr>, legacy_present: bool) -> Self {
        if legacy_present || browser == Some(OsStr::new("0")) {
            Self::Legacy
        } else if browser == Some(OsStr::new("1")) {
            Self::OptIn
        } else {
            Self::Default
        }
    }

    fn enabled(self) -> bool {
        self != Self::Legacy
    }

    fn opt_in_enabled(self) -> bool {
        self == Self::OptIn
    }
}

fn selected() -> Path {
    static PATH: OnceLock<Path> = OnceLock::new();
    *PATH.get_or_init(|| {
        Path::select(
            std::env::var_os("PRISENA_STORAGE_BROWSER").as_deref(),
            std::env::var_os("PRISENA_STORAGE_BROWSER_LEGACY").is_some(),
        )
    })
}

/// The default Local/S3 path. Native freezes selection at first startup use;
/// the renderer can read it but cannot choose it.
pub fn enabled() -> bool {
    selected().enabled()
}

/// Existing HDFS/SFTP/FTPS entry points retain their explicit process opt-in.
/// Enabling the default Local/S3 Browser does not admit another protocol.
pub fn opt_in_enabled() -> bool {
    selected().opt_in_enabled()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_browser_does_not_admit_opt_in_protocols() {
        for value in [None, Some(OsStr::new("")), Some(OsStr::new("invalid"))] {
            let path = Path::select(value, false);
            assert_eq!(path, Path::Default);
            assert!(path.enabled());
            assert!(!path.opt_in_enabled());
        }
    }

    #[test]
    fn explicit_one_preserves_the_existing_protocol_opt_in() {
        let path = Path::select(Some(OsStr::new("1")), false);
        assert_eq!(path, Path::OptIn);
        assert!(path.enabled());
        assert!(path.opt_in_enabled());
    }

    #[test]
    fn explicit_zero_and_legacy_presence_refuse_both_modes() {
        for (value, legacy) in [
            (Some(OsStr::new("0")), false),
            (None, true),
            (Some(OsStr::new("0")), true),
            (Some(OsStr::new("1")), true),
            (Some(OsStr::new("invalid")), true),
        ] {
            let path = Path::select(value, legacy);
            assert_eq!(path, Path::Legacy);
            assert!(!path.enabled());
            assert!(!path.opt_in_enabled());
        }
    }
}
