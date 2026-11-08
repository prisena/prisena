//! Finite existing dispatch Promise grammar. No JSON/DTO/script owner or payer.
use crate::native_response::NativeResponseError as E;
pub(crate) const REPLY_UNITS:usize=READER_CLEANUP_REPLY_UNITS;
    struct Writer<'a>{units:&'a mut[u16;REPLY_UNITS],digits:&'a mut[u8;20],len:usize}
    impl Writer<'_>{
        fn text(&mut self,text:&str)->Result<(),E>{if !text.is_ascii(){return Err(E::Invariant);}for b in text.bytes(){if self.len==REPLY_UNITS{return Err(E::Capacity);}self.units[self.len]=u16::from(b);self.len+=1;}Ok(())}
        fn number(&mut self,mut value:u32)->Result<(),E>{let mut at=20;loop{at-=1;self.digits[at]=b'0'+(value%10) as u8;value/=10;if value==0{break;}}for i in at..20{if self.len==REPLY_UNITS{return Err(E::Capacity);}self.units[self.len]=u16::from(self.digits[i]);self.len+=1;}Ok(())}
    }
/// The actual source formatter writes only the already-prepaid full buffer.
/// The passed digit scratch is part of that same controlled storage.
pub(crate) fn format_into(units:&mut[u16;REPLY_UNITS],digits:&mut[u8;20],callback:u32,job:Option<&str>)->Result<usize,E>{
    if let Some(job)=job {if job.is_empty()||job.len()>96||job.bytes().any(|b|!b.is_ascii_alphanumeric()&&!b"._+-".contains(&b))||job.as_bytes().windows(2).any(|w|w==b"..") {return Err(E::Invariant);}}
    let mut writer=Writer{units,digits,len:0};writer.text("window.__TAURI_INTERNALS__.runCallback(")?;writer.number(callback)?;
    if let Some(job)=job {writer.text(",{\"jobId\":\"")?;writer.text(job)?;writer.text("\"})")?;}
    else {writer.text(",\"hdfsNativeUnavailable\")")?;}
    Ok(writer.len)
}

/// Borrowed descriptive view of the same accepted Job's confirmed cleanup.
/// No field can construct a Source, account, retirement receipt or owner.
pub struct ReaderWithheldAckRejectionView<'a> {
    /// Actual accepted Job, bounded to the existing 96 ASCII bytes.
    pub job: &'a str,
    /// Actual authenticated lifecycle request ordinal, exact u64 bytes.
    pub request: &'a [u8; 8],
    /// Genuine Succeeded observation before release; false means unobserved.
    pub succeeded_observed: bool,
    /// Actual original sample at the named confirmation cut.
    pub original: &'a crate::native_reader_test_channel_source::ReaderOriginalAccountSnapshot,
    /// Progress, Evidence, Terminal; generation states only.
    pub generations: [crate::native_reader_test_channel_source::ReaderGenerationObservation; 3],
}
/// Concrete formatter working; the same encoder can count without an output.
/// Its real runtime instance and borrowed view have independent prepaid spans.
struct CleanupWriter<'a> { units: Option<&'a mut [u16]>, len: usize }
impl CleanupWriter<'_> {
    const fn byte(&mut self, value: u8) -> bool {
        match &mut self.units {
            Some(units) => {
                if self.len >= units.len() { return false; }
                units[self.len] = value as u16;
            }
            None => {}
        }
        self.len += 1;
        true
    }
    const fn text(&mut self, value: &str) -> bool {
        let bytes = value.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if !self.byte(bytes[i]) { return false; }
            i += 1;
        }
        true
    }
    const fn number(&mut self, value: u32) -> bool {
        let mut divisor = 1u32;
        while value / divisor >= 10 { divisor *= 10; }
        loop {
            if !self.byte(b'0' + ((value / divisor) % 10) as u8) { return false; }
            if divisor == 1 { return true; }
            divisor /= 10;
        }
    }
    const fn word(&mut self, value: &[u8; 8]) -> bool {
        if !self.byte(b'[') { return false; }
        let mut i = 0;
        while i < 8 {
            if i != 0 && !self.byte(b',') { return false; }
            if !self.number(value[i] as u32) { return false; }
            i += 1;
        }
        self.byte(b']')
    }
    const fn boolean(&mut self, value: bool) -> bool { self.text(if value { "true" } else { "false" }) }
    const fn encode(&mut self, callback: u32, view: &ReaderWithheldAckRejectionView<'_>) -> bool {
        use crate::native_reader_test_channel_source::ReaderGenerationObservation as G;
        macro_rules! put { ($value:expr) => { if !$value { return false; } }; }
        put!(self.text("window.__TAURI_INTERNALS__.runCallback(")); put!(self.number(callback));
        put!(self.text(",{"));
        put!(self.text("\"code\":\"hdfsReaderTestPostSubmittedWithheldAck\",\"jobId\":\""));
        put!(self.text(view.job));
        put!(self.text("\",\"releasedRequestOrdinal\":")); put!(self.word(view.request));
        put!(self.text(",\"succeededObservedBeforeRelease\":")); put!(self.boolean(view.succeeded_observed));
        put!(self.text(",\"originalLiveAtReleasedConfirmation\":{\"live\":["));
        let mut i = 0;
        while i < 12 {
            if i != 0 { put!(self.byte(b',')); }
            put!(self.word(&view.original.live[i])); i += 1;
        }
        put!(self.text("],\"admissionClosed\":")); put!(self.boolean(view.original.admission_closed));
        put!(self.text(",\"accountingFault\":")); put!(self.boolean(view.original.accounting_fault));
        put!(self.text("},\"outputGenerations\":["));
        i = 0;
        while i < 3 {
            if i != 0 { put!(self.byte(b',')); }
            put!(self.byte(b'\"'));
            put!(self.text(match view.generations[i] { G::Unused => "unused", G::Retired => "retired", G::Unavailable => "unavailable" }));
            put!(self.byte(b'\"')); i += 1;
        }
        // These have no actual producer at this cut. They are never inferred
        // from rejection, queued Release, a report or generation retirement.
        put!(self.text("],\"hostRunnerJoined\":null,\"lastNativeAliasRetired\":null,\"sourcePhysicalRetired\":null,\"wholeOriginalZero\":null})"));
        true
    }
}
const MAX_CLEANUP_JOB: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const MAX_CLEANUP_ORIGINAL: crate::native_reader_test_channel_source::ReaderOriginalAccountSnapshot = crate::native_reader_test_channel_source::ReaderOriginalAccountSnapshot {
    live: [[255; 8]; 12], admission_closed: false, accounting_fault: false,
};
const fn max_cleanup_reply_units() -> usize {
    use crate::native_reader_test_channel_source::ReaderGenerationObservation as G;
    let view = ReaderWithheldAckRejectionView { job: MAX_CLEANUP_JOB, request: &[255; 8],
        succeeded_observed: false, original: &MAX_CLEANUP_ORIGINAL, generations: [G::Unavailable; 3] };
    let mut writer = CleanupWriter { units: None, len: 0 };
    assert!(writer.encode(u32::MAX, &view));
    writer.len
}
/// Exact maximum of the SAME writer at every longest legal field. The grammar
/// is ASCII, so UTF8 bytes and UTF16 units are identical; there is no slack.
pub const READER_CLEANUP_REPLY_UNITS: usize = max_cleanup_reply_units();
/// Source getters for the actual simultaneous stack working, not heap-free
/// receipts. The same original holds these spans through actual native aliases.
pub(crate) fn cleanup_working_layouts(caller: std::alloc::Layout) -> [std::alloc::Layout; 4] {
    [std::alloc::Layout::new::<crate::native_reader_test_channel_source::CleanupSourceWorking>(),
     std::alloc::Layout::new::<ReaderWithheldAckRejectionView<'static>>(),
     std::alloc::Layout::new::<CleanupWriter<'static>>(), caller]
}
/// Closed pure formatter, also used by actual App serde-equivalence tests.
/// Writes only the fixed grammar, with no allocation or arbitrary script.
pub fn write_reader_cleanup_rejection(units: &mut [u16], callback: u32, view: &ReaderWithheldAckRejectionView<'_>) -> Result<usize, E> {
    if view.job.is_empty() || view.job.len() > 96 || view.job.bytes().any(|b| !b.is_ascii_alphanumeric() && !b"._+-".contains(&b))
        || view.job.as_bytes().windows(2).any(|w| w == b"..") || *view.request == [0; 8] {
        return Err(E::Invariant);
    }
    let mut writer = CleanupWriter { units: Some(units), len: 0 };
    if !writer.encode(callback, view) { return Err(E::Capacity); }
    Ok(writer.len)
}

/// Same selected fixed Release formatter; its caller owns the one-shot guard
/// and already-paid immutable-after-fill storage. No DTO/JSON allocation.
pub(crate) fn format_release_into(units:&mut[u16;REPLY_UNITS],digits:&mut[u8;20],callback:u32,success:bool)->Result<usize,E>{
    let mut writer=Writer{units,digits,len:0};writer.text("window.__TAURI_INTERNALS__.runCallback(")?;writer.number(callback)?;
    writer.text(if success{",null)"}else{",\"hdfsNativeUnavailable\")"})?;Ok(writer.len)
}
#[cfg(test)]
mod release_tests{
 use super::*;
 #[test]
 fn fixed_release_static_promise_formats_void_and_fixed_error_with_max_callback(){
  let mut units=[0;REPLY_UNITS];let mut digits=[0;20];
  let len=format_release_into(&mut units,&mut digits,u32::MAX,true).unwrap();
  assert_eq!(String::from_utf16(&units[..len]).unwrap(),"window.__TAURI_INTERNALS__.runCallback(4294967295,null)");
  let len=format_release_into(&mut units,&mut digits,12,false).unwrap();
  assert_eq!(String::from_utf16(&units[..len]).unwrap(),"window.__TAURI_INTERNALS__.runCallback(12,\"hdfsNativeUnavailable\")");
 }
}

#[cfg(test)]
mod withheld_ack_tests {
 use super::*;
 #[test]
 fn same_writer_exact_maximum_and_short_buffer_refusal() {
  use crate::native_reader_test_channel_source::ReaderGenerationObservation as G;
  let view=ReaderWithheldAckRejectionView{job:MAX_CLEANUP_JOB,request:&[255;8],succeeded_observed:false,original:&MAX_CLEANUP_ORIGINAL,generations:[G::Unavailable;3]};
  let mut units=[0;READER_CLEANUP_REPLY_UNITS];
  assert_eq!(write_reader_cleanup_rejection(&mut units,u32::MAX,&view).unwrap(),units.len());
  let mut short=[0;READER_CLEANUP_REPLY_UNITS-1];
  assert!(write_reader_cleanup_rejection(&mut short,u32::MAX,&view).is_err());
  let text=String::from_utf16(&units).unwrap();assert!(text.is_ascii());
  assert_eq!(text.len(),units.len());assert!(text.contains("\"wholeOriginalZero\":null"));
  assert!(!text.contains("18446744073709551615"),"u64 words never become JS numbers");
 }
 #[test]
 fn zero_ordinal_and_escaped_or_foreign_grammar_refuse() {
  use crate::native_reader_test_channel_source::ReaderGenerationObservation as G;
  let mut view=ReaderWithheldAckRejectionView{job:"job-real",request:&[0;8],succeeded_observed:false,original:&MAX_CLEANUP_ORIGINAL,generations:[G::Retired;3]};
  let mut units=[0;READER_CLEANUP_REPLY_UNITS];assert!(write_reader_cleanup_rejection(&mut units,1,&view).is_err());
  view.request=&[1;8];view.job="job\"escape";assert!(write_reader_cleanup_rejection(&mut units,1,&view).is_err());
 }
}
