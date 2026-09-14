use prisena_format_plugin_contract::{
    MAX_DIAGNOSTIC_SUBJECT_BYTES, StartupAdmissionDiagnostic, StartupAdmissionDiagnosticCode,
};

pub(crate) fn diagnostic(
    code: StartupAdmissionDiagnosticCode,
    subject: impl Into<String>,
) -> StartupAdmissionDiagnostic {
    let subject = subject.into();
    let subject = if safe_subject(&subject) {
        subject
    } else {
        generic_subject(code).to_owned()
    };
    StartupAdmissionDiagnostic { code, subject }
}

fn safe_subject(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= MAX_DIAGNOSTIC_SUBJECT_BYTES
        && bytes[0].is_ascii_alphanumeric()
        && bytes[1..]
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'+' | b'-'))
        && !value.contains("..")
}

fn generic_subject(code: StartupAdmissionDiagnosticCode) -> &'static str {
    use StartupAdmissionDiagnosticCode as Code;
    match code {
        Code::InvalidInventoryLocation
        | Code::InventoryUnavailable
        | Code::InventorySymlink
        | Code::InventoryTooLarge
        | Code::InventoryChanged
        | Code::InvalidInventory
        | Code::InventorySchemaMismatch
        | Code::InventoryBoundsExceeded => "inventory",
        Code::InvalidManifestPath
        | Code::DuplicateManifestPath
        | Code::ManifestUnavailable
        | Code::ManifestSymlink
        | Code::ManifestTooLarge
        | Code::ManifestChanged
        | Code::ManifestIdentityMismatch
        | Code::InvalidManifest
        | Code::ManifestSchemaMismatch => "manifest",
        Code::InvalidArtifactPath
        | Code::ArtifactUnavailable
        | Code::ArtifactSymlink
        | Code::ArtifactTypeMismatch
        | Code::ArtifactSizeMismatch
        | Code::ArtifactIdentityMismatch
        | Code::ArtifactBoundsExceeded
        | Code::MissingWorkerArtifact
        | Code::MissingRequiredArtifact
        | Code::DuplicateArtifactPath
        | Code::DuplicateArtifactId => "artifact",
        Code::StartupContractMismatch => "startup-contract",
        Code::FunctionCatalogMismatch => "function-catalog",
        Code::PlatformMismatch => "platform",
        Code::InvalidRecognitionRule
        | Code::RecognitionBoundsExceeded
        | Code::MissingRecognitionRule => "recognition",
        Code::WorkerLaunchFailed
        | Code::WorkerHelloTimeout
        | Code::WorkerProtocolFailure
        | Code::WorkerIdentityMismatch
        | Code::WorkerShutdownFailure => "worker",
        _ => "format-plugin",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsafe_subjects_are_replaced_instead_of_truncated_or_echoed() {
        let value = diagnostic(
            StartupAdmissionDiagnosticCode::InvalidManifestPath,
            "../<script>\u{1f4a5}/manifest.json",
        );
        assert_eq!(value.subject, "manifest");
        assert!(safe_subject(&value.subject));
    }
}
