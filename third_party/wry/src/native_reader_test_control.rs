//! Fixed Channel end metadata, fully prepaid while the same original is live.
//! Deferred UI use only fills this bounded backing and creates system metadata.
use crate::native_reader_test_cf::{Allocator, OwnedCf};
use crate::native_response::{
    NativeOwnedResponseBody, NativeResponseError as E, NativeResponseOwner, NativeResponsePayer,
    NativeResponseReservation,
};
use objc2::MainThreadMarker;
use std::{
    alloc::Layout, cell::UnsafeCell, mem::ManuallyDrop, panic::AssertUnwindSafe, ptr::NonNull,
};
const HEAD: &str = "window.__TAURI_INTERNALS__.runCallback(";
const MIDDLE: &str = ",{ end: true, index: ";
const TAIL: &str = " })";
const DECIMAL: usize = (usize::BITS as usize * 30103) / 100000 + 1;
const UNITS: usize = crate::native_reader_test_promise::REPLY_UNITS;
const JS_SAFE: u64 = 9_007_199_254_740_991;
#[repr(C)]
struct Script {
    chars: [u16; UNITS],
    digits: [u8; DECIMAL],
    len: usize,
}
impl Script {
    fn push(&mut self, text: &str) -> Result<(), E> {
        if !text.is_ascii() {
            return Err(E::Invariant);
        }
        let end = self
            .len
            .checked_add(text.len())
            .filter(|n| *n <= UNITS)
            .ok_or(E::Capacity)?;
        for (at, byte) in text.bytes().enumerate() {
            self.chars[self.len + at] = u16::from(byte);
        }
        self.len = end;
        Ok(())
    }
    fn number(&mut self, mut value: usize) -> Result<(), E> {
        let mut at = DECIMAL;
        loop {
            at -= 1;
            self.digits[at] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        let end = self
            .len
            .checked_add(DECIMAL - at)
            .filter(|n| *n <= UNITS)
            .ok_or(E::Capacity)?;
        for digit in &self.digits[at..] {
            self.chars[self.len] = u16::from(*digit);
            self.len += 1;
        }
        if self.len != end {
            return Err(E::Invariant);
        }
        Ok(())
    }
    fn fill_release(&mut self,callback:u32,success:bool)->Result<(),E>{
        if self.len!=0{return Err(E::Closed);}
        self.len=crate::native_reader_test_promise::format_release_into(&mut self.chars,&mut self.digits,callback,success)?;Ok(())
    }
    fn fill_reply(&mut self,callback:u32,job:Option<&str>)->Result<(),E>{
        if self.len!=0{return Err(E::Invariant);}
        self.len=crate::native_reader_test_promise::format_into(&mut self.chars,&mut self.digits,callback,job)?;Ok(())
    }
    fn fill(&mut self, callback: u32, index: usize, job: Option<&str>) -> Result<(), E> {
        if self.len != 0 || u64::try_from(index).map_or(true, |n| n > JS_SAFE) {
            return Err(E::Invariant);
        }
        self.push(HEAD)?;
        self.number(callback as usize)?;
        if let Some(job) = job {
            if job.is_empty()
                || job.len() > 96
                || job
                    .bytes()
                    .any(|b| !b.is_ascii_alphanumeric() && !b"._+-".contains(&b))
                || job.as_bytes().windows(2).any(|w| w == b"..")
            {
                return Err(E::Invariant);
            }
            self.push(",{ message: {\"kind\":\"submitted\",\"jobId\":\"")?;
            self.push(job)?;
            self.push("\"}, index: ")?;
        } else {
            self.push(MIDDLE)?;
        }
        self.number(index)?;
        self.push(TAIL)
    }
}
struct Buffer(UnsafeCell<Script>);
// SAFETY: private backing has exactly one fill, only via &mut PreparedControl on
// UI before its CFString is published. No mutable/owned buffer escapes; after
// publication it is immutable until the last real native/Rust reference ends.
unsafe impl Send for Buffer {}
unsafe impl Sync for Buffer {}
struct Owner {
    buffer: Option<Box<Buffer>>,
    fee: ManuallyDrop<NativeResponseReservation>,
    // Independent actual working spans, never borrowed from UTF16 slack.
    // No source/observer backedge; all five are issued before Submit.
    working: ManuallyDrop<[Option<NativeResponseReservation>; 5]>,
}
impl NativeResponseOwner for Owner {
    fn borrow_bytes(&self) -> &[u8] {
        let buffer = self.buffer.as_ref().expect("one prepaid end buffer");
        let script = unsafe { &*buffer.0.get() };
        // Full actual UTF16 capacity was paid, including any unused suffix.
        unsafe { std::slice::from_raw_parts(script.chars.as_ptr().cast(), UNITS * 2) }
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = std::panic::catch_unwind(AssertUnwindSafe(|| self.fee.poison_original()));
            for fee in self.working.iter().flatten() { let _ = std::panic::catch_unwind(AssertUnwindSafe(|| fee.poison_original())); }
            std::mem::forget(self.buffer.take());
            return;
        }
        drop(self.buffer.take()); // actual complete Buffer Box before its loan
        // Native aliases and callback access have ended before this outside
        // Owner finalizer. These are stack-span obligations, not heap receipts.
        drop(unsafe { ManuallyDrop::take(&mut self.working) });
        drop(unsafe { ManuallyDrop::take(&mut self.fee) });
    }
}
// Actual constructor array/manifest control is itself prepaid before this
// struct exists. No independent issuer or native owner is added.
struct CleanupPreparationWorking {
    layouts: [Layout; 4],
    fees: [Option<NativeResponseReservation>; 5],
}
struct OriginalPayer(NativeOwnedResponseBody);
impl NativeResponsePayer for OriginalPayer {
    type Loan = NativeResponseReservation;
    fn reserve(&self, layout: Layout, ipc: usize) -> Result<Self::Loan, E> {
        self.0.reserve_future(layout, ipc)
    }
    fn poison_original(&self) {
        self.0.poison_original();
    }
}
/// One already prepared End. It has no affine reached event/payer/ControlArc
/// back-edge: new_sealed removes OriginalPayer before sharing its native Info.
pub(crate) struct PreparedControl {
    allocator: Allocator,
    script: NonNull<Script>,
    callback: u32,
    error_callback:Option<u32>,
    filled: bool,
}
impl PreparedControl {
    /// Exact ordered requests made against its parent's P, including both
    /// nested erasure layers. No dry-run constructor/allocation is performed.
    pub(crate) fn parent_preparation_requests<P:NativeResponsePayer>()->Result<[(Layout,usize);10],E>{
        let root_shell=NativeOwnedResponseBody::reservation_shell_layout::<P::Loan>();
        let [arc,body]=NativeOwnedResponseBody::construction_layouts::<Owner,OriginalPayer>()?;
        let child_shell=NativeOwnedResponseBody::reservation_shell_layout::<NativeResponseReservation>();
        Ok([(Layout::new::<Buffer>(),UNITS*2),(root_shell,0),(arc,0),(root_shell,0),(body,0),(root_shell,0),
            (Allocator::requested_info_layout(),0),(root_shell,0),(child_shell,0),(root_shell,0)])
    }
    pub(crate) fn cleanup_preparation_requests<P:NativeResponsePayer>(caller:Layout)->Result<[(Layout,usize);20],E>{
        let root_shell=NativeOwnedResponseBody::reservation_shell_layout::<P::Loan>();
        let working=crate::native_reader_test_promise::cleanup_working_layouts(caller);
        let ordinary=Self::parent_preparation_requests::<P>()?;
        let mut rows=[(Layout::new::<()>(),0);20];
        rows[0]=(Layout::new::<CleanupPreparationWorking>(),0);rows[1]=(root_shell,0);
        for (i,layout) in working.into_iter().enumerate(){rows[2+i*2]=(layout,0);rows[3+i*2]=(root_shell,0);}
        rows[10..].copy_from_slice(&ordinary);Ok(rows)
    }
    pub(crate) fn new_cleanup_reply(callback:u32,error:u32,original:&NativeOwnedResponseBody,caller:Layout)->Result<Self,E>{
        let preparation=original.reserve_future(Layout::new::<CleanupPreparationWorking>(),0)?;
        #[cfg(feature="native-reader-test-oracle")]
        preparation.observe_constructor(crate::native_response::NativeConstructorObservation::NonHeapSpan{layout:Layout::new::<CleanupPreparationWorking>()});
        let mut work=CleanupPreparationWorking {
            layouts:crate::native_reader_test_promise::cleanup_working_layouts(caller),
            fees:[Some(preparation),None,None,None,None],
        };
        for i in 0..4 {work.fees[i+1]=Some(original.reserve_future(work.layouts[i],0)?);}
        let mut prepared=Self::new_inner(callback,original,work.fees)?;
        prepared.error_callback=Some(error);Ok(prepared)
    }
    pub(crate) fn new(callback: u32, original: &NativeOwnedResponseBody) -> Result<Self, E> {
        Self::new_inner(callback,original,[None,None,None,None,None])
    }
    fn new_inner(callback:u32,original:&NativeOwnedResponseBody,working:[Option<NativeResponseReservation>;5])->Result<Self,E>{
        let fee = original.reserve_future(Layout::new::<Buffer>(), UNITS * 2)?;
        #[cfg(feature="native-reader-test-oracle")]
        fee.observe_constructor(crate::native_response::NativeConstructorObservation::Begin{layout:Layout::new::<Buffer>()});
        let mut buffer = Box::<Buffer>::new_uninit();
        let raw = buffer.as_mut_ptr();
        // Initialize only after that exact full backing has its original loan.
        unsafe {
            raw.write_bytes(0, 1);
        }
        let buffer = unsafe { buffer.assume_init() };
        #[cfg(feature="native-reader-test-oracle")]
        fee.observe_constructor(crate::native_response::NativeConstructorObservation::Bind{pointer:std::ptr::from_ref(&*buffer) as usize,layout:Layout::new::<Buffer>()});

        let script = unsafe { NonNull::new_unchecked(buffer.0.get()) };
        let body = NativeOwnedResponseBody::new(
            Owner {
                buffer: Some(buffer),
                fee: ManuallyDrop::new(fee),
                working: ManuallyDrop::new(working),
            },
            OriginalPayer(original.clone()),
        )
        .map_err(|(error, _owner, _payer)| error)?;
        let allocator = Allocator::new_sealed(body).map_err(|(error, body)| {
            body.retain_unqualified();
            error
        })?;
        Ok(Self {
            allocator,
            script,
            callback,
            error_callback:None,
            filled: false,
        })
    }
    pub(crate) fn new_reply(callback:u32,error:u32,original:&NativeOwnedResponseBody)->Result<Self,E>{
        let mut prepared=Self::new(callback,original)?;prepared.error_callback=Some(error);Ok(prepared)
    }
    /// One fixed Release reply. Callback numbers come from that actual
    /// authenticated borrowed invocation, never arbitrary source/script text.
    pub(crate) fn create_release_on_ui(&mut self,callback:u32,error:u32,success:bool)->Result<OwnedCf,E>{
        if MainThreadMarker::new().is_none()||self.filled{return Err(E::Closed);}
        self.filled=true;let script=unsafe{self.script.as_mut()};
        script.fill_release(if success{callback}else{error},success)?;
        let chars=unsafe{std::slice::from_raw_parts(script.chars.as_ptr(),script.len)};
        let (value,same)=unsafe{self.allocator.end_metadata_utf16(chars)}?;
        if !same{return Err(E::Invariant);}Ok(value)
    }
    pub(crate) fn create_reply_on_ui(&mut self,job:Option<&str>)->Result<OwnedCf,E>{
        if MainThreadMarker::new().is_none() || self.filled{return Err(E::Closed);}
        let error=self.error_callback.ok_or(E::Invariant)?;
        self.filled=true;
        let script=unsafe{self.script.as_mut()};script.fill_reply(if job.is_some(){self.callback}else{error},job)?;
        let chars=unsafe{std::slice::from_raw_parts(script.chars.as_ptr(),script.len)};
        let (value,same)=unsafe{self.allocator.end_metadata_utf16(chars)}?;
        if !same{return Err(E::Invariant);}Ok(value)
    }
    /// Same once-only already-paid dispatch Promise; no new reply/current.
    pub(crate) fn create_withheld_ack_error_on_ui(&mut self,view:&crate::native_reader_test_promise::ReaderWithheldAckRejectionView<'_>)->Result<OwnedCf,E>{
        if MainThreadMarker::new().is_none()||self.filled{return Err(E::Closed);}
        self.filled=true;let error=self.error_callback.ok_or(E::Invariant)?;
        let script=unsafe{self.script.as_mut()};if script.len!=0{return Err(E::Invariant);}
        script.len=crate::native_reader_test_promise::write_reader_cleanup_rejection(&mut script.chars,error,view)?;
        let chars=unsafe{std::slice::from_raw_parts(script.chars.as_ptr(),script.len)};
        let(value,same)=unsafe{self.allocator.end_metadata_utf16(chars)}?;
        if !same{return Err(E::Invariant);}Ok(value)
    }
    pub(crate) fn create_on_ui(&mut self, index: usize, job: Option<&str>) -> Result<OwnedCf, E> {
        if MainThreadMarker::new().is_none() || self.filled {
            return Err(E::Closed);
        }
        self.filled = true;
        let script = unsafe { self.script.as_mut() };
        script.fill(self.callback, index, job)?;
        let chars = unsafe { std::slice::from_raw_parts(script.chars.as_ptr(), script.len) };
        // The allocator/Info/owned body and complete buffer already exist and
        // are sealed. This creates only allowed system CFString metadata.
        let (value, same) = unsafe { self.allocator.end_metadata_utf16(chars) }?;
        if !same {
            return Err(E::Invariant);
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_fixed_end_formatter_fits_and_has_no_caller_script_surface() {
        let mut script = Script {
            chars: [0; UNITS],
            digits: [0; DECIMAL],
            len: 0,
        };
        script.fill(u32::MAX, JS_SAFE as usize, None).unwrap();
        let actual = String::from_utf16(&script.chars[..script.len]).unwrap();
        assert_eq!(
            actual,
            "window.__TAURI_INTERNALS__.runCallback(4294967295,{ end: true, index: 9007199254740991 })"
        );
        assert!(script.len <= UNITS);
        assert!(script.fill(1, 1, None).is_err());
    }
}

#[cfg(test)]
mod reply_tests {
    use super::*;
    fn empty()->Script{Script{chars:[0;UNITS],digits:[0;DECIMAL],len:0}}
    #[test]
    fn actual_fixed_promise_reply_preserves_existing_dispatch_wire_and_real_callback(){
        let mut script=empty();script.fill_reply(u32::MAX,Some("job-handle-real".into())).unwrap();
        assert_eq!(String::from_utf16(&script.chars[..script.len]).unwrap(),"window.__TAURI_INTERNALS__.runCallback(4294967295,{\"jobId\":\"job-handle-real\"})");
        assert!(script.fill_reply(1,None).is_err());
        let mut script=empty();script.fill_reply(17,None).unwrap();
        assert_eq!(String::from_utf16(&script.chars[..script.len]).unwrap(),"window.__TAURI_INTERNALS__.runCallback(17,\"hdfsNativeUnavailable\")");
    }
    #[test]
    fn actual_fixed_promise_reply_refuses_bad_job_without_script_or_fake_job_surface(){
        for invalid in ["","bad\"script","a..b","contains space"] {assert!(empty().fill_reply(7,Some(invalid)).is_err());}
        let max="z".repeat(96);let mut script=empty();script.fill_reply(u32::MAX,Some(&max)).unwrap();assert!(script.len<=UNITS);
        assert!(empty().fill_reply(1,Some(&"x".repeat(97))).is_err());
    }
}

#[cfg(test)]
mod release_reply_tests{
 use super::*;
 fn script()->Script{Script{chars:[0;UNITS],digits:[0;DECIMAL],len:0}}
 #[test]
 fn fixed_release_reply_is_void_or_static_error_and_never_rewrites_first_bytes(){
  let mut ok=script();ok.fill_release(u32::MAX,true).unwrap();
  assert_eq!(String::from_utf16(&ok.chars[..ok.len]).unwrap(),"window.__TAURI_INTERNALS__.runCallback(4294967295,null)");
  let first=ok.chars;assert_eq!(ok.fill_release(17,false),Err(E::Closed));assert_eq!(ok.chars,first);
  let mut error=script();error.fill_release(12,false).unwrap();
  assert_eq!(String::from_utf16(&error.chars[..error.len]).unwrap(),"window.__TAURI_INTERNALS__.runCallback(12,\"hdfsNativeUnavailable\")");
 }
}
