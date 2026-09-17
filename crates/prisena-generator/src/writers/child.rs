use super::{Context, error};
use crate::{GenerationError, dataset};
use serde_json::json;
use std::{
    fs,
    io::{BufWriter, Read, Write},
    os::fd::RawFd,
    os::unix::process::CommandExt,
    path::Path,
    process::{ChildStdin, ChildStdout, Command, Stdio},
    thread,
    time::Duration,
};

/// The child owns only a newly created output. Cancellation kills and reaps it
/// before the input pump and bounded diagnostics drain, so cleanup cannot race a
/// surviving writer. No shell, JVM discovery, dependency fetch or network runs.
pub(crate) fn write(
    context: &Context<'_>,
    path: &Path,
    launch: impl FnOnce(&Path) -> Command,
) -> Result<u64, GenerationError> {
    let temporary = tempfile::Builder::new()
        .prefix(".writer-")
        .tempdir_in(
            path.parent()
                .ok_or_else(|| error("The output has no parent directory."))?,
        )
        .map_err(error)?;
    let inherited_descriptors = inheritable_descriptors()?;
    let mut command = launch(temporary.path());
    command
        .arg(context.format.as_str())
        .arg(path)
        .arg(context.table.as_str())
        .arg("--protocol=2")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_clear()
        .env("PATH", "/nonexistent")
        .env("LANG", "en_US.UTF-8")
        .env("HOME", temporary.path())
        .env("TMPDIR", temporary.path())
        .current_dir(temporary.path());
    // SAFETY: the closure performs only async-signal-safe fcntl calls and
    // constructs no new descriptor. Stdio is preserved at 0/1/2; every
    // unrelated descriptor observed as inheritable is marked close-on-exec.
    unsafe {
        command.pre_exec(move || close_inherited_descriptors(&inherited_descriptors));
    }
    let mut child = command.spawn().map_err(|_| {
        GenerationError::new(
            "runtimeUnavailable",
            "The bundled generation runtime could not start.",
        )
    })?;
    let input = child
        .stdin
        .take()
        .ok_or_else(|| error("The generator input pipe is unavailable."))?;
    let diagnostics = child
        .stderr
        .take()
        .ok_or_else(|| error("The generator diagnostic pipe is unavailable."))?;
    let progress = child
        .stdout
        .take()
        .ok_or_else(|| error("The generator progress pipe is unavailable."))?;
    let result = thread::scope(|scope| {
        let pump = scope.spawn(move || stream_rows(context, input));
        let progress = scope.spawn(move || read_progress(context, progress));
        let drain = scope.spawn(move || {
            let mut source = diagnostics;
            let mut retained = Vec::new();
            let mut buffer = [0_u8; 4096];
            while let Ok(size) = source.read(&mut buffer) {
                if size == 0 {
                    break;
                }
                let keep = size.min(16_384_usize.saturating_sub(retained.len()));
                retained.extend_from_slice(&buffer[..keep]);
            }
            retained
        });
        let mut canceled = None;
        let status = loop {
            if let Err(reason) = context.checkpoint() {
                canceled = Some(reason);
                let _ = child.kill();
                break child.wait().map_err(error);
            }
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) => thread::sleep(Duration::from_millis(20)),
                Err(reason) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(error(reason));
                }
            }
        };
        let rows = pump
            .join()
            .map_err(|_| error("The generator input worker stopped unexpectedly."))?;
        let diagnostic = drain
            .join()
            .map_err(|_| error("The generator diagnostic worker stopped unexpectedly."))?;
        let reported = progress
            .join()
            .map_err(|_| error("The generator progress worker stopped unexpectedly."))?;
        if let Some(reason) = canceled {
            return Err(reason);
        }
        if !status?.success() {
            return Err(error(format!(
                "The {} writer failed: {}",
                context.format.as_str(),
                String::from_utf8_lossy(&diagnostic)
            )));
        }
        let rows = rows?;
        if reported? != rows {
            return Err(error("The writer did not confirm every generated row."));
        }
        Ok(rows)
    });
    temporary.close().map_err(error)?;
    result
}

fn inheritable_descriptors() -> Result<Vec<RawFd>, GenerationError> {
    let mut descriptors = fs::read_dir("/dev/fd")
        .map_err(error)?
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().to_str()?.parse::<RawFd>().ok())
        .filter(|descriptor| *descriptor > libc::STDERR_FILENO)
        .filter(|descriptor| {
            // SAFETY: F_GETFD only observes the numeric descriptor. A failed
            // lookup means the directory-enumeration descriptor already
            // closed or the entry otherwise ceased to exist.
            let flags = unsafe { libc::fcntl(*descriptor, libc::F_GETFD) };
            flags >= 0 && flags & libc::FD_CLOEXEC == 0
        })
        .collect::<Vec<_>>();
    descriptors.sort_unstable();
    descriptors.dedup();
    Ok(descriptors)
}

fn close_inherited_descriptors(descriptors: &[RawFd]) -> std::io::Result<()> {
    for &descriptor in descriptors {
        // SAFETY: this runs after fork and before exec. F_GETFD/F_SETFD only
        // inspect or update the descriptor table; EBADF is an allowed race
        // with another thread closing an observed descriptor before spawn.
        let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFD) };
        if flags < 0 {
            let failure = std::io::Error::last_os_error();
            if failure.raw_os_error() == Some(libc::EBADF) {
                continue;
            }
            return Err(failure);
        }
        if flags & libc::FD_CLOEXEC == 0
            && unsafe { libc::fcntl(descriptor, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0
        {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

fn stream_rows(context: &Context<'_>, input: ChildStdin) -> Result<u64, GenerationError> {
    let mut input = BufWriter::new(input);
    let header = json!({
        "schema": dataset::columns(context.table),
        "primaryKey": dataset::primary_key(context.table),
        "options": match context.format {
            crate::OutputFormat::Orc => serde_json::to_value(&context.format_options.orc).map_err(error)?,
            crate::OutputFormat::Hudi => serde_json::to_value(&context.format_options.hudi).map_err(error)?,
            _ => return Err(error("The child writer only admits ORC or Hudi options.")),
        },
    });
    serde_json::to_writer(&mut input, &header).map_err(error)?;
    input.write_all(b"\n").map_err(error)?;
    let mut count = 0_u64;
    for row in dataset::rows(context.table, context.scale) {
        if count.is_multiple_of(dataset::BATCH_ROWS as u64) {
            context.checkpoint()?;
            input.flush().map_err(error)?;
        }
        let values: Vec<_> = row.iter().map(dataset::Value::json).collect();
        serde_json::to_writer(&mut input, &values).map_err(error)?;
        input.write_all(b"\n").map_err(error)?;
        count += 1;
    }
    input.flush().map_err(error)?;
    Ok(count)
}

fn read_progress(context: &Context<'_>, mut output: ChildStdout) -> Result<u64, GenerationError> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct ProgressLine {
        rows_written: u64,
    }

    let mut buffer = [0_u8; 1024];
    let mut line = Vec::new();
    let mut count = 0;
    let mut line_valid = true;
    let mut protocol_failed = false;
    loop {
        let length = output.read(&mut buffer).map_err(error)?;
        if length == 0 {
            break;
        }
        for &byte in &buffer[..length] {
            if byte == b'\n' {
                match line_valid.then(|| serde_json::from_slice::<ProgressLine>(&line)) {
                    Some(Ok(progress)) if (count..=6_100_000).contains(&progress.rows_written) => {
                        count = progress.rows_written;
                        context.progress(count);
                    }
                    _ => protocol_failed = true,
                }
                line.clear();
                line_valid = true;
            } else if line.len() < 512 {
                line.push(byte);
            } else {
                line_valid = false;
            }
        }
    }
    if !line.is_empty() || !line_valid || protocol_failed {
        Err(error("The writer emitted invalid progress."))
    } else {
        Ok(count)
    }
}
