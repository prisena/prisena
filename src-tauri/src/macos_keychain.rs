//! Exact macOS Data Protection Keychain adapter for Connection credentials.
//!
//! The adapter is intentionally narrower than a credential-vault interface:
//! one fixed generic-password service, one opaque Binding ID account, explicit
//! non-synchronizing device-local storage, and add/read/delete only. It returns
//! sanitized domain statuses and never formats a SecItem query or value.

use core_foundation::base::{CFType, TCFType, ToVoid};
use core_foundation::boolean::CFBoolean;
use core_foundation::data::CFData;
use core_foundation::dictionary::CFMutableDictionary;
use core_foundation::string::CFString;
use core_foundation_sys::base::{CFGetTypeID, CFRelease, CFTypeRef, OSStatus};
use core_foundation_sys::string::CFStringRef;
use objc2::rc::Retained;
use objc2_local_authentication::LAContext;
use prisena_core::connection_registry::{
    NativeCredentialPayload, NativeCredentialStore, NativeCredentialStoreError,
};
use security_framework_sys::access_control::kSecAttrAccessibleWhenUnlockedThisDeviceOnly;
use security_framework_sys::base::{
    errSecAuthFailed as ERR_SEC_AUTH_FAILED, errSecDuplicateItem as ERR_SEC_DUPLICATE_ITEM,
    errSecItemNotFound as ERR_SEC_ITEM_NOT_FOUND, errSecParam as ERR_SEC_PARAM,
    errSecSuccess as ERR_SEC_SUCCESS,
};
use security_framework_sys::item::{
    kSecAttrAccount, kSecAttrService, kSecAttrSynchronizable, kSecClass, kSecClassGenericPassword,
    kSecReturnData, kSecUseAuthenticationContext, kSecUseDataProtectionKeychain, kSecValueData,
};
use security_framework_sys::keychain_item::{SecItemAdd, SecItemCopyMatching, SecItemDelete};
use std::ffi::c_void;
use std::ptr;
use std::sync::Arc;

pub(crate) const CONNECTION_CREDENTIAL_SERVICE: &str = "app.prisena.connection-credential.v1";

// Present in Apple's SecBase.h but absent from security-framework-sys 2.17.0.
const ERR_SEC_USER_CANCELED: OSStatus = -128;
const ERR_SEC_MISSING_ENTITLEMENT: OSStatus = -34_018;
const ERR_SEC_INTERACTION_NOT_ALLOWED: OSStatus = -25_308;
const ERR_SEC_INTERACTION_REQUIRED: OSStatus = -25_315;

// This public Security.framework constant is not declared by
// security-framework-sys 2.17.0 even though its accessibility values are.
unsafe extern "C" {
    static kSecAttrAccessible: CFStringRef;
}

#[derive(Clone)]
struct MacosKeychain {
    service: Arc<str>,
}

impl MacosKeychain {
    fn production() -> Self {
        Self {
            service: Arc::from(CONNECTION_CREDENTIAL_SERVICE),
        }
    }

    fn add(
        &self,
        binding_id: &str,
        payload: &NativeCredentialPayload,
    ) -> Result<(), NativeCredentialStoreError> {
        let mut attributes = self.identity_dictionary(binding_id, false);
        let value = CFData::from_buffer(payload.as_bytes());
        unsafe {
            attributes.add(
                &kSecAttrAccessible.to_void(),
                &kSecAttrAccessibleWhenUnlockedThisDeviceOnly.to_void(),
            );
            attributes.add(&kSecValueData.to_void(), &value.to_void());
            map_status(SecItemAdd(
                attributes.to_immutable().as_concrete_TypeRef(),
                ptr::null_mut(),
            ))
        }
    }

    fn read(
        &self,
        binding_id: &str,
    ) -> Result<NativeCredentialPayload, NativeCredentialStoreError> {
        let mut query = self.identity_dictionary(binding_id, true);
        let mut result: CFTypeRef = ptr::null();
        let status = unsafe {
            query.add(
                &kSecReturnData.to_void(),
                &CFBoolean::true_value().to_void(),
            );
            SecItemCopyMatching(query.to_immutable().as_concrete_TypeRef(), &mut result)
        };
        map_status(status)?;
        if result.is_null() {
            return Err(NativeCredentialStoreError::Misconfigured);
        }
        let result_type = unsafe { CFGetTypeID(result) };
        if result_type != CFData::type_id() {
            unsafe { CFRelease(result) };
            return Err(NativeCredentialStoreError::Misconfigured);
        }
        let data = unsafe { CFData::wrap_under_create_rule(result.cast_mut().cast()) };
        NativeCredentialPayload::new(data.bytes().to_vec())
            .map_err(|_| NativeCredentialStoreError::Misconfigured)
    }

    fn delete(&self, binding_id: &str) -> Result<(), NativeCredentialStoreError> {
        let query = self.identity_dictionary(binding_id, true);
        map_status(unsafe { SecItemDelete(query.to_immutable().as_concrete_TypeRef()) })
    }

    fn identity_dictionary(&self, binding_id: &str, noninteractive: bool) -> CFMutableDictionary {
        let mut query = CFMutableDictionary::from_CFType_pairs(&[]);
        let service = CFString::new(&self.service);
        let account = CFString::new(binding_id);
        unsafe {
            query.add(&kSecClass.to_void(), &kSecClassGenericPassword.to_void());
            query.add(
                &kSecUseDataProtectionKeychain.to_void(),
                &CFBoolean::true_value().to_void(),
            );
            query.add(&kSecAttrService.to_void(), &service.to_void());
            query.add(&kSecAttrAccount.to_void(), &account.to_void());
            query.add(
                &kSecAttrSynchronizable.to_void(),
                &CFBoolean::false_value().to_void(),
            );
            if noninteractive {
                let context = LAContext::new();
                context.setInteractionNotAllowed(true);
                let context_ref = Retained::as_ptr(&context).cast::<c_void>();
                let context_type = CFType::wrap_under_get_rule(context_ref);
                query.add(
                    &kSecUseAuthenticationContext.to_void(),
                    &context_type.to_void(),
                );
            }
        }
        query
    }
}

/// Builds the concrete operation bundle without touching Keychain. The
/// Connection Authority decides when each operation is allowed to run.
pub(crate) fn native_credential_store() -> NativeCredentialStore {
    let keychain = MacosKeychain::production();
    let add_keychain = keychain.clone();
    let read_keychain = keychain.clone();
    let delete_keychain = keychain;
    NativeCredentialStore::new(
        move |binding_id, payload| {
            let keychain = add_keychain.clone();
            async move {
                tokio::task::spawn_blocking(move || keychain.add(&binding_id, &payload))
                    .await
                    .map_err(|_| NativeCredentialStoreError::Unavailable)?
            }
        },
        move |binding_id| {
            let keychain = read_keychain.clone();
            async move {
                tokio::task::spawn_blocking(move || keychain.read(&binding_id))
                    .await
                    .map_err(|_| NativeCredentialStoreError::Unavailable)?
            }
        },
        move |binding_id| {
            let keychain = delete_keychain.clone();
            async move {
                tokio::task::spawn_blocking(move || keychain.delete(&binding_id))
                    .await
                    .map_err(|_| NativeCredentialStoreError::Unavailable)?
            }
        },
    )
}

fn map_status(status: OSStatus) -> Result<(), NativeCredentialStoreError> {
    match status {
        ERR_SEC_SUCCESS => Ok(()),
        ERR_SEC_ITEM_NOT_FOUND => Err(NativeCredentialStoreError::Missing),
        ERR_SEC_DUPLICATE_ITEM => Err(NativeCredentialStoreError::Duplicate),
        ERR_SEC_INTERACTION_NOT_ALLOWED | ERR_SEC_INTERACTION_REQUIRED | ERR_SEC_AUTH_FAILED => {
            Err(NativeCredentialStoreError::Locked)
        }
        ERR_SEC_MISSING_ENTITLEMENT => Err(NativeCredentialStoreError::MissingEntitlement),
        ERR_SEC_PARAM => Err(NativeCredentialStoreError::Misconfigured),
        ERR_SEC_USER_CANCELED => Err(NativeCredentialStoreError::Unavailable),
        _ => Err(NativeCredentialStoreError::Unavailable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn os_status_mapping_is_typed_and_contains_no_native_error_text() {
        assert_eq!(map_status(ERR_SEC_SUCCESS), Ok(()));
        assert_eq!(
            map_status(ERR_SEC_ITEM_NOT_FOUND),
            Err(NativeCredentialStoreError::Missing)
        );
        assert_eq!(
            map_status(ERR_SEC_INTERACTION_NOT_ALLOWED),
            Err(NativeCredentialStoreError::Locked)
        );
        assert_eq!(
            map_status(ERR_SEC_INTERACTION_REQUIRED),
            Err(NativeCredentialStoreError::Locked)
        );
        assert_eq!(
            map_status(ERR_SEC_DUPLICATE_ITEM),
            Err(NativeCredentialStoreError::Duplicate)
        );
        assert_eq!(
            map_status(ERR_SEC_MISSING_ENTITLEMENT),
            Err(NativeCredentialStoreError::MissingEntitlement)
        );
    }

    #[test]
    #[ignore = "mutates the real macOS Keychain with one ephemeral sentinel"]
    fn real_data_protection_keychain_round_trip() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time follows the Unix epoch")
            .as_nanos();
        let binding_id = format!("binding.integration.{}.{}", std::process::id(), unique);
        let expected = b"prisena-keychain-round-trip-sentinel-v1".to_vec();
        let payload = NativeCredentialPayload::new(expected.clone())
            .expect("construct bounded non-credential sentinel");
        let keychain = MacosKeychain::production();

        keychain
            .add(&binding_id, &payload)
            .expect("stage an ephemeral Data Protection Keychain item");
        let read = keychain
            .read(&binding_id)
            .map(|payload| payload.as_bytes().to_vec());
        let deleted = keychain.delete(&binding_id);

        assert_eq!(read, Ok(expected));
        assert_eq!(deleted, Ok(()));
    }
}
