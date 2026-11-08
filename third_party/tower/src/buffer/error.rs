//! Error types for the `Buffer` middleware.

use crate::BoxError;
use std::{fmt, sync::Arc};

/// An error produced by a [`Service`] wrapped by a [`Buffer`]
///
/// [`Service`]: crate::Service
/// [`Buffer`]: crate::buffer::Buffer
#[derive(Debug)]
pub struct ServiceError {
    #[cfg(not(feature = "native-current-funding"))]
    inner: Arc<BoxError>,
    #[cfg(feature = "native-current-funding")]
    inner: NativeServiceError,
}
#[cfg(feature = "native-current-funding")]
#[derive(Debug)]
enum NativeServiceError {
    Ordinary(Arc<BoxError>),
    Current(super::native::NativeSharedError),
}

/// An error produced when the a buffer's worker closes unexpectedly.
pub struct Closed {
    _p: (),
}

// ===== impl ServiceError =====

impl ServiceError {
    pub(crate) fn new(inner: BoxError) -> ServiceError {
        let inner = Arc::new(inner);
        #[cfg(feature = "native-current-funding")]
        let inner = NativeServiceError::Ordinary(inner);
        ServiceError { inner }
    }

    // Private to avoid exposing `Clone` trait as part of the public API
    pub(crate) fn clone(&self) -> ServiceError {
        #[cfg(not(feature = "native-current-funding"))]
        let inner = self.inner.clone();
        #[cfg(feature = "native-current-funding")]
        let inner = match &self.inner {
            NativeServiceError::Ordinary(inner) => NativeServiceError::Ordinary(inner.clone()),
            NativeServiceError::Current(inner) => NativeServiceError::Current(inner.clone()),
        };
        ServiceError { inner }
    }
    fn error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
        #[cfg(not(feature = "native-current-funding"))]
        {
            &**self.inner
        }
        #[cfg(feature = "native-current-funding")]
        {
            match &self.inner {
                NativeServiceError::Ordinary(inner) => &***inner,
                NativeServiceError::Current(inner) => inner.error().as_error(),
            }
        }
    }

    /// Prepay this source's exact sticky Arc before its actual constructor.
    /// The by-value error already owns independently paid concrete/deep error
    /// backings. This constructor never converts it into another BoxError.
    #[cfg(feature = "native-current-funding")]
    pub(crate) fn try_new_current(
        error: super::NativeOwnedError,
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<Self, (bytes::native_funding::Error, super::NativeOwnedError)> {
        super::native::NativeSharedError::try_new(error, scope).map(|inner| Self {
            inner: NativeServiceError::Current(inner),
        })
    }
    /// Read-only exact complete Arc allocation. Matching layouts does not
    /// qualify an unknown error family, current original, Source or base.
    #[cfg(feature = "native-current-funding")]
    pub fn native_shared_requested_layouts()
    -> Result<[bytes::native_funding::RequestedLayout; 1], bytes::native_funding::Error> {
        super::native::NativeSharedError::requested_layouts()
    }

    /// Move the SAME native sticky alias by value, without Box<ServiceError>.
    /// An ordinary sticky error cannot be relabelled as a native-owned error.
    #[cfg(feature = "native-current-funding")]
    pub(crate) fn try_into_native(self) -> Result<super::NativeOwnedError, Self> {
        if matches!(&self.inner, NativeServiceError::Current(_)) {
            Ok(super::NativeOwnedError::shared(self))
        } else {
            Err(self)
        }
    }
    #[cfg(feature = "native-current-funding")]
    pub(super) fn is_native(&self) -> bool {
        matches!(&self.inner, NativeServiceError::Current(_))
    }
    #[cfg(feature = "native-current-funding")]
    pub(super) fn native_matches_scope(&self, scope: &bytes::native_funding::ScopeRef) -> bool {
        match &self.inner {
            NativeServiceError::Current(inner) => inner.matches_scope(scope),
            NativeServiceError::Ordinary(_) => false,
        }
    }
    #[cfg(all(test, feature = "native-current-funding"))]
    pub(super) fn native_arc_address_for_test(&self) -> usize {
        match &self.inner {
            NativeServiceError::Current(inner) => inner.arc_address_for_test(),
            NativeServiceError::Ordinary(_) => 0,
        }
    }
}

impl fmt::Display for ServiceError {
    fn fmt(&self, fmt: &mut fmt::Formatter) -> fmt::Result {
        write!(fmt, "buffered service failed: {}", self.error())
    }
}

impl std::error::Error for ServiceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.error())
    }
}

// ===== impl Closed =====

impl Closed {
    pub(crate) fn new() -> Self {
        Closed { _p: () }
    }
}

impl fmt::Debug for Closed {
    fn fmt(&self, fmt: &mut fmt::Formatter) -> fmt::Result {
        fmt.debug_tuple("Closed").finish()
    }
}

impl fmt::Display for Closed {
    fn fmt(&self, fmt: &mut fmt::Formatter) -> fmt::Result {
        fmt.write_str("buffer's worker closed unexpectedly")
    }
}

impl std::error::Error for Closed {}
