//! Retire exact staged or superseded Vault rows once both Settings mirrors release them.

use prisena_core::application_settings::{NativeSettings, SettingsMutation};
use prisena_credential_vault::VaultOwner;

use super::safe_error;

pub(super) fn managed_binding(binding: &str, prefix: &str) -> bool {
    binding.strip_prefix(prefix).is_some_and(|suffix| {
        suffix.len() == 32
            && suffix
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

pub(super) fn sweep_staged(
    settings: &NativeSettings,
    vault: &mut VaultOwner,
    prefix: &str,
) -> Result<(), String> {
    let retained = settings
        .retained_vault_bindings()
        .map_err(|_| cleanup_pending())?;
    for binding in vault.bindings_with_prefix(prefix).map_err(safe_error)? {
        if managed_binding(&binding, prefix) && !retained.contains(&binding) {
            vault.delete(&binding).map_err(safe_error)?;
        }
    }
    Ok(())
}

pub(super) fn try_remove_unreferenced(
    settings: &NativeSettings,
    vault: &mut VaultOwner,
    binding: &str,
) {
    if settings
        .retained_vault_bindings()
        .is_ok_and(|retained| !retained.contains(binding))
    {
        let _ = vault.delete(binding);
    }
}

pub(super) fn complete_cleanup(
    settings: &mut NativeSettings,
    vault: &mut VaultOwner,
    connection: &str,
    binding: &str,
) -> Result<(), String> {
    if !settings
        .snapshot()
        .credential_cleanup_obligations()
        .any(|row| row == (connection, binding))
    {
        return Ok(());
    }
    if settings
        .retained_vault_bindings()
        .map_err(|_| cleanup_pending())?
        .contains(binding)
    {
        return Ok(());
    }
    vault.delete(binding).map_err(safe_error)?;
    settings
        .apply(
            settings.snapshot().document_revision(),
            SettingsMutation::CompleteCredentialCleanup {
                connection_id: connection.to_owned(),
                vault_binding_id: binding.to_owned(),
            },
        )
        .map_err(|_| cleanup_pending())?;
    Ok(())
}

fn cleanup_pending() -> String {
    "connectionCleanupPending".to_owned()
}
