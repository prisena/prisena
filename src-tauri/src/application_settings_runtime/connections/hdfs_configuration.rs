//! Pick two Hadoop client XML files and return an editable Connection draft.

use objc2::{
    AnyThread,
    rc::{Retained, autoreleasepool},
};
use objc2_foundation::{
    NSString, NSXMLDocument, NSXMLElement, NSXMLNode, NSXMLNodeKind, NSXMLNodeOptions,
};
use prisena_core::hdfs_settings::import::{
    HadoopClientProperties, HdfsConfigurationImport, HdfsConfigurationImportFailure as Failure,
};
use std::{
    io::Read,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::{Manager, Runtime, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::{Mutex, oneshot};

use super::native_owner::ConnectionWindow;

const MAX_CONFIGURATION_BYTES: u64 = 256 * 1024;
static PICKER: Mutex<()> = Mutex::const_new(());

#[tauri::command]
pub(crate) async fn pick_hdfs_configuration<R: Runtime>(
    owner_window: WebviewWindow<R>,
) -> HdfsConfigurationImport {
    let owner = owner_window
        .try_state::<crate::SelectedHostState>()
        .and_then(|host| ConnectionWindow::new(owner_window.clone(), host.inner()).ok());
    let result = match owner {
        Some(owner) => pick_and_project(Arc::new(owner)).await,
        None => Err(Failure::PickerUnavailable),
    };
    result.unwrap_or_else(|reason| HdfsConfigurationImport::Rejected { reason })
}

async fn pick_and_project<R: Runtime>(
    owner: Arc<ConnectionWindow<R>>,
) -> Result<HdfsConfigurationImport, Failure> {
    let _picker = PICKER.try_lock().map_err(|_| Failure::PickerUnavailable)?;
    let mut properties = HadoopClientProperties::default();
    for title in ["Choose core-site.xml", "Choose hdfs-site.xml"] {
        let Some(path) = pick_xml(Arc::clone(&owner), title).await? else {
            return Ok(HdfsConfigurationImport::Canceled);
        };
        let file_owner = Arc::clone(&owner);
        properties = tauri::async_runtime::spawn_blocking(move || {
            if !file_owner.is_live() {
                return Err(Failure::PickerUnavailable);
            }
            autoreleasepool(|_| {
                read_xml(&read_configuration(&path)?, &mut properties)?;
                Ok(properties)
            })
        })
        .await
        .map_err(|_| Failure::FileUnreadable)??;
    }
    if !owner.is_live() {
        return Err(Failure::PickerUnavailable);
    }
    Ok(HdfsConfigurationImport::Draft {
        draft: properties.into_draft()?,
    })
}

async fn pick_xml<R: Runtime>(
    owner: Arc<ConnectionWindow<R>>,
    title: &'static str,
) -> Result<Option<PathBuf>, Failure> {
    let (sender, receiver) = oneshot::channel();
    let parent = owner.window().clone();
    parent
        .clone()
        .run_on_main_thread(move || {
            if !owner.is_live() || !parent.ns_window().is_ok_and(|window| !window.is_null()) {
                let _ = sender.send(Err(Failure::PickerUnavailable));
                return;
            }
            parent
                .app_handle()
                .dialog()
                .file()
                .set_parent(&parent)
                .set_title(title)
                .set_can_create_directories(false)
                .add_filter("XML", &["xml"])
                .pick_file(move |selection| {
                    let result = selection
                        .map(|file| file.into_path().map_err(|_| Failure::FileUnreadable))
                        .transpose();
                    let _ = sender.send(result);
                });
        })
        .map_err(|_| Failure::PickerUnavailable)?;
    receiver.await.map_err(|_| Failure::PickerUnavailable)?
}

fn read_configuration(path: &Path) -> Result<Vec<u8>, Failure> {
    let (_, mut file) = prisena_format_plugin_host::open_selected_standalone_file(path)
        .map_err(|_| Failure::FileUnreadable)?;
    let before = file.metadata().map_err(|_| Failure::FileUnreadable)?;
    if before.len() > MAX_CONFIGURATION_BYTES {
        return Err(Failure::FileTooLarge);
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take(MAX_CONFIGURATION_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Failure::FileUnreadable)?;
    if bytes.len() as u64 > MAX_CONFIGURATION_BYTES {
        return Err(Failure::FileTooLarge);
    }
    let after = file.metadata().map_err(|_| Failure::FileUnreadable)?;
    if before.len() != bytes.len() as u64
        || before.len() != after.len()
        || before.mtime() != after.mtime()
        || before.mtime_nsec() != after.mtime_nsec()
        || before.ctime() != after.ctime()
        || before.ctime_nsec() != after.ctime_nsec()
    {
        return Err(Failure::FileUnreadable);
    }
    Ok(bytes)
}

fn read_xml(bytes: &[u8], properties: &mut HadoopClientProperties) -> Result<(), Failure> {
    let text = std::str::from_utf8(bytes).map_err(|_| Failure::InvalidXml)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // Foundation receives a Unicode string. Refuse DTDs before the parser sees
    // them so internal entity declarations and alternate encodings cannot
    // amplify input. The parser also carries the explicit external-load policy.
    if text.contains("<!DOCTYPE") || text.contains('\0') {
        return Err(Failure::InvalidXml);
    }
    let document = NSXMLDocument::initWithXMLString_options_error(
        NSXMLDocument::alloc(),
        &NSString::from_str(text),
        NSXMLNodeOptions::NodeLoadExternalEntitiesNever,
    )
    .map_err(|_| Failure::InvalidXml)?;
    let root = document.rootElement().ok_or(Failure::InvalidXml)?;
    if element_name(&root)? != "configuration" {
        return Err(Failure::InvalidXml);
    }
    for property in child_elements(&root)? {
        if element_name(&property)? != "property" {
            return Err(Failure::InvalidXml);
        }
        let mut name = None;
        let mut value = None;
        for field in child_elements(&property)? {
            let field_name = element_name(&field)?;
            if field.children().is_some_and(|children| {
                children.iter().any(|child| {
                    !matches!(
                        child.kind(),
                        NSXMLNodeKind::TextKind | NSXMLNodeKind::CommentKind
                    )
                })
            }) {
                return Err(Failure::InvalidXml);
            }
            match field_name.as_str() {
                "name" if name.is_none() => {
                    name = Some(
                        field
                            .stringValue()
                            .map_or_else(String::new, |text| text.to_string()),
                    );
                }
                "value" if value.is_none() => {
                    value = Some(
                        field
                            .stringValue()
                            .map_or_else(String::new, |text| text.to_string()),
                    );
                }
                "description" | "final" | "source" | "tag" => {}
                _ => return Err(Failure::InvalidXml),
            }
        }
        let name = name.ok_or(Failure::InvalidXml)?;
        if name.trim().is_empty() {
            return Err(Failure::InvalidXml);
        }
        properties.insert(&name, &value.ok_or(Failure::InvalidXml)?)?;
    }
    Ok(())
}

fn child_elements(node: &NSXMLNode) -> Result<Vec<Retained<NSXMLElement>>, Failure> {
    let mut elements = Vec::new();
    if let Some(children) = node.children() {
        for child in children.iter() {
            match child.kind() {
                NSXMLNodeKind::ElementKind => {
                    elements.push(child.downcast().map_err(|_| Failure::InvalidXml)?);
                }
                NSXMLNodeKind::CommentKind | NSXMLNodeKind::ProcessingInstructionKind => {}
                NSXMLNodeKind::TextKind
                    if child
                        .stringValue()
                        .is_none_or(|text| text.to_string().trim().is_empty()) => {}
                _ => return Err(Failure::InvalidXml),
            }
        }
    }
    Ok(elements)
}

fn element_name(element: &NSXMLElement) -> Result<String, Failure> {
    if element
        .attributes()
        .is_some_and(|attributes| !attributes.is_empty())
        || element
            .namespaces()
            .is_some_and(|namespaces| !namespaces.is_empty())
        || element.URI().is_some_and(|uri| !uri.is_empty())
    {
        return Err(Failure::InvalidXml);
    }
    element
        .name()
        .map(|name| name.to_string())
        .ok_or(Failure::InvalidXml)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn foundation_projects_stock_hadoop_xml_and_discards_other_values() {
        autoreleasepool(|_| {
            let mut properties = HadoopClientProperties::default();
            read_xml(br#"<?xml version="1.0" encoding="UTF-8"?>
                <configuration>
                    <property><name>fs.defaultFS</name><value>hdfs://ha/</value><final>true</final></property>
                    <property><name>hadoop.security.credential.provider.path</name><value>fixture-secret</value></property>
                </configuration>"#, &mut properties).unwrap();
            read_xml(
                br#"<configuration>
                    <!-- Ordinary Hadoop client setting -->
                    <property><name>dfs.nameservices</name><value>ha</value></property>
                    <property>
                        <name>dfs.namenode.rpc-address.ha</name>
                        <value> NN&#46;example:8020 </value>
                        <description>Reader &amp; writer endpoint</description>
                    </property>
                </configuration>"#,
                &mut properties,
            )
            .unwrap();
            let wire = serde_json::to_value(properties.into_draft().unwrap()).unwrap();
            assert_eq!(wire["nameNodes"][0]["endpoint"]["host"], "NN.example");
            assert_eq!(wire["nameNodes"][0]["endpoint"]["port"], 8020);
            assert!(!wire.to_string().contains("fixture-secret"));
        });
    }

    #[test]
    fn foundation_rejects_invalid_structure_and_external_xml_features() {
        let invalid: &[&[u8]] = &[
            b"<configuration></configuration><configuration/>",
            b"<configuration><property><name/><name>a</name><value>b</value></property></configuration>",
            b"<configuration><property><name>a</name><value><b/></value></property></configuration>",
            br#"<!DOCTYPE configuration SYSTEM "http://127.0.0.1:9/import.dtd"><configuration/>"#,
            br#"<configuration xmlns:xi="http://www.w3.org/2001/XInclude"><xi:include href="file:///tmp/import.xml"/></configuration>"#,
            br#"<configuration><property><name>a</name><value>&unknown;</value></property></configuration>"#,
            b"\xff\xfe<\0c\0o\0n\0f\0",
        ];
        autoreleasepool(|_| {
            for xml in invalid {
                assert_eq!(
                    read_xml(xml, &mut HadoopClientProperties::default()),
                    Err(Failure::InvalidXml)
                );
            }
        });
    }

    #[test]
    fn configuration_reads_bound_selected_regular_files() {
        let parent = tempfile::tempdir().unwrap();
        let chosen = parent.path().join("core-site.xml");
        fs::write(&chosen, b"<configuration/>").unwrap();
        assert_eq!(read_configuration(&chosen).unwrap(), b"<configuration/>");
        let link = parent.path().join("link.xml");
        symlink(&chosen, &link).unwrap();
        assert_eq!(read_configuration(&link), Err(Failure::FileUnreadable));
        assert_eq!(
            read_configuration(parent.path()),
            Err(Failure::FileUnreadable)
        );
        let file = fs::OpenOptions::new().write(true).open(&chosen).unwrap();
        file.set_len(MAX_CONFIGURATION_BYTES + 1).unwrap();
        assert_eq!(read_configuration(&chosen), Err(Failure::FileTooLarge));
    }
}
