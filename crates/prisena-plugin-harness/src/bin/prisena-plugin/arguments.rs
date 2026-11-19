use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use prisena_format_plugin_contract::{grpc::MAX_INLINE_PRIVATE_REQUEST_BYTES, valid_plugin_id};
use prisena_model::{document::DocumentRowsRequestV1, query_result::MAX_SQL_CHARS};
use serde_json::Value;

pub const USAGE: &str = "\
Usage: prisena-plugin open <path> [--plugin <id>] [--metadata <file>]
       [--request <json>] [--page <function> <json>]
       [--rows <function> <json> <offset> <limit>] [--sql <statement>]
       [--worker <binary>] [--developer-detail] [--inherit-stderr]
       [--timeout-ms <ms>] [--json] [--timeline]

Page, rows and SQL steps execute in argument order on one Session.
A function can be its declared Function ID or its versioned operation key.
Supply an empty JSON object for a request with no fields.
The default timeout is 60000 ms. The default Worker is beside this executable.";

const MAX_STEPS: usize = 16;

#[derive(Debug)]
pub struct Arguments {
    pub path: PathBuf,
    pub metadata: Option<PathBuf>,
    pub plugin: Option<String>,
    pub worker: Option<PathBuf>,
    pub request: Value,
    pub steps: Vec<Action>,
    pub timeout: Duration,
    pub developer_detail: bool,
    pub inherit_stderr: bool,
    pub json: bool,
    pub timeline: bool,
}

#[derive(Debug)]
pub enum Action {
    Page(String, Value),
    Rows(String, DocumentRowsRequestV1),
    Sql(String),
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Arguments, String> {
    let mut args = args.into_iter();
    if args.next().as_deref() != Some("open".as_ref()) {
        return Err("expected open <path>".into());
    }
    let source_path = path(&mut args, "source path")?;
    let mut options = Arguments {
        path: source_path,
        metadata: None,
        plugin: None,
        worker: None,
        request: Value::Object(Default::default()),
        steps: Vec::new(),
        timeout: Duration::from_secs(60),
        developer_detail: false,
        inherit_stderr: false,
        json: false,
        timeline: false,
    };
    let mut request_set = false;
    let mut timeout_set = false;
    while let Some(flag) = args.next() {
        match flag.to_str() {
            Some("--metadata") if options.metadata.is_none() => {
                options.metadata = Some(path(&mut args, "metadata file")?);
            }
            Some("--worker") if options.worker.is_none() => {
                options.worker = Some(path(&mut args, "Worker binary")?);
            }
            Some("--plugin") if options.plugin.is_none() => {
                let id = text(&mut args, "plugin ID")?;
                if !valid_plugin_id(&id) {
                    return Err("invalid plugin ID".into());
                }
                options.plugin = Some(id);
            }
            Some("--request") if !request_set => {
                options.request = request(&mut args)?;
                request_set = true;
            }
            Some("--timeout-ms") if !timeout_set => {
                let milliseconds = count(&mut args, "timeout")?;
                if milliseconds == 0 {
                    return Err("timeout must be positive".into());
                }
                options.timeout = Duration::from_millis(milliseconds);
                timeout_set = true;
            }
            Some("--developer-detail") if !options.developer_detail => {
                options.developer_detail = true;
            }
            Some("--inherit-stderr") if !options.inherit_stderr => options.inherit_stderr = true,
            Some("--json") if !options.json => options.json = true,
            Some("--timeline") if !options.timeline => options.timeline = true,
            Some("--page" | "--rows" | "--sql") => {
                if options.steps.len() == MAX_STEPS {
                    return Err(format!("at most {MAX_STEPS} Session steps are allowed"));
                }
                options.steps.push(action(&flag, &mut args)?);
            }
            _ => return Err("unknown or repeated option".into()),
        }
    }
    Ok(options)
}

fn action(flag: &OsString, args: &mut impl Iterator<Item = OsString>) -> Result<Action, String> {
    if flag == "--sql" {
        let sql = text(args, "SQL statement")?;
        if sql.trim().is_empty() || sql.chars().count() > MAX_SQL_CHARS {
            return Err("SQL statement is empty or exceeds its bound".into());
        }
        return Ok(Action::Sql(sql));
    }
    let function = text(args, "Function ID or operation key")?;
    if function.len() > 128 || !function.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("invalid operation selector".into());
    }
    let request = request(args)?;
    if flag == "--page" {
        return Ok(Action::Page(function, request));
    }
    let window = DocumentRowsRequestV1 {
        request,
        offset: count(args, "row offset")?,
        limit: count(args, "row limit")?,
    };
    window.validate().map_err(|error| error.to_string())?;
    Ok(Action::Rows(function, window))
}

fn request(args: &mut impl Iterator<Item = OsString>) -> Result<Value, String> {
    let encoded = text(args, "JSON request")?;
    if encoded.len() > MAX_INLINE_PRIVATE_REQUEST_BYTES {
        return Err("JSON request exceeds the inline private request bound".into());
    }
    let value: Value =
        serde_json::from_str(&encoded).map_err(|error| format!("invalid JSON request: {error}"))?;
    if !value.is_object() {
        return Err("private request must be a JSON object".into());
    }
    Ok(value)
}

fn take(args: &mut impl Iterator<Item = OsString>, label: &str) -> Result<OsString, String> {
    args.next()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("missing {label}"))
}

fn path(args: &mut impl Iterator<Item = OsString>, label: &str) -> Result<PathBuf, String> {
    take(args, label).map(PathBuf::from)
}

fn text(args: &mut impl Iterator<Item = OsString>, label: &str) -> Result<String, String> {
    take(args, label)?
        .into_string()
        .map_err(|_| format!("{label} must be UTF-8"))
}

fn count(args: &mut impl Iterator<Item = OsString>, label: &str) -> Result<u64, String> {
    let value = text(args, label)?;
    if !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("{label} must be an unsigned integer"));
    }
    value.parse().map_err(|_| format!("{label} is too large"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(args: &[&str]) -> Result<Arguments, String> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn keeps_private_page_and_window_requests_in_order() {
        let parsed = arguments(&[
            "open",
            "my data",
            "--plugin",
            "parquet",
            "--page",
            "parquet.row-groups",
            r#"{"offset":20}"#,
            "--rows",
            "parquet.preview.v1",
            r#"{"scope":{"kind":"file"}}"#,
            "5",
            "3",
            "--sql",
            "SELECT 1",
            "--json",
        ])
        .unwrap();
        assert_eq!(parsed.path, PathBuf::from("my data"));
        assert_eq!(parsed.plugin.as_deref(), Some("parquet"));
        assert!(parsed.json);
        assert!(matches!(&parsed.steps[0], Action::Page(_, request) if request["offset"] == 20));
        assert!(
            matches!(&parsed.steps[1], Action::Rows(_, window) if window.offset == 5 && window.limit == 3)
        );
        assert!(matches!(&parsed.steps[2], Action::Sql(sql) if sql == "SELECT 1"));
    }

    #[test]
    fn inherits_stderr_only_when_explicitly_requested() {
        assert!(!arguments(&["open", "x"]).unwrap().inherit_stderr);
        assert!(
            arguments(&["open", "x", "--inherit-stderr"])
                .unwrap()
                .inherit_stderr
        );
        assert!(arguments(&["open", "x", "--inherit-stderr", "--inherit-stderr"]).is_err());
    }

    #[test]
    fn refuses_invalid_windows_and_requests() {
        for (body, offset, limit) in [
            ("[]", "0", "1"),
            ("{", "0", "1"),
            ("{}", "-1", "3"),
            ("{}", "9007199254740992", "1"),
            ("{}", "0", "0"),
            ("{}", "0", "1000"),
        ] {
            assert!(
                arguments(&[
                    "open",
                    "x",
                    "--rows",
                    "parquet.preview",
                    body,
                    offset,
                    limit
                ])
                .is_err()
            );
        }
        assert!(arguments(&["open", "x", "--timeout-ms", "0"]).is_err());
        assert!(arguments(&["open", "x", "--plugin", "Parquet"]).is_err());
        assert!(arguments(&["open", "x", "--page", "parquet.schema"]).is_err());
        assert!(arguments(&["open", "x", "--json", "--json"]).is_err());
        assert!(arguments(&["open", "x", "--timeline", "--timeline"]).is_err());
        assert!(arguments(&["open", "x", "--timeline"]).unwrap().timeline);
    }
}
