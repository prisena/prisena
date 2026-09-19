//! Assemble the macOS application from the verified active tree and the built
//! host executable. The orchestrator, not `tauri.conf.json`, owns every copy:
//! exactly one platform's Worker package and helper closures enter the
//! bundle, nothing is selected through the environment, and the assembled
//! tree is hashed as a whole before the application receipt exists
//! (ADR-0144).

use std::path::{Path, PathBuf};

use crate::executor::{BuildExecutor, BuildTrace};
use crate::helpers::verify_helper_copies;
use crate::model::{
    ApplicationBuildPlanV2, BuildArtifactRoleV2, BuildArtifactV2, BuildFailure, BuildFailureCode,
    PlannedApplicationV2, PreparedFile, PreparedFileContent, PreparedTree,
};
use crate::plan::platform_directory;
use crate::tree::{
    collect_tree_sources, ensure_workspace_directory, measure_tree, read_small_regular_file,
    remove_path_without_following, replace_active_tree, validate_prepared_tree,
    verify_macho_architecture, write_prepared_file,
};
use crate::worker::FORMAT_TREE;

const MAX_INFO_PLIST_TEMPLATE_BYTES: u64 = 64 * 1024;
const RESOURCES: &str = "Contents/Resources";

pub(crate) struct AssembledApplication {
    pub artifacts: Vec<BuildArtifactV2>,
}

pub(crate) fn assemble_application(
    repository_root: &Path,
    plan: &ApplicationBuildPlanV2,
    active_root: &Path,
    host_executable: &Path,
    executor: &dyn BuildExecutor,
    trace: &mut BuildTrace,
) -> Result<AssembledApplication, BuildFailure> {
    verify_macho_architecture(host_executable, &plan.platform)?;
    let application_root = Path::new(&plan.cache.application_root);
    ensure_workspace_directory(repository_root, application_root)?;
    let bundle_relative = application_root.join(&plan.application.bundle_name);
    let tree = render_bundle_tree(repository_root, plan, active_root, host_executable)?;
    validate_prepared_tree(&tree)?;

    let parent = repository_root.join(application_root);
    let staging = parent.join(format!(
        ".assemble-{}-{}",
        std::process::id(),
        crate::staging::next_stage_number()
    ));
    std::fs::create_dir(&staging)
        .map_err(|_| BuildFailure::new(BuildFailureCode::ApplicationAssemblyFailed, "staging"))?;
    let bundle_staging = staging.join(&plan.application.bundle_name);
    let result = (|| {
        for file in &tree.files {
            let destination = bundle_staging.join(&file.relative_path);
            let parent = destination.parent().ok_or_else(|| {
                BuildFailure::new(BuildFailureCode::ApplicationAssemblyFailed, "parent")
            })?;
            std::fs::create_dir_all(parent).map_err(|_| {
                BuildFailure::new(BuildFailureCode::ApplicationAssemblyFailed, "parent")
            })?;
            write_prepared_file(&destination, file)?;
        }
        verify_helper_copies(
            repository_root,
            &bundle_staging.join(RESOURCES),
            plan,
            "application-verify",
            executor,
            trace,
        )?;
        let measured = measure_tree(&bundle_staging)?;
        if measured.len() != tree.files.len() {
            return Err(BuildFailure::new(
                BuildFailureCode::ApplicationAssemblyFailed,
                "bundle-file-count",
            ));
        }
        let artifacts = measured
            .into_iter()
            .map(|file| BuildArtifactV2 {
                role: BuildArtifactRoleV2::Application,
                path: bundle_relative
                    .join(&file.relative_path)
                    .to_string_lossy()
                    .into_owned(),
                bytes: file.measurement.bytes.to_string(),
                unix_mode: format!("{:04o}", file.measurement.unix_mode & 0o7777),
                sha256: file.measurement.sha256,
            })
            .collect::<Vec<_>>();
        replace_active_tree(&bundle_staging, &repository_root.join(&bundle_relative))?;
        Ok(artifacts)
    })();
    if std::fs::symlink_metadata(&staging).is_ok() {
        let _ = remove_path_without_following(&staging);
    }
    Ok(AssembledApplication { artifacts: result? })
}

fn render_bundle_tree(
    repository_root: &Path,
    plan: &ApplicationBuildPlanV2,
    active_root: &Path,
    host_executable: &Path,
) -> Result<PreparedTree, BuildFailure> {
    let application = &plan.application;
    let template_path = repository_root.join(&application.info_plist_template);
    let template =
        read_small_regular_file(&template_path, MAX_INFO_PLIST_TEMPLATE_BYTES).map_err(|_| {
            BuildFailure::new(BuildFailureCode::ApplicationAssemblyFailed, "info-plist")
        })?;
    let template = String::from_utf8(template).map_err(|_| {
        BuildFailure::new(BuildFailureCode::ApplicationAssemblyFailed, "info-plist")
    })?;
    let icon_name = file_name(&application.icon_file)?;
    let assets_name = file_name(&application.assets_file)?;
    let icon_stem = icon_name.strip_suffix(".icns").ok_or_else(|| {
        BuildFailure::new(BuildFailureCode::ApplicationAssemblyFailed, "icon-name")
    })?;
    let info_plist = render_info_plist(application, &plan.host.executable, icon_stem, &template)?;

    let mut files = vec![
        PreparedFile {
            relative_path: PathBuf::from("Contents/Info.plist"),
            role: BuildArtifactRoleV2::Application,
            content: PreparedFileContent::Bytes(info_plist),
            unix_mode: 0o644,
        },
        PreparedFile {
            relative_path: PathBuf::from("Contents/PkgInfo"),
            role: BuildArtifactRoleV2::Application,
            content: PreparedFileContent::Bytes(b"APPL????".to_vec()),
            unix_mode: 0o644,
        },
        PreparedFile {
            relative_path: Path::new("Contents/MacOS").join(&plan.host.executable),
            role: BuildArtifactRoleV2::Application,
            content: PreparedFileContent::Copy(host_executable.to_path_buf()),
            unix_mode: 0o755,
        },
        PreparedFile {
            relative_path: Path::new(RESOURCES).join(icon_name),
            role: BuildArtifactRoleV2::Application,
            content: PreparedFileContent::Copy(repository_root.join(&application.icon_file)),
            unix_mode: 0o644,
        },
        PreparedFile {
            relative_path: Path::new(RESOURCES).join(assets_name),
            role: BuildArtifactRoleV2::Application,
            content: PreparedFileContent::Copy(repository_root.join(&application.assets_file)),
            unix_mode: 0o644,
        },
    ];

    // Exactly the current platform's package tree, never the other slice.
    let platform_tree = Path::new(FORMAT_TREE).join(platform_directory(&plan.platform)?);
    let mut copied_roots = vec![platform_tree];
    copied_roots.extend(
        plan.helpers
            .iter()
            .map(|helper| PathBuf::from(&helper.staging_root)),
    );
    for root in copied_roots {
        let sources = collect_tree_sources(&active_root.join(&root)).map_err(|failure| {
            BuildFailure::new(
                BuildFailureCode::ApplicationAssemblyFailed,
                format!("{}:{}", root.to_string_lossy(), failure.subject),
            )
        })?;
        files.extend(sources.into_iter().map(|source| PreparedFile {
            relative_path: Path::new(RESOURCES).join(&root).join(source.relative_path),
            role: BuildArtifactRoleV2::Application,
            content: PreparedFileContent::Copy(source.source_path),
            unix_mode: source.measurement.unix_mode & 0o7777,
        }));
    }
    Ok(PreparedTree { files })
}

fn file_name(path: &str) -> Result<&str, BuildFailure> {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::ApplicationAssemblyFailed, "file-name"))
}

/// Render `Info.plist` from the fixed bundle identity plus the tracked
/// template's own entries. Template keys win; the base never duplicates them.
pub(crate) fn render_info_plist(
    application: &PlannedApplicationV2,
    executable: &str,
    icon_stem: &str,
    template: &str,
) -> Result<Vec<u8>, BuildFailure> {
    let invalid = || BuildFailure::new(BuildFailureCode::ApplicationAssemblyFailed, "info-plist");
    if !template.contains("<plist") || template.contains("<!ENTITY") {
        return Err(invalid());
    }
    let dict_start = template.find("<dict>").ok_or_else(invalid)? + "<dict>".len();
    let dict_end = template.rfind("</dict>").ok_or_else(invalid)?;
    if dict_end < dict_start {
        return Err(invalid());
    }
    let inner = &template[dict_start..dict_end];
    if inner.contains("<dict>") {
        // Nested dictionaries are outside this renderer's contract.
        return Err(invalid());
    }
    let mut template_keys = Vec::new();
    let mut rest = inner;
    while let Some(start) = rest.find("<key>") {
        let after = &rest[start + "<key>".len()..];
        let end = after.find("</key>").ok_or_else(invalid)?;
        let key = after[..end].trim();
        if key.is_empty() || template_keys.contains(&key.to_owned()) {
            return Err(invalid());
        }
        template_keys.push(key.to_owned());
        rest = &after[end + "</key>".len()..];
    }

    let string = |value: &str| format!("<string>{}</string>", escape_xml(value));
    let base: [(&str, String); 13] = [
        ("CFBundleDevelopmentRegion", string("English")),
        ("CFBundleDisplayName", string(&application.product_name)),
        ("CFBundleExecutable", string(executable)),
        ("CFBundleIconFile", string(icon_stem)),
        ("CFBundleIdentifier", string(&application.bundle_identifier)),
        ("CFBundleInfoDictionaryVersion", string("6.0")),
        ("CFBundleName", string(&application.product_name)),
        ("CFBundlePackageType", string("APPL")),
        ("CFBundleShortVersionString", string(&application.version)),
        ("CFBundleVersion", string(&application.version)),
        ("CSResourcesFileMapped", "<true/>".into()),
        (
            "LSMinimumSystemVersion",
            string(&application.minimum_system_version),
        ),
        ("NSHighResolutionCapable", "<true/>".into()),
    ];
    let mut output = String::new();
    output.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    output.push_str("<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n");
    output.push_str("<plist version=\"1.0\">\n<dict>\n");
    for (key, value) in base {
        if template_keys.iter().any(|template_key| template_key == key) {
            continue;
        }
        output.push_str(&format!("  <key>{key}</key>\n  {value}\n"));
    }
    for line in inner.lines() {
        let line = line.trim();
        if !line.is_empty() {
            output.push_str("  ");
            output.push_str(line);
            output.push('\n');
        }
    }
    output.push_str("</dict>\n</plist>\n");
    Ok(output.into_bytes())
}

fn escape_xml(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            other => escaped.push(other),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn application() -> PlannedApplicationV2 {
        PlannedApplicationV2 {
            bundle_name: "Prisena.app".into(),
            product_name: "Prisena".into(),
            bundle_identifier: "app.prisena.desktop".into(),
            version: "0.1.0".into(),
            minimum_system_version: "26.0".into(),
            tauri_config: "src-tauri/tauri.conf.json".into(),
            info_plist_template: "src-tauri/Info.plist".into(),
            icon_script: "icon".into(),
            icon_file: "src-tauri/icons/AppIcon.icns".into(),
            assets_file: "src-tauri/icons/Assets.car".into(),
        }
    }

    const TEMPLATE: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>CFBundleIconFile</key>\n  <string>AppIcon</string>\n  <key>CFBundleIconName</key>\n  <string>AppIcon</string>\n</dict>\n</plist>\n";

    #[test]
    fn info_plist_merges_fixed_identity_with_template_entries_without_duplicates() {
        let rendered = render_info_plist(&application(), "prisena", "AppIcon", TEMPLATE).unwrap();
        let text = String::from_utf8(rendered).unwrap();
        assert_eq!(text.matches("<key>CFBundleIconFile</key>").count(), 1);
        assert!(text.contains("<key>CFBundleIconName</key>"));
        assert!(
            text.contains("<key>CFBundleIdentifier</key>\n  <string>app.prisena.desktop</string>")
        );
        assert!(text.contains("<key>CFBundleExecutable</key>\n  <string>prisena</string>"));
        assert!(text.contains("<key>LSMinimumSystemVersion</key>\n  <string>26.0</string>"));
        assert!(text.ends_with("</dict>\n</plist>\n"));
        let mut hostile = application();
        hostile.product_name = "Pri<sena>&".into();
        let text =
            String::from_utf8(render_info_plist(&hostile, "prisena", "AppIcon", TEMPLATE).unwrap())
                .unwrap();
        assert!(text.contains("<string>Pri&lt;sena&gt;&amp;</string>"));
        assert!(
            render_info_plist(
                &application(),
                "prisena",
                "AppIcon",
                "<plist><dict><key>A</key><key>A</key></dict></plist>"
            )
            .is_err()
        );
        assert!(render_info_plist(&application(), "prisena", "AppIcon", "<dict></dict>").is_err());
    }
}
