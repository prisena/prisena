use std::ffi::OsString;

use prisena_format_plugin_contract::CoarseBuildGroupKind;

use crate::{
    BuildFailure, BuildFailureCode, BuildProfileV1, BuildRequest, BuildSelection,
    RequestedFormatSelection,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CliCommandKind {
    Plan,
    Prepare,
    Verify,
    Dev,
    Build,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CliInvocation {
    pub command: CliCommandKind,
    pub request: BuildRequest,
    pub passthrough: Vec<OsString>,
}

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
            _ => None,
        })
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::InvalidArguments, "command"))?;

    let mut formats = Vec::new();
    let mut functions = Vec::new();
    let mut exclusive = None;
    let mut profile_seen = false;
    let mut profile = if command == CliCommandKind::Build {
        BuildProfileV1::Release
    } else {
        BuildProfileV1::Dev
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
        match flag {
            "--select" | "--function" | "--profile" => {
                index += 1;
                let value = arguments
                    .get(index)
                    .and_then(|value| value.to_str())
                    .ok_or_else(|| BuildFailure::new(BuildFailureCode::InvalidArguments, flag))?;
                match flag {
                    "--select" => formats.push(parse_format_selection(value)?),
                    "--function" => functions.push(value.to_owned()),
                    "--profile" => {
                        if profile_seen {
                            return Err(BuildFailure::new(
                                BuildFailureCode::DuplicateSelection,
                                "profile",
                            ));
                        }
                        profile_seen = true;
                        profile = match value {
                            "dev" => BuildProfileV1::Dev,
                            "release" => BuildProfileV1::Release,
                            _ => {
                                return Err(BuildFailure::new(
                                    BuildFailureCode::InvalidArguments,
                                    "profile",
                                ));
                            }
                        };
                    }
                    _ => unreachable!(),
                }
            }
            "--host-only" => set_exclusive(&mut exclusive, BuildSelection::HostOnly)?,
            "--test-worker" => set_exclusive(&mut exclusive, BuildSelection::TestWorker)?,
            "--all" => set_exclusive(&mut exclusive, BuildSelection::AllMigrated)?,
            "--compatibility-all" => {
                set_exclusive(&mut exclusive, BuildSelection::CompatibilityAll)?
            }
            _ => {
                return Err(BuildFailure::new(BuildFailureCode::InvalidArguments, flag));
            }
        }
        index += 1;
    }

    if exclusive.is_some() && !formats.is_empty() {
        return Err(BuildFailure::new(
            BuildFailureCode::ConflictingSelection,
            "selection-mode",
        ));
    }
    let selection = if let Some(selection) = exclusive {
        selection
    } else if !formats.is_empty() {
        BuildSelection::Formats(formats)
    } else if command == CliCommandKind::Dev {
        BuildSelection::Formats(vec![RequestedFormatSelection {
            format_id: "parquet".into(),
            groups: vec![CoarseBuildGroupKind::Inspect, CoarseBuildGroupKind::Query],
        }])
    } else {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidArguments,
            "selection-required",
        ));
    };
    if !functions.is_empty()
        && matches!(
            selection,
            BuildSelection::HostOnly | BuildSelection::CompatibilityAll
        )
    {
        return Err(BuildFailure::new(
            BuildFailureCode::ConflictingSelection,
            "functions",
        ));
    }
    if !passthrough.is_empty() && !matches!(command, CliCommandKind::Dev | CliCommandKind::Build) {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidArguments,
            "passthrough",
        ));
    }
    Ok(CliInvocation {
        command,
        request: BuildRequest::for_current_platform(selection, functions, profile),
        passthrough,
    })
}

fn set_exclusive(
    selection: &mut Option<BuildSelection>,
    value: BuildSelection,
) -> Result<(), BuildFailure> {
    if selection.is_some() {
        Err(BuildFailure::new(
            BuildFailureCode::ConflictingSelection,
            "selection-mode",
        ))
    } else {
        *selection = Some(value);
        Ok(())
    }
}

fn parse_format_selection(value: &str) -> Result<RequestedFormatSelection, BuildFailure> {
    let mut split = value.split(':');
    let format_id = split.next().unwrap_or_default();
    let groups = split.next();
    if split.next().is_some()
        || format_id.is_empty()
        || !format_id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidArguments,
            "select",
        ));
    }
    let groups = match groups {
        None => vec![CoarseBuildGroupKind::Inspect, CoarseBuildGroupKind::Query],
        Some(groups) if !groups.is_empty() => groups
            .split(',')
            .map(|group| match group {
                "inspect" => Ok(CoarseBuildGroupKind::Inspect),
                "query" => Ok(CoarseBuildGroupKind::Query),
                "generate" => Ok(CoarseBuildGroupKind::Generate),
                _ => Err(BuildFailure::new(BuildFailureCode::UnknownGroup, group)),
            })
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => {
            return Err(BuildFailure::new(
                BuildFailureCode::InvalidArguments,
                "select-groups",
            ));
        }
    };
    Ok(RequestedFormatSelection {
        format_id: format_id.into(),
        groups,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<CliInvocation, BuildFailure> {
        parse_arguments(arguments.iter().map(OsString::from))
    }

    #[test]
    fn development_defaults_only_to_parquet_inspect_and_query() {
        let invocation = parse(&["dev"]).unwrap();
        let BuildSelection::Formats(formats) = invocation.request.selection else {
            panic!("development default did not select one format");
        };
        assert_eq!(formats.len(), 1);
        assert_eq!(formats[0].format_id, "parquet");
        assert_eq!(
            formats[0].groups,
            [CoarseBuildGroupKind::Inspect, CoarseBuildGroupKind::Query]
        );
    }

    #[test]
    fn artifact_commands_require_an_explicit_selection() {
        for command in ["plan", "prepare", "verify", "build"] {
            assert_eq!(
                parse(&[command]).unwrap_err().code,
                BuildFailureCode::InvalidArguments
            );
        }
    }

    #[test]
    fn parses_repeatable_groups_and_rejects_ambient_or_conflicting_input() {
        let invocation = parse(&[
            "prepare",
            "--select",
            "csv:generate",
            "--select",
            "parquet:inspect,query",
            "--profile",
            "release",
        ])
        .unwrap();
        assert!(matches!(
            invocation.request.selection,
            BuildSelection::Formats(ref formats) if formats.len() == 2
        ));
        assert_eq!(invocation.request.profile, BuildProfileV1::Release);
        assert_eq!(
            parse(&["prepare", "--host-only", "--select", "csv"])
                .unwrap_err()
                .code,
            BuildFailureCode::ConflictingSelection
        );
        assert_eq!(
            parse(&["prepare", "--select", "CSV"]).unwrap_err().code,
            BuildFailureCode::InvalidArguments
        );
        assert_eq!(
            parse(&[
                "prepare",
                "--host-only",
                "--profile",
                "dev",
                "--profile",
                "release",
            ])
            .unwrap_err()
            .code,
            BuildFailureCode::DuplicateSelection
        );
        assert_eq!(
            parse(&["prepare", "--select", "csv:inspect,inspect",])
                .unwrap()
                .request
                .selection,
            BuildSelection::Formats(vec![RequestedFormatSelection {
                format_id: "csv".into(),
                groups: vec![CoarseBuildGroupKind::Inspect, CoarseBuildGroupKind::Inspect],
            }])
        );
    }

    #[test]
    fn only_dev_and_build_accept_literal_runner_arguments() {
        let invocation = parse(&[
            "build",
            "--compatibility-all",
            "--",
            "--debug",
            "--no-bundle",
        ])
        .unwrap();
        assert_eq!(
            invocation.passthrough,
            [OsString::from("--debug"), OsString::from("--no-bundle")]
        );
        assert_eq!(
            parse(&["prepare", "--host-only", "--", "--debug"])
                .unwrap_err()
                .code,
            BuildFailureCode::InvalidArguments
        );
    }
}
