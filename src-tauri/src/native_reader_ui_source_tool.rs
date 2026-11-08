//! Readonly source quantities on the actual App binary, before run(). This
//! avoids examples' dev-dependency feature unification. It grants no authority.
pub fn run_native_reader_ui_source_tool_if_requested() -> bool {
    let Some(verify) = source_mode(std::env::args_os().skip(1)) else {
        return false;
    };
    if let Err(message) = run(verify) {
        eprintln!("native App/Wry source quantities: {message}");
        std::process::exit(2);
    }
    true
}

#[cfg(target_os = "macos")]
fn run(verify: bool) -> Result<(), &'static str> {
    use prisena_format_plugin_host::contract::{
        BUILD_ID, WorkerDescriptionV1, native_source_layouts,
    };
    use serde_json::json;
    use std::io::{self, Read};
    if verify {
        if !crate::native_reader_ui_source_quantities_match() {
            return Err("actual App/Wry quantities differ from the independently compiled table");
        }
        println!(
            "{}",
            json!({
                "schemaVersion":"prisena-production-app-ui-source-quantities-v1",
                "marker":"ACTUAL_PRODUCTION_APP_UI_SOURCE_QUANTITIES_MATCHED",
                "buildId":BUILD_ID,
                "sourceDataSha256":native_source_layouts::SOURCE_DATA_SHA256,
                "sourceTestBarriers":cfg!(feature="hdfs-reader-test-barriers"),
                "authority":"quantities only; no App/window/credential/account/Source startup or native acceptance"
            })
        );
        return Ok(());
    }
    let mut input = String::new();
    io::stdin()
        .take(4 * 1024 * 1024 + 1)
        .read_to_string(&mut input)
        .map_err(|_| "failed to read compiled Worker description")?;
    if input.len() > 4 * 1024 * 1024 {
        return Err("source-tool description exceeds 4MiB");
    }
    let description: WorkerDescriptionV1 = serde_json::from_str(&input)
        .map_err(|_| "expected actual compiled Worker description JSON")?;
    if description.build_id != BUILD_ID {
        return Err("Worker source/build does not match actual App");
    }
    let mut rows = Vec::new();
    crate::visit_native_reader_ui_source_layouts(|row| {
        if let Some((size, align)) = row.requested {
            rows.push(
                json!({"family":row.family,"role":row.role,"size":size,"align":align,
                "ipcBytes":row.ipc_bytes,"maxSimultaneous":row.max_simultaneous}),
            );
        }
    })?;
    println!(
        "{}",
        json!({
            "schemaVersion":"prisena-native-app-ui-source-layout-input-v1",
            "target":{"os":std::env::consts::OS,"arch":std::env::consts::ARCH,
                "pointerBytes":std::mem::size_of::<usize>()},
            "sourceTestBarriers":cfg!(feature="hdfs-reader-test-barriers"),
            "workerDescription":description,
            "rows":rows,
            "authority":"quantities only; no native construction, Source/Some/payment/acceptance"
        })
    );
    Ok(())
}
#[cfg(not(target_os = "macos"))]
fn run(_verify: bool) -> Result<(), &'static str> {
    Err("actual App/Wry source quantities require the selected macOS target")
}

fn source_mode(mut arguments: impl Iterator<Item = std::ffi::OsString>) -> Option<bool> {
    let argument = arguments.next()?;
    let verify = match argument.to_str() {
        Some("--native-reader-ui-source-layouts") => false,
        Some("--verify-native-reader-ui-source-layouts") => true,
        _ => return None,
    };
    arguments.next().is_none().then_some(verify)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mode(values: &[&str]) -> Option<bool> {
        source_mode(values.iter().map(|value| std::ffi::OsString::from(*value)))
    }
    #[test]
    fn only_exact_source_cli_arguments_branch_before_the_app() {
        assert_eq!(mode(&["--native-reader-ui-source-layouts"]), Some(false));
        assert_eq!(
            mode(&["--verify-native-reader-ui-source-layouts"]),
            Some(true)
        );
        assert_eq!(mode(&[]), None);
        assert_eq!(mode(&["--unknown"]), None);
        assert_eq!(mode(&["--native-reader-ui-source-layouts", "extra"]), None);
    }
}
