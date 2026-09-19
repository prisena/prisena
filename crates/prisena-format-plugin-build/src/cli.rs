use std::ffi::OsString;

use crate::{BuildFailure, BuildFailureCode, BuildProfileV2, BuildRequest};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CliCommandKind {
    Plan,
    Prepare,
    Verify,
    Dev,
    Build,
    HostGraph,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CliInvocation {
    pub command: CliCommandKind,
    pub request: BuildRequest,
    pub passthrough: Vec<OsString>,
}

/// Every retired V1 selection flag fails by name. The fixed plan takes no
/// selection input from arguments, environment or configuration (ADR-0144).
const RETIRED_SELECTION_FLAGS: [&str; 7] = [
    "--select",
    "--function",
    "--all",
    "--host-only",
    "--test-worker",
    "--compatibility-all",
    "--migrated",
];

pub fn parse_arguments<I>(arguments: I) -> Result<CliInvocation, BuildFailure>
where
    I: IntoIterator<Item = OsString>,
{
    let mut arguments = arguments.into_iter();
    let command = arguments
        .next()
        .and_then(|argument| argument.into_string().ok())
        .and_then(|argument| match argument.as_str() {
            "plan" => Some(CliCommandKind::Plan),
            "prepare" => Some(CliCommandKind::Prepare),
            "verify" => Some(CliCommandKind::Verify),
            "dev" => Some(CliCommandKind::Dev),
            "build" => Some(CliCommandKind::Build),
            "host-graph" => Some(CliCommandKind::HostGraph),
            _ => None,
        })
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::InvalidArguments, "command"))?;

    let mut profile_seen = false;
    let mut profile = if command == CliCommandKind::Build {
        BuildProfileV2::Release
    } else {
        BuildProfileV2::Dev
    };
    let arguments = arguments.collect::<Vec<_>>();
    let separator = arguments
        .iter()
        .position(|argument| argument == "--")
        .unwrap_or(arguments.len());
    let passthrough = arguments
        .get(separator.saturating_add(1)..)
        .unwrap_or_default()
        .to_vec();
    let arguments = &arguments[..separator];
    let mut index = 0;
    while index < arguments.len() {
        let flag = arguments[index]
            .to_str()
            .ok_or_else(|| BuildFailure::new(BuildFailureCode::InvalidArguments, "argument"))?;
        let name = flag.split('=').next().unwrap_or(flag);
        if RETIRED_SELECTION_FLAGS.contains(&name) {
            return Err(BuildFailure::new(BuildFailureCode::InvalidArguments, name));
        }
        match flag {
            "--profile" => {
                index += 1;
                let value = arguments
                    .get(index)
                    .and_then(|value| value.to_str())
                    .ok_or_else(|| BuildFailure::new(BuildFailureCode::InvalidArguments, flag))?;
                if profile_seen {
                    return Err(BuildFailure::new(
                        BuildFailureCode::InvalidArguments,
                        "profile-repeated",
                    ));
                }
                profile_seen = true;
                profile = match value {
                    "dev" => BuildProfileV2::Dev,
                    "release" => BuildProfileV2::Release,
                    _ => {
                        return Err(BuildFailure::new(
                            BuildFailureCode::InvalidArguments,
                            "profile",
                        ));
                    }
                };
            }
            _ => {
                return Err(BuildFailure::new(BuildFailureCode::InvalidArguments, flag));
            }
        }
        index += 1;
    }
    if command == CliCommandKind::HostGraph && (profile_seen || !passthrough.is_empty()) {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidArguments,
            "host-graph-arguments",
        ));
    }
    if !passthrough.is_empty() && command != CliCommandKind::Dev {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidArguments,
            "passthrough",
        ));
    }
    Ok(CliInvocation {
        command,
        request: BuildRequest::for_current_platform(profile),
        passthrough,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<CliInvocation, BuildFailure> {
        parse_arguments(arguments.iter().map(OsString::from))
    }

    #[test]
    fn every_command_resolves_the_same_fixed_composition() {
        for command in ["plan", "prepare", "verify", "dev"] {
            let invocation = parse(&[command]).unwrap();
            assert_eq!(invocation.request.profile, BuildProfileV2::Dev);
            assert!(invocation.passthrough.is_empty());
        }
        assert_eq!(
            parse(&["build"]).unwrap().request.profile,
            BuildProfileV2::Release
        );
        assert_eq!(
            parse(&["build", "--profile", "dev"])
                .unwrap()
                .request
                .profile,
            BuildProfileV2::Dev
        );
        assert_eq!(
            parse(&["host-graph"]).unwrap().command,
            CliCommandKind::HostGraph
        );
    }

    #[test]
    fn retired_selection_flags_fail_by_name() {
        for flag in [
            "--select",
            "--function",
            "--all",
            "--host-only",
            "--test-worker",
            "--compatibility-all",
        ] {
            let failure = parse(&["prepare", flag, "parquet"]).unwrap_err();
            assert_eq!(failure.code, BuildFailureCode::InvalidArguments);
            assert_eq!(failure.subject, flag);
        }
        assert_eq!(
            parse(&["prepare", "--select=parquet"]).unwrap_err().subject,
            "--select"
        );
        assert_eq!(
            parse(&["prepare", "--flavor", "x"]).unwrap_err().subject,
            "--flavor"
        );
        assert_eq!(parse(&["ship"]).unwrap_err().subject, "command");
    }

    #[test]
    fn profile_is_the_only_option_and_only_dev_takes_runner_arguments() {
        assert_eq!(
            parse(&["prepare", "--profile", "dev", "--profile", "release"])
                .unwrap_err()
                .subject,
            "profile-repeated"
        );
        assert_eq!(
            parse(&["prepare", "--profile", "fast"])
                .unwrap_err()
                .subject,
            "profile"
        );
        let dev = parse(&["dev", "--", "--debug"]).unwrap();
        assert_eq!(dev.passthrough, [OsString::from("--debug")]);
        assert_eq!(
            parse(&["build", "--", "--debug"]).unwrap_err().subject,
            "passthrough"
        );
        assert_eq!(
            parse(&["host-graph", "--profile", "dev"])
                .unwrap_err()
                .subject,
            "host-graph-arguments"
        );
    }
}
