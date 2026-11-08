//! Borrow the actual WK input before constructing Rust URI/String/JSON owners.
//! This dormant source seam grants no origin/ACL, Source, current or payment.
use crate::{
    WryWebView,
    native_reader_test::ReaderTestBinding,
    native_response::{NativeOwnedResponseBody, NativeResponseError},
};
use http::Request;
use objc2::MainThreadMarker;
use objc2_foundation::{NSObjectProtocol, NSString, NSURL};
use std::{alloc::Layout,cell::RefCell,marker::PhantomData,rc::Rc};

/// Same original callback stack, not a queue/actor or heap owner. An empty
/// ordinary slot grants nothing. Only a real affine source receipt can fill it.
pub(crate) struct ReaderMetadataInputSlot{value:RefCell<Option<crate::native_reader_metadata_input::ReaderMetadataInputOutcome>>,#[cfg(feature="native-reader-test-oracle")] observed:std::cell::Cell<bool>}
impl ReaderMetadataInputSlot{
    pub(crate) fn new()->Self{Self{value:RefCell::new(None),#[cfg(feature="native-reader-test-oracle")] observed:std::cell::Cell::new(false)}}
    fn can_accept(&self)->bool{self.value.try_borrow().is_ok_and(|slot|slot.is_none())}
    fn accept(&self,receive:&mut dyn FnMut(&mut dyn std::any::Any))->bool{
        let Ok(mut slot)=self.value.try_borrow_mut() else{return false;};
        if slot.is_some(){return false;}receive(&mut *slot);slot.is_some()
    }
    pub(crate) fn take(&self)->Option<crate::native_reader_metadata_input::ReaderMetadataInputOutcome>{self.value.borrow_mut().take()}
    pub(crate) fn observe_fixture(&self){#[cfg(feature="native-reader-test-oracle")] self.observed.set(true);}
    pub(crate) fn note_consumed(&self){#[cfg(feature="native-reader-test-oracle")] if self.observed.get(){METADATA_CONSUMED.fetch_add(1,std::sync::atomic::Ordering::SeqCst);}}
    pub(crate) fn note_owned_decode(&self){#[cfg(feature="native-reader-test-oracle")] if self.observed.get(){METADATA_OWNED_DECODE.fetch_add(1,std::sync::atomic::Ordering::SeqCst);}}
}


#[cfg(feature="native-reader-test-oracle")]
static METADATA_CONSUMED:std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);
#[cfg(feature="native-reader-test-oracle")]
static METADATA_OWNED_DECODE:std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);
/// Fixture-only source point counters, never source/payment/liveness authority.
#[cfg(feature="native-reader-test-oracle")]
pub fn metadata_input_observation()->(usize,usize){(METADATA_CONSUMED.load(std::sync::atomic::Ordering::SeqCst),METADATA_OWNED_DECODE.load(std::sync::atomic::Ordering::SeqCst))}

// Same finite unit bound as the named HD16 formatter. Input is read as native
// UTF16, never reflected into a new JSON/String. ASCII units have equal UTF8
// byte length, so successful named grammar parsing has the same byte bound.
const CONTROL_UNITS: usize = 4096;

/// The actual source-created handler Box, borrowed for this callback only.
/// Its pointer is never exported and cannot become money or identity. This
/// reports ONLY that exact visible Box; nested capture/Arc/control inventory,
/// same-original adoption and an outside actual-free keeper are still required.
pub struct ReaderTestExistingHandler<'a> {
    handler: &'a dyn ReaderTestIpcSourceHandler,
}
impl ReaderTestExistingHandler<'_> {
    pub fn box_layout(&self) -> Layout {
        Layout::for_value(self.handler)
    }
}

/// Stack-only borrowed native input. There is no public constructor, native
/// handle getter, owned/raw pointer export, JSON tree or Send implementation.
#[derive(Clone,Copy)]
pub struct ReaderTestBorrowedInput<'a> {
    webview: &'a WryWebView,
    body: &'a NSString,
    origin: &'a NSURL,
    units: usize,
    _thread: PhantomData<Rc<()>>,
    handler: &'a dyn ReaderTestIpcSourceHandler,
    metadata:&'a ReaderMetadataInputSlot,
}
impl<'a> ReaderTestBorrowedInput<'a> {
    pub(crate) fn from_source(
        webview: &'a WryWebView,
        body: &'a NSString,
        origin: &'a NSURL,
        main_frame: bool,
        handler: &'a dyn ReaderTestIpcSourceHandler,
        metadata:&'a ReaderMetadataInputSlot,
    ) -> Option<Self> {
        if MainThreadMarker::new().is_none() || !main_frame {
            return None;
        }
        let units = body.length();
        if units == 0 || units > CONTROL_UNITS {
            return None;
        }
        Some(Self {
            webview,
            body,
            origin,
            units,
            _thread: PhantomData,
            handler,
            metadata,
        })
    }
    pub fn units_len(&self) -> usize {
        self.units
    }
    /// A named parser must reject non-ASCII/escaped/unknown fields and consume
    /// its full fixed grammar. No native UTF8 conversion or owned copy occurs.
    pub fn ascii_unit(&self, index: usize) -> Option<u8> {
        if MainThreadMarker::new().is_none() || index >= self.units {
            return None;
        }
        let unit = self.body.characterAtIndex(index);
        u8::try_from(unit).ok().filter(u8::is_ascii)
    }
    /// Native equality is an input observation, NOT an application ACL check.
    pub fn origin_is_loaded_root(&self) -> bool {
        MainThreadMarker::new().is_some()
            && unsafe { self.webview.URL() }
                .is_some_and(|loaded| self.origin.isEqual(Some(&loaded)))
    }
    /// Compare the real frame URL to a borrowed configured URL, as native ASCII
    /// units. This does not allocate a Rust URL/String or confer application ACL.
    pub fn origin_matches_ascii(&self, expected: &str) -> bool {
        if MainThreadMarker::new().is_none() || !expected.is_ascii() {
            return false;
        }
        let Some(actual) = self.origin.absoluteString() else { return false; };
        actual.length() == expected.len() && expected.bytes().enumerate().all(|(i,b)| {
            actual.characterAtIndex(i) == u16::from(b)
        })
    }
    pub fn observe_metadata_fixture(&self){self.metadata.observe_fixture();}
    pub fn supports_metadata_handoff(&self)->bool{self.metadata.can_accept()}
    pub fn handoff_metadata(&self,receive:&mut dyn FnMut(&mut dyn std::any::Any))->bool{self.metadata.accept(receive)}
    pub fn existing_handler(&self) -> ReaderTestExistingHandler<'_> {
        ReaderTestExistingHandler {
            handler: self.handler,
        }
    }
    /// Only the selected source calls this AFTER its real invoke-key/local
    /// origin/Window/ACL check. A binding itself grants no native authority.
    pub fn bind_loaded_channel(
        &self,
        callback: u32,
        index: usize,
    ) -> Result<ReaderTestBinding, NativeResponseError> {
        if !self.origin_is_loaded_root() {
            return Err(NativeResponseError::Closed);
        }
        ReaderTestBinding::from_loaded(self.webview, callback, index)
    }
}

/// Default input remains ordinary. There is deliberately no bare successful
/// Consumed variant: an unconnected hook cannot silently eat a request and
/// manufacture success. The only consuming case retains a real paid unknown
/// outcome, poisons that same original, and claims no cleanup/delivery.
pub enum ReaderTestIpcDisposition {
    Ordinary,
    /// Actual authorized UI binding; the ordinary input still follows its one
    /// owned decoder. No successful native delivery is implied.
    OrdinaryBound(ReaderTestBinding),
    RetainUnknown(NativeOwnedResponseBody),
}

/// Replace the same ordinary handler Box at its source constructor; no second
/// callback Box, queue, registry, per-input carrier or new task is introduced.
/// A complete selected runtime/Tauri caller must still inventory/adopt that
/// real Box and every capture before HDFS-owned use, keeping its genuine debt
/// until actual outer destruction. Default Fn handlers never enter native work.
pub trait ReaderTestIpcSourceHandler: 'static {
    fn on_message(&self, request: Request<String>);
    fn on_message_from_borrowed(&self, request: Request<String>, _input: ReaderTestBorrowedInput<'_>) {
        self.on_message(request);
    }
    fn on_bound_message(&self, request: Request<String>, binding: ReaderTestBinding) {
        // Default handlers never ask for a binding. An unclaimed capsule is
        // destroyed on this same UI stack before ordinary routing.
        drop(binding);
        self.on_message(request);
    }
    fn before_owned_reader_test_input(
        &self,
        _input: ReaderTestBorrowedInput<'_>,
    ) -> ReaderTestIpcDisposition {
        ReaderTestIpcDisposition::Ordinary
    }
}
impl<F: Fn(Request<String>) + 'static> ReaderTestIpcSourceHandler for F {
    fn on_message(&self, request: Request<String>) {
        self(request);
    }
}
