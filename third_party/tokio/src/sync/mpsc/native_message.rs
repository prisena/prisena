//! Fixed source-owned queue links. Message bytes and futures live in their
//! separately current-paid concrete Box; the queue only owns this affine link.

use bytes::native_funding::{ConnectionControlScopeRef, Error, RequestedLayout};
use std::{fmt, mem::ManuallyDrop, ptr::NonNull};

/// An owned link to one source-private message Box.
///
/// No request, future, payload, source scope or IPC bytes are stored inline in
/// queue blocks. This type grants neither funding nor connection authority.
pub struct NativeMessagePtr {
    pointer: NonNull<()>,
    destroy: unsafe fn(NonNull<()>),
}

// SAFETY: the sole unsafe constructor requires the erased actual message and
// its consuming destructor to be Send. The link is affine and has no Clone.
unsafe impl Send for NativeMessagePtr {}

impl NativeMessagePtr {
    /// Take custody of a concrete source-owned message Box.
    ///
    /// # Safety
    /// `pointer` is the unique live Box owned by the caller. The Box, its actual
    /// value and destructor are Send. `destroy` must consume that SAME Box and
    /// free it before returning its original payment; it must preserve the whole
    /// owner if physical custody becomes unknown. A native Box was prepaid by
    /// its genuine current before construction. Once its queue adopts a base,
    /// all source sends use the checked pointer path, including ordinary traffic.
    pub unsafe fn from_source_raw(
        pointer: NonNull<()>,
        destroy: unsafe fn(NonNull<()>),
    ) -> Self {
        Self { pointer, destroy }
    }

    /// Borrow the source-private Box pointer without transferring custody.
    ///
    /// # Safety
    /// The caller knows the SAME concrete Box type and preserves aliasing rules;
    /// it must neither free the Box nor retain this borrow past the link's life.
    pub unsafe fn as_source_raw(&self) -> NonNull<()> {
        self.pointer
    }

    /// Return custody to the SAME concrete source owner.
    ///
    /// # Safety
    /// The caller knows the actual Box type and must perform the same consuming
    /// destruction/payment ordering required by `from_source_raw`. No alias may
    /// escape and this operation cannot turn a current allocation into base debt.
    pub unsafe fn into_source_raw(self) -> NonNull<()> {
        ManuallyDrop::new(self).pointer
    }

    /// Exact actual Chan Arc and Block families for this non-generic link queue.
    /// This quote creates no allocation and selects no payer.
    pub fn connection_control_requested_layouts() -> Result<[[RequestedLayout; 2]; 2], Error> {
        super::chan::Tx::<Self, super::bounded::Semaphore>::native_requested_layouts()
    }

    /// Reconstruct only this source's concrete structural families. The issuer
    /// independently checks typed connection provenance and zero IPC; Role or
    /// coincident counts/amounts cannot select a family.
    pub fn matches_connection_control_layouts(actual: &[RequestedLayout]) -> bool {
        let families = match Self::connection_control_requested_layouts() {
            Ok(families) => families,
            Err(_) => return false,
        };
        families.iter().any(|family| {
            actual.len() == family.len()
                && actual.iter().zip(family).all(|(a, b)| a.role == b.role && a.layout == b.layout)
        })
    }

    /// Exact source-owned unbounded pointer Chan Arc/Block families. The
    /// private unbounded semaphore is independently reconstructed; no generic
    /// request/Future/Role or equal amount chooses a persistent family.
    pub fn unbounded_connection_control_requested_layouts()->Result<[[RequestedLayout;2];2],Error>{
        super::chan::Tx::<Self,super::unbounded::Semaphore>::native_requested_layouts()
    }
    /// Pure exact private unbounded family quantities; original/source
    /// connection identity and actual zero IPC are independently mandatory.
    pub fn matches_unbounded_connection_control_layouts(actual:&[RequestedLayout])->bool{
        let Ok(families)=Self::unbounded_connection_control_requested_layouts() else{return false;};
        families.iter().any(|family|actual.len()==family.len()&&actual.iter().zip(family).all(|(a,b)|a.role==b.role&&a.layout==b.layout))
    }
    pub(super) fn scope_matches(
        installed: Option<&ConnectionControlScopeRef>,
        actual: &ConnectionControlScopeRef,
    ) -> Result<(), Error> {
        match installed {
            Some(installed) if installed.is_same_scope(actual) => Ok(()),
            _ => Err(Error::ScopeMismatch),
        }
    }
}

impl Drop for NativeMessagePtr {
    fn drop(&mut self) {
        // SAFETY: construction transferred one actual Send Box to this affine
        // link. No clone or safe pointer extraction can create another owner.
        unsafe { (self.destroy)(self.pointer) };
    }
}

impl fmt::Debug for NativeMessagePtr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NativeMessagePtr { .. }")
    }
}
