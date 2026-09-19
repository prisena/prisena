use prisena_format_plugin_contract::{ArtifactFileDeclarationV1, ArtifactFileRole, Sha256Digest};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::model::{ApplicationBuildReceiptV2, BuildFailure, BuildFailureCode};

pub(crate) fn sha256(bytes: &[u8]) -> Sha256Digest {
    hex_digest(&Sha256::digest(bytes))
}

pub(crate) fn hex_digest(bytes: &[u8]) -> Sha256Digest {
    let mut value = String::with_capacity(bytes.len() * 2);
    use std::fmt::Write as _;
    for byte in bytes {
        write!(&mut value, "{byte:02x}").expect("writing to a String cannot fail");
    }
    Sha256Digest(value)
}

pub(crate) fn update_length_prefixed(material: &mut Sha256, value: &[u8]) {
    material.update((value.len() as u64).to_be_bytes());
    material.update(value);
}

pub(crate) fn pretty_json(value: &impl Serialize) -> Result<Vec<u8>, BuildFailure> {
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "json"))?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub(crate) fn digest_json(value: &impl Serialize) -> Result<Sha256Digest, BuildFailure> {
    let bytes = serde_json::to_vec(value)
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "json"))?;
    Ok(sha256(&bytes))
}

/// The receipt identity binds every field but the identity itself, so a
/// receipt copied between worktrees or edited after the fact cannot verify.
pub(crate) fn receipt_identity(receipt: &ApplicationBuildReceiptV2) -> Sha256Digest {
    let mut material = Sha256::new();
    material.update(b"prisena-application-build-receipt-v2\0");
    update_length_prefixed(&mut material, receipt.schema_version.as_bytes());
    update_length_prefixed(&mut material, receipt.phase.name().as_bytes());
    update_length_prefixed(&mut material, receipt.workspace_sha256.0.as_bytes());
    update_length_prefixed(&mut material, receipt.plan_sha256.0.as_bytes());
    update_length_prefixed(&mut material, receipt.source_manifest_sha256.0.as_bytes());
    let identities = serde_json::to_vec(&receipt.identities).unwrap_or_default();
    update_length_prefixed(&mut material, &identities);
    material.update((receipt.artifacts.len() as u64).to_be_bytes());
    for artifact in &receipt.artifacts {
        let role = serde_json::to_vec(&artifact.role).unwrap_or_default();
        update_length_prefixed(&mut material, &role);
        update_length_prefixed(&mut material, artifact.path.as_bytes());
        update_length_prefixed(&mut material, artifact.bytes.as_bytes());
        update_length_prefixed(&mut material, artifact.unix_mode.as_bytes());
        update_length_prefixed(&mut material, artifact.sha256.0.as_bytes());
    }
    hex_digest(&material.finalize())
}

/// The frontend input identity: every source-manifest entry below the
/// frontend input roots, in manifest order.
pub(crate) fn frontend_inputs_identity(
    manifest: &crate::model::SourceManifestV2,
    roots: &[String],
) -> Sha256Digest {
    let mut material = Sha256::new();
    material.update(b"prisena-application-build-frontend-inputs-v2\0");
    for entry in &manifest.entries {
        let covered = roots
            .iter()
            .any(|root| entry.path == *root || entry.path.starts_with(&format!("{root}/")));
        if covered {
            for value in [
                entry.path.as_bytes(),
                entry.bytes.as_bytes(),
                entry.unix_mode.as_bytes(),
                entry.sha256.0.as_bytes(),
            ] {
                update_length_prefixed(&mut material, value);
            }
        }
    }
    hex_digest(&material.finalize())
}

pub(crate) fn workspace_identity(repository_root: &std::path::Path) -> Sha256Digest {
    use std::os::unix::ffi::OsStrExt;
    let mut material = Sha256::new();
    material.update(b"prisena-format-build-worktree-v1\0");
    update_length_prefixed(&mut material, repository_root.as_os_str().as_bytes());
    hex_digest(&material.finalize())
}

/// The host's Artifact Identity material for a package's declared files.
pub(crate) fn artifact_content_identity(artifacts: &[ArtifactFileDeclarationV1]) -> Sha256Digest {
    let mut artifacts = artifacts.iter().collect::<Vec<_>>();
    artifacts.sort_by(|left, right| left.path.cmp(&right.path));
    let mut material = Sha256::new();
    material.update(b"prisena-format-artifact-content-v1\0");
    material.update((artifacts.len() as u64).to_be_bytes());
    for artifact in artifacts {
        for value in [
            artifact.artifact_id.as_bytes(),
            artifact_role_name(artifact.role).as_bytes(),
            artifact.path.as_bytes(),
            artifact.sha256.0.as_bytes(),
        ] {
            update_length_prefixed(&mut material, value);
        }
        let bytes = artifact.bytes.parse::<u64>().unwrap_or(u64::MAX);
        let mode = u32::from_str_radix(&artifact.unix_mode, 8).unwrap_or(u32::MAX);
        material.update(bytes.to_be_bytes());
        material.update(mode.to_be_bytes());
    }
    hex_digest(&material.finalize())
}

fn artifact_role_name(role: ArtifactFileRole) -> &'static str {
    match role {
        ArtifactFileRole::Worker => "worker",
        ArtifactFileRole::Helper => "helper",
        ArtifactFileRole::PrivateSchema => "privateSchema",
        ArtifactFileRole::Resource => "resource",
        ArtifactFileRole::Notice => "notice",
        ArtifactFileRole::Provenance => "provenance",
    }
}
