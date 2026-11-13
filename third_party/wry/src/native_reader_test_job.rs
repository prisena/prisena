//! Closed original-Reader Job metadata grammar. Storage/funding and native
//! admission are separate; no caller JavaScript, Row, evidence body or source
//! path can be evaluated by this formatter. Fields preserve the real Rust DTO.
use crate::native_response::NativeResponseError as E;
/// Whole prepaid UTF16 capacity, including unused suffix; not a truncation cap.
pub const READER_JOB_UNITS:usize=8192;
/// Progress states of the actual generic Rust Job event.
#[derive(Clone,Copy)]
pub enum ReaderJobState {/// Waiting.
 Queued,/// Waiting for native credentials.
 AwaitingCredentials,/// Existing Host copy stage.
 CopyingSource,/// Executing.
 Running,/// Canceling.
 Canceling}
/// Diagnostic stages of the actual public operation diagnostic.
#[derive(Clone,Copy)]
pub enum ReaderJobStage {/// Planning.
 Planning,/// Executing.
 Execution,/// Projecting evidence.
 Projection}
/// Exact original timing order: execution, finalization, private result bytes,
/// five Open phases, then five Query phases. None remains omitted.
#[derive(Clone,Copy)]
pub struct ReaderJobTiming(/// Exact source-ordered optional timing fields.
 pub [Option<u64>;13]);
/// Borrowed bounded diagnostic, preserving actual stage/message/truncated.
#[derive(Clone,Copy)]
pub struct ReaderJobDiagnostic<'a>{/// Actual public stage.
 pub stage:ReaderJobStage,/// Public diagnostic bytes, at most 2048.
 pub message:&'a str,/// The producer's original truncation flag.
 pub truncated:bool}
/// Borrowed nonterminal fields; no String/DTO clone is constructed here.
pub struct ReaderJobProgress<'a>{/// Actual state.
 pub state:ReaderJobState,/// Actual optional phase.
 pub phase:Option<&'a str>,/// Exact decimal string.
 pub completed:Option<&'a str>,/// Exact decimal string.
 pub total:Option<&'a str>,/// Actual current table.
 pub current_table:Option<&'a str>,/// Actual current format.
 pub current_format:Option<&'a str>,/// Actual acknowledged rows.
 pub acknowledged_rows:Option<u64>,/// Actual completed outputs.
 pub completed_outputs:Option<u32>,/// Actual total outputs.
 pub total_outputs:Option<u32>}
/// Full actual Failed fields, including evidence availability and diagnostics.
pub struct ReaderJobFailure<'a>{/// Original failure code.
 pub code:&'a str,/// Original subject.
 pub subject:Option<&'a str>,/// Original public diagnostic.
 pub diagnostic:Option<ReaderJobDiagnostic<'a>>,/// Original omitted-detail flag.
 pub detail_omitted:bool,/// Original worker timing.
 pub timing:Option<ReaderJobTiming>,/// Original partial-result availability.
 pub result_available:bool}
/// Borrowed closed descriptive evidence grammar. These fields convey no
/// Source, payer, writer or retirement authority; all backing is prepaid in
/// the actual same-Channel one-shot slot before Submit.
pub struct ReaderJobProbe {
 #[doc = "Actual bounded stage; descriptive only."] pub stage:u8,#[doc = "Actual bounded fd flags; descriptive only."] pub fd_flags:u8,#[doc = "Actual bounded poll result; descriptive only."] pub poll_result:i16,#[doc = "Actual bounded operation result; descriptive only."] pub operation_result:i32,
 #[doc = "Actual bounded os error; descriptive only."] pub os_error:i32,#[doc = "Actual bounded close error; descriptive only."] pub close_error:i32,#[doc = "Actual bounded initial receive bytes; descriptive only."] pub initial_receive_bytes:u32,
 #[doc = "Actual bounded initial send bytes; descriptive only."] pub initial_send_bytes:u32,#[doc = "Actual bounded configured receive bytes; descriptive only."] pub configured_receive_bytes:u32,#[doc = "Actual bounded configured send bytes; descriptive only."] pub configured_send_bytes:u32,
}
/// Borrowed fixed descriptive metadata; contains no funding or Source authority.
/// Borrowed fixed descriptive metadata; contains no funding or Source authority.
pub struct ReaderJobEvidenceSnapshot<'a> {
 #[doc = "Actual bounded bytes; descriptive only."] pub bytes:&'a [u8;8],#[doc = "Actual bounded kerberos bytes; descriptive only."] pub kerberos_bytes:&'a [u8;8],#[doc = "Actual bounded ipc bytes; descriptive only."] pub ipc_bytes:&'a [u8;8],
 #[doc = "Actual bounded namenode channels; descriptive only."] pub namenode_channels:u8,#[doc = "Actual bounded datanode attempts; descriptive only."] pub datanode_attempts:u8,#[doc = "Actual bounded tasks; descriptive only."] pub tasks:u8,#[doc = "Actual bounded queues; descriptive only."] pub queues:u8,
}
/// Borrowed fixed descriptive metadata; contains no funding or Source authority.
pub struct ReaderJobObservation<'a> {
 #[doc = "Actual bounded binding digest; descriptive only."] pub binding_digest:&'a [u8;32],#[doc = "Actual bounded bootstrap digest; descriptive only."] pub bootstrap_digest:&'a [u8;32],
 #[doc = "Actual bounded supply nonce; descriptive only."] pub supply_nonce:&'a [u8;32],#[doc = "Actual bounded barrier nonce; descriptive only."] pub barrier_nonce:&'a [u8;32],
 #[doc = "Actual bounded plan digest; descriptive only."] pub plan_digest:&'a [u8;32],#[doc = "Actual bounded fixture tag; descriptive only."] pub fixture_tag:&'a [u8;32],
 #[doc = "Actual bounded results; descriptive only."] pub results:&'a [ReaderJobProbe;7],#[doc = "Actual bounded live; descriptive only."] pub live:ReaderJobEvidenceSnapshot<'a>,
 #[doc = "Actual bounded peak; descriptive only."] pub peak:ReaderJobEvidenceSnapshot<'a>,#[doc = "Actual bounded attempts admitted; descriptive only."] pub attempts_admitted:u32,#[doc = "Actual bounded flags; descriptive only."] pub flags:u32,
}
/// Borrowed fixed descriptive metadata; contains no funding or Source authority.
/// Exact immutable physical cap and original authenticated Grant distribution.
pub struct ReaderJobAttemptPlan {#[doc="Actual bounded original physical cap; not authority."] pub original_physical_cap:u32,#[doc="Actual bounded grant namenode; not authority."] pub grant_namenode:u32,#[doc="Actual bounded grant datanode; not authority."] pub grant_datanode:u32,#[doc="Actual bounded grant final; not authority."] pub grant_final:u32}
/// Complete borrowed descriptive Reader test evidence.
/// Borrowed actual source-cut observation, not a release/account-zero proof.
pub struct ReaderJobWithheldAckCut<'a>{
 /// Actual source has performed the genuine Submitted event.
 pub native_submitted_observed:bool,
 /// Same original cancel path was requested, not a stopped-work receipt.
 pub original_cancel_requested:bool,
 /// Actual original account live claims sampled at the cut.
 pub original_live_at_cut:ReaderJobEvidenceSnapshot<'a>,
}
pub struct ReaderJobEvidence<'a> {
 #[doc = "Actual bounded phase; descriptive only."] pub phase:Option<crate::native_reader_test::ReaderTestPhase>,#[doc = "Actual bounded reported; descriptive only."] pub reported:bool,
 #[doc = "Actual bounded correlation; descriptive only."] pub correlation:Option<&'a [[u8;32];12]>,#[doc = "Actual bounded connection revision; descriptive only."] pub connection_revision:Option<&'a [u8;8]>,
 #[doc = "Actual bounded bootstrap digest; descriptive only."] pub bootstrap_digest:Option<&'a [u8;32]>,#[doc = "Actual bounded outcome; descriptive only."] pub outcome:Option<u8>,#[doc="Actual bounded attempt plan; not authority."] pub attempt_plan:Option<ReaderJobAttemptPlan>,#[doc = "Actual bounded failure code; descriptive only."] pub failure_code:Option<u16>,
 #[doc = "Actual bounded counters; descriptive only."] pub counters:Option<&'a [[u8;8];25]>,#[doc = "Actual bounded observation; descriptive only."] pub observation:Option<ReaderJobObservation<'a>>,
 #[doc = "Actual bounded host reap observed; descriptive only."] pub host_reap_observed:bool,
 /// Optional actual postSubmitted source cut; never a fake missing report.
 pub withheld_ack_cut:Option<ReaderJobWithheldAckCut<'a>>,
}
/// Named metadata only. ReaderTestReached uses its independent real affine
/// guard/body path; a copied Reached DTO is deliberately not accepted here.
pub enum ReaderJobEvent<'a>{/// One explicitly armed same-original descriptive observation.
 ReaderTestEvidence{/// Actual accepted Job only.
 job:&'a str,/// Closed typed metadata.
 evidence:ReaderJobEvidence<'a>},/// Submitted once.
 Submitted{/// Actual ACK Job.
 job:&'a str},/// Changed nonterminal event.
 Progress{/// Actual Job.
 job:&'a str,/// All original progress fields.
 progress:ReaderJobProgress<'a>},/// Successful terminal event.
 Completed{/// Actual Job.
 job:&'a str,/// All optional original timings.
 timing:Option<ReaderJobTiming>},/// Failure terminal event.
 Failed{/// Actual Job.
 job:&'a str,/// All original failure fields.
 failure:ReaderJobFailure<'a>},/// Canceled terminal event.
 Canceled{/// Actual Job.
 job:&'a str,/// Actual partial-result availability.
 result_available:bool}}
impl ReaderJobEvent<'_>{pub(crate) fn job_id(&self)->&str{match self{Self::ReaderTestEvidence{job,..}|Self::Submitted{job}|Self::Progress{job,..}|Self::Completed{job,..}|Self::Failed{job,..}|Self::Canceled{job,..}=>job}}}
/// One source-owned fixed storage object. The selected caller pays its full
/// complete Layout/IPC capacity before construction and supplies exclusive
/// generation-aware native/Rust alias retirement before any subsequent fill.
#[repr(C)]
pub struct ReaderJobScript {units:[u16;READER_JOB_UNITS],len:usize,digits:[u8;20],index_start:usize,index_len:usize}
impl ReaderJobScript {
 /// Source-only direct initialization avoids an unpaid full-array temporary.
 pub(crate) unsafe fn initialize_at(pointer:*mut Self){unsafe{std::ptr::addr_of_mut!((*pointer).units).write_bytes(0,1);std::ptr::addr_of_mut!((*pointer).len).write(0);std::ptr::addr_of_mut!((*pointer).digits).write_bytes(0,1);std::ptr::addr_of_mut!((*pointer).index_start).write(0);std::ptr::addr_of_mut!((*pointer).index_len).write(0);}}
 pub(crate) fn capacity_units(&self)->&[u16;READER_JOB_UNITS]{&self.units}

 /// Empty actual storage. This function grants no construction money.
 pub const fn empty()->Self{Self{units:[0;READER_JOB_UNITS],len:0,digits:[0;20],index_start:0,index_len:0}}
 /// Immutable used UTF16 only; callers must not export an alias across refill.
 pub fn units(&self)->&[u16]{&self.units[..self.len]}
 fn push_unit(&mut self,value:u16)->Result<(),E>{if self.len==READER_JOB_UNITS{return Err(E::Capacity);}self.units[self.len]=value;self.len+=1;Ok(())}
 fn text(&mut self,text:&str)->Result<(),E>{for unit in text.encode_utf16(){self.push_unit(unit)?;}Ok(())}
 fn number(&mut self,mut value:u64)->Result<(),E>{let mut at=20;loop{at-=1;self.digits[at]=b'0'+(value%10) as u8;value/=10;if value==0{break;}}for i in at..20{self.push_unit(u16::from(self.digits[i]))?;}Ok(())}
 fn quoted(&mut self,value:&str)->Result<(),E>{
  self.text("\"")?;
  const HEX:&[u8;16]=b"0123456789abcdef";
  for ch in value.chars(){match ch{
   '"'=>self.text("\\\"")?,'\\'=>self.text("\\\\")?,'\n'=>self.text("\\n")?,'\r'=>self.text("\\r")?,'\t'=>self.text("\\t")?,
   '\u{2028}'=>self.text("\\u2028")?,'\u{2029}'=>self.text("\\u2029")?,
   ch if (ch as u32)<32=>{self.text("\\u00")?;self.push_unit(u16::from(HEX[(ch as usize)>>4]))?;self.push_unit(u16::from(HEX[(ch as usize)&15]))?;},
   ch=>{let mut pair=[0;2];for unit in ch.encode_utf16(&mut pair){self.push_unit(*unit)?;}},
  }}
  self.text("\"")
 }
 fn name(&mut self,name:&str)->Result<(),E>{self.text(",\"")?;self.text(name)?;self.text("\":")}
 fn text_field(&mut self,name:&str,value:Option<&str>,decimal:bool)->Result<(),E>{
  if let Some(value)=value{
   let valid=if decimal{!value.is_empty()&&value.len()<=20&&value.bytes().all(|b|b.is_ascii_digit())&&(value=="0"||!value.starts_with('0'))}else{!value.is_empty()&&value.chars().count()<=256&&!value.contains('\0')};
   if !valid{return Err(E::Invariant);}self.name(name)?;self.quoted(value)?;
  }Ok(())
 }
 fn numeric_field(&mut self,name:&str,value:Option<u64>)->Result<(),E>{if let Some(value)=value{self.name(name)?;self.number(value)?;}Ok(())}
 fn flag(&mut self,name:&str,value:bool)->Result<(),E>{if value{self.name(name)?;self.text("true")?;}Ok(())}
 fn timing(&mut self,timing:Option<ReaderJobTiming>)->Result<(),E>{
  const NAMES:[&str;13]=["executionMicros","finalizationMicros","privateResultBytes","openSourceMicros","openReadMicros","openDecodeMicros","openCaptureMicros","openDocumentMicros","queryQueueWaitMicros","queryPlanMicros","queryExecuteMicros","queryEncodeMicros","queryMetricsMicros"];
  if let Some(timing)=timing{self.name("workerTiming")?;self.text("{")?;let mut first=true;for (i,value) in timing.0.into_iter().enumerate(){if let Some(value)=value{if value>if i==2{1024*1024*1024}else{3_600_000_000}{return Err(E::Invariant);}if !first{self.text(",")?;}first=false;self.quoted(NAMES[i])?;self.text(":")?;self.number(value)?;}}self.text("}")?;}Ok(())
 }
 fn signed(&mut self,value:i32)->Result<(),E>{if value<0{self.text("-")?;}self.number(u64::from(value.unsigned_abs()))}
 fn bytes(&mut self,values:&[u8])->Result<(),E>{self.text("[")?;for(i,b)in values.iter().enumerate(){if i!=0{self.text(",")?;}self.number(u64::from(*b))?;}self.text("]")}
 fn rows<const N:usize>(&mut self,values:&[[u8;N]])->Result<(),E>{self.text("[")?;for(i,row)in values.iter().enumerate(){if i!=0{self.text(",")?;}self.bytes(row)?;}self.text("]")}
 fn byte_option(&mut self,name:&str,value:Option<&[u8]>)->Result<(),E>{self.name(name)?;if let Some(value)=value{self.bytes(value)}else{self.text("null")}}
 fn snapshot(&mut self,value:ReaderJobEvidenceSnapshot<'_>)->Result<(),E>{
  self.text("{\"bytes\":")?;self.bytes(value.bytes)?;
  self.name("kerberosBytes")?;self.bytes(value.kerberos_bytes)?;self.name("ipcBytes")?;self.bytes(value.ipc_bytes)?;
  self.name("namenodeChannels")?;self.number(value.namenode_channels.into())?;
  self.name("datanodeAttempts")?;self.number(value.datanode_attempts.into())?;
  self.name("tasks")?;self.number(value.tasks.into())?;self.name("queues")?;self.number(value.queues.into())?;self.text("}")
 }
 fn probe(&mut self,value:&ReaderJobProbe)->Result<(),E>{
  let stage=match value.stage{0=>"notAttempted",1=>"socket",2=>"initialCapacity",3=>"configureCapacity",4=>"connect",5=>"connectCompletion",6=>"canaryOpen",7=>"capacityRejected",8=>"deadline",9=>"granted",10=>"grantFailed",11=>"retarget",12=>"retargetPeerUnverified",_=>return Err(E::Invariant)};
  if value.fd_flags&!7!=0||!(-1..=1).contains(&value.poll_result)||!matches!(value.operation_result,-1|0)||value.os_error<0||value.close_error<0{return Err(E::Invariant);}
  self.text("{\"stage\":")?;self.quoted(stage)?;self.name("fdFlags")?;self.number(value.fd_flags.into())?;
  self.name("pollResult")?;self.signed(value.poll_result.into())?;self.name("operationResult")?;self.signed(value.operation_result)?;
  self.name("osError")?;self.signed(value.os_error)?;self.name("closeError")?;self.signed(value.close_error)?;
  self.name("initialReceiveBytes")?;self.number(value.initial_receive_bytes.into())?;self.name("initialSendBytes")?;self.number(value.initial_send_bytes.into())?;
  self.name("configuredReceiveBytes")?;self.number(value.configured_receive_bytes.into())?;self.name("configuredSendBytes")?;self.number(value.configured_send_bytes.into())?;self.text("}")
 }
 fn observation(&mut self,value:ReaderJobObservation<'_>)->Result<(),E>{
  self.text("{\"bindingDigest\":")?;self.bytes(value.binding_digest)?;
  for(name,bytes)in[("bootstrapDigest",value.bootstrap_digest),("supplyNonce",value.supply_nonce),("barrierNonce",value.barrier_nonce),("planDigest",value.plan_digest),("fixtureTag",value.fixture_tag)]{self.name(name)?;self.bytes(bytes)?;}
  self.name("results")?;self.text("[")?;for(i,result)in value.results.iter().enumerate(){if i!=0{self.text(",")?;}self.probe(result)?;}self.text("]")?;
  self.name("live")?;self.snapshot(value.live)?;self.name("peak")?;self.snapshot(value.peak)?;
  self.name("attemptsAdmitted")?;self.number(value.attempts_admitted.into())?;self.name("flags")?;self.number(value.flags.into())?;self.text("}")
 }
 fn evidence(&mut self,value:ReaderJobEvidence<'_>)->Result<(),E>{
  if value.reported!=value.attempt_plan.is_some()||value.reported!=value.outcome.is_some()||value.reported!=value.counters.is_some()||value.reported!=value.host_reap_observed
    ||value.reported&&(value.correlation.is_none()||value.connection_revision.is_none()||value.bootstrap_digest.is_none())
    ||!value.reported&&value.observation.is_some()||(value.outcome==Some(2))!=value.failure_code.is_some(){return Err(E::Invariant);}
  self.name("evidence")?;self.text("{\"phase\":")?;
  if let Some(phase)=value.phase{self.quoted(phase.wire_name())?;}else{self.text("null")?;}
  self.name("availability")?;self.quoted(if value.reported{"reported"}else{"unavailable"})?;
  self.name("correlation")?;if let Some(rows)=value.correlation{self.rows(rows)?;}else{self.text("null")?;}
  self.byte_option("connectionRevision",value.connection_revision.map(|v|v.as_slice()))?;
  self.byte_option("bootstrapDigest",value.bootstrap_digest.map(|v|v.as_slice()))?;
  self.name("outcome")?;if let Some(outcome)=value.outcome{self.quoted(match outcome{1=>"done",2=>"failed",3=>"closed",_=>return Err(E::Invariant)})?;}else{self.text("null")?;}
  self.name("failureCode")?;if let Some(code)=value.failure_code{self.number(code.into())?;}else{self.text("null")?;}
  self.name("attemptPlan")?;if let Some(plan)=value.attempt_plan{
   self.text("{\"originalPhysicalCap\":")?;self.number(plan.original_physical_cap.into())?;
   self.name("grantNamenode")?;self.number(plan.grant_namenode.into())?;self.name("grantDatanode")?;self.number(plan.grant_datanode.into())?;
   self.name("grantFinal")?;self.number(plan.grant_final.into())?;self.text("}")?;
  }else{self.text("null")?;}

  self.name("counters")?;if let Some(counters)=value.counters{self.rows(counters)?;}else{self.text("null")?;}
  self.name("observation")?;if let Some(observation)=value.observation{self.observation(observation)?;}else{self.text("null")?;}
  self.name("hostReapObserved")?;self.text(if value.host_reap_observed{"true"}else{"false"})?;
  self.name("withheldAckCut")?;if let Some(cut)=value.withheld_ack_cut{
   self.text("{\"mode\":\"hdfsReaderTestPostSubmittedWithheldAck\"")?;
   self.name("nativeSubmittedObserved")?;self.text(if cut.native_submitted_observed{"true"}else{"false"})?;
   self.name("originalCancelRequested")?;self.text(if cut.original_cancel_requested{"true"}else{"false"})?;
   self.name("originalLiveAtCut")?;self.snapshot(cut.original_live_at_cut)?;self.text("}")?;
  }else{self.text("null")?;}self.text("}")
 }
 /// Fill a new exclusively owned phase, preserving every actual typed field.
 /// The source must reset only after its real generation-aware alias receipt.
 pub fn fill(&mut self,callback:u32,index:usize,event:ReaderJobEvent<'_>)->Result<(),E>{
  if self.len!=0 || (index as u128)>9_007_199_254_740_991{return Err(E::Invariant);}
  let (job,kind)=match &event{ReaderJobEvent::ReaderTestEvidence{job,..}=>(*job,"readerTestEvidence"),ReaderJobEvent::Submitted{job}=>(*job,"submitted"),ReaderJobEvent::Progress{job,..}=>(*job,"progress"),ReaderJobEvent::Completed{job,..}=>(*job,"completed"),ReaderJobEvent::Failed{job,..}=>(*job,"failed"),ReaderJobEvent::Canceled{job,..}=>(*job,"canceled")};
  if job.is_empty()||job.len()>96||job.bytes().any(|b|!b.is_ascii_alphanumeric()&&!b"._+-".contains(&b))||job.as_bytes().windows(2).any(|b|b==b".."){return Err(E::Invariant);}
  self.text("window.__TAURI_INTERNALS__.runCallback(")?;self.number(u64::from(callback))?;self.text(",{ message: {\"kind\":")?;self.quoted(kind)?;self.name("jobId")?;self.quoted(job)?;
  match event{
   ReaderJobEvent::ReaderTestEvidence{evidence,..}=>self.evidence(evidence)?,
   ReaderJobEvent::Submitted{..}=>{},
   ReaderJobEvent::Progress{progress,..}=>{
    self.name("state")?;self.quoted(match progress.state{ReaderJobState::Queued=>"queued",ReaderJobState::AwaitingCredentials=>"awaitingCredentials",ReaderJobState::CopyingSource=>"copyingSource",ReaderJobState::Running=>"running",ReaderJobState::Canceling=>"canceling"})?;
    self.text_field("phase",progress.phase,false)?;self.text_field("completed",progress.completed,true)?;self.text_field("total",progress.total,true)?;self.text_field("currentTable",progress.current_table,false)?;self.text_field("currentFormat",progress.current_format,false)?;
    self.numeric_field("acknowledgedRows",progress.acknowledged_rows)?;self.numeric_field("completedOutputs",progress.completed_outputs.map(u64::from))?;self.numeric_field("totalOutputs",progress.total_outputs.map(u64::from))?;
   },
   ReaderJobEvent::Completed{timing,..}=>self.timing(timing)?,
   ReaderJobEvent::Canceled{result_available,..}=>self.flag("resultAvailable",result_available)?,
   ReaderJobEvent::Failed{failure,..}=>{
    if failure.code.is_empty()||failure.code.len()>96||!failure.code.bytes().all(|b|(32..=126).contains(&b)){return Err(E::Invariant);}
    self.name("code")?;self.quoted(failure.code)?;self.text_field("subject",failure.subject,false)?;
    if let Some(diagnostic)=failure.diagnostic{
     if diagnostic.message.is_empty()||diagnostic.message.len()>2048||diagnostic.message.chars().any(|c|c.is_control()&&!matches!(c,'\n'|'\r'|'\t')){return Err(E::Invariant);}
     self.name("diagnostic")?;self.text("{\"stage\":")?;self.quoted(match diagnostic.stage{ReaderJobStage::Planning=>"planning",ReaderJobStage::Execution=>"execution",ReaderJobStage::Projection=>"projection"})?;self.name("message")?;self.quoted(diagnostic.message)?;self.name("truncated")?;self.text(if diagnostic.truncated{"true"}else{"false"})?;self.text("}")?;
    }
    self.flag("detailOmitted",failure.detail_omitted)?;self.timing(failure.timing)?;self.flag("resultAvailable",failure.result_available)?;
   },
  }
  self.text("}, index: ")?;self.index_start=self.len;self.number(index as u64)?;self.index_len=self.len-self.index_start;self.text(" })")
 }
 pub(crate) fn fill_canonical(&mut self,canonical:&ReaderCanonicalJobMetadata,callback:u32,index:usize)->Result<(),E>{
  if self.len!=0 || canonical.callback!=callback || !canonical.valid || index as u128>9_007_199_254_740_991{return Err(E::Invariant);}
  let source=&canonical.script;let tail=source.index_start.checked_add(source.index_len).filter(|tail|*tail<=source.len).ok_or(E::Invariant)?;
  if source.index_len!=1 || source.units[source.index_start]!=u16::from(b'0'){return Err(E::Invariant);}
  self.units[..source.index_start].copy_from_slice(&source.units[..source.index_start]);self.len=source.index_start;self.index_start=self.len;
  self.number(index as u64)?;self.index_len=self.len-self.index_start;
  for unit in &source.units[tail..source.len]{self.push_unit(*unit)?;}Ok(())
 }
 /// # Safety
 /// The actual selected reusable source has the matching immutable generation
 /// receipt: characters deallocated, no Rust/native alias, old allocator's last
 /// context release; an exclusive next-generation CAS has already succeeded.
 pub unsafe fn reset_after_retired_generation(&mut self){self.len=0;}
}
#[cfg(test)]
mod tests {
 use super::*;
 #[test]
 fn full_failure_fields_and_timing_are_preserved_with_safe_json_strings(){
  let mut script=ReaderJobScript::empty();script.fill(77,9,ReaderJobEvent::Failed{job:"job-real",failure:ReaderJobFailure{code:"failure\"code",subject:Some("source\nsubject"),diagnostic:Some(ReaderJobDiagnostic{stage:ReaderJobStage::Projection,message:"public \"diagnostic\" \\ with\nnewline\u{2028}",truncated:true}),detail_omitted:true,timing:Some(ReaderJobTiming([Some(1),Some(2),Some(3),Some(4),Some(5),Some(6),Some(7),Some(8),Some(9),Some(10),Some(11),Some(12),Some(13)])),result_available:true}}).unwrap();
  let actual=String::from_utf16(script.units()).unwrap();assert!(actual.contains("\"detailOmitted\":true"));assert!(actual.contains("\"resultAvailable\":true"));assert!(actual.contains("\"truncated\":true"));assert!(actual.contains("\"queryMetricsMicros\":13"));assert!(actual.contains("\\u2028"));assert!(actual.ends_with("}, index: 9 })"));assert!(script.fill(77,10,ReaderJobEvent::Canceled{job:"job-real",result_available:false}).is_err());
 }
 #[test]
 fn full_progress_fields_fit_at_the_real_wire_bounds_without_truncation(){
  let text="\u{1}".repeat(256);let mut script=ReaderJobScript::empty();script.fill(u32::MAX,9_007_199_254_740_991,ReaderJobEvent::Progress{job:"job-real",progress:ReaderJobProgress{state:ReaderJobState::CopyingSource,phase:Some(&text),completed:Some("99999999999999999999"),total:Some("99999999999999999999"),current_table:Some(&text),current_format:Some(&text),acknowledged_rows:Some(u64::MAX),completed_outputs:Some(u32::MAX),total_outputs:Some(u32::MAX)}}).unwrap();assert!(script.units().len()<READER_JOB_UNITS);
 }
}

/// Closed canonical metadata storage. It can be created only from a named
/// actual Rust event, never caller JS/JSON/UTF16. The fixed zero index makes
/// complete metadata comparison independent of the actual native index lease.
#[repr(C)]
pub struct ReaderCanonicalJobMetadata{script:ReaderJobScript,callback:u32,job:[u8;96],job_len:usize,terminal:bool,evidence:bool,valid:bool}
impl ReaderCanonicalJobMetadata{
 pub const fn empty()->Self{Self{script:ReaderJobScript::empty(),callback:0,job:[0;96],job_len:0,terminal:false,evidence:false,valid:false}}
 pub fn fill(&mut self,callback:u32,event:ReaderJobEvent<'_>)->Result<(),E>{
  let evidence=matches!(&event,ReaderJobEvent::ReaderTestEvidence{..});
  let terminal=match &event{ReaderJobEvent::ReaderTestEvidence{..}|ReaderJobEvent::Progress{..}=>false,ReaderJobEvent::Completed{..}|ReaderJobEvent::Canceled{..}|ReaderJobEvent::Failed{..}=>true,ReaderJobEvent::Submitted{..}=>return Err(E::Invariant)};
  let job=event.job_id();if job.is_empty()||job.len()>96{return Err(E::Invariant);}
  self.valid=false;self.script.len=0;self.script.index_start=0;self.script.index_len=0;
  self.job[..job.len()].copy_from_slice(job.as_bytes());self.job_len=job.len();self.callback=callback;self.terminal=terminal;self.evidence=evidence;
  self.script.fill(callback,0,event)?;self.valid=true;Ok(())
 }
 pub fn same_metadata(&self,other:&Self)->bool{self.valid&&other.valid&&self.terminal==other.terminal&&self.evidence==other.evidence&&self.script.units()==other.script.units()}
 pub fn copy_from(&mut self,other:&Self)->Result<(),E>{
  if !other.valid{return Err(E::Invariant);}self.valid=false;self.script.units[..other.script.len].copy_from_slice(other.script.units());self.script.len=other.script.len;self.script.index_start=other.script.index_start;self.script.index_len=other.script.index_len;
  self.callback=other.callback;self.job[..other.job_len].copy_from_slice(&other.job[..other.job_len]);self.job_len=other.job_len;self.terminal=other.terminal;self.evidence=other.evidence;self.valid=true;Ok(())
 }
 /// True only for the closed descriptive Evidence grammar.
 pub fn is_evidence(&self)->bool{self.valid&&self.evidence}
 pub fn is_terminal(&self)->bool{self.valid&&self.terminal}
 pub(crate) fn job(&self)->Result<&str,E>{if !self.valid{return Err(E::Invariant);}std::str::from_utf8(&self.job[..self.job_len]).map_err(|_|E::Invariant)}
}
#[cfg(test)]
mod canonical_tests{
 use super::*;
 #[test]
 fn actual_canonical_full_metadata_reindexes_only_its_source_owned_index(){
  let mut canonical=ReaderCanonicalJobMetadata::empty();canonical.fill(77,ReaderJobEvent::Failed{job:"job-real",failure:ReaderJobFailure{code:"workerFailure",subject:Some("source"),diagnostic:Some(ReaderJobDiagnostic{stage:ReaderJobStage::Execution,message:"actual \"public\" diagnostic",truncated:true}),detail_omitted:true,timing:Some(ReaderJobTiming([Some(7);13])),result_available:true}}).unwrap();
  let mut actual=ReaderJobScript::empty();actual.fill_canonical(&canonical,77,9_007_199_254_740_991).unwrap();
  let source=String::from_utf16(canonical.script.units()).unwrap();let expected=source.strip_suffix("0 })").unwrap().to_owned()+"9007199254740991 })";
  assert_eq!(String::from_utf16(actual.units()).unwrap(),expected);
  let mut same=ReaderCanonicalJobMetadata::empty();same.copy_from(&canonical).unwrap();assert!(same.same_metadata(&canonical));
  assert!(ReaderJobScript::empty().fill_canonical(&canonical,78,0).is_err());
 }
}

#[cfg(test)]
mod evidence_tests {
 use super::*;
 #[test]
 fn granted_probe_stage_is_serialized_by_the_native_encoder() {
  let probe = ReaderJobProbe {
   stage: 9,
   fd_flags: 7,
   poll_result: 0,
   operation_result: 0,
   os_error: 0,
   close_error: 0,
   initial_receive_bytes: 0,
   initial_send_bytes: 0,
   configured_receive_bytes: 65536,
   configured_send_bytes: 65536,
  };
  let mut script = ReaderJobScript::empty();
  script.probe(&probe).unwrap();
  let text = String::from_utf16(script.units()).unwrap();
  assert!(text.starts_with("{\"stage\":\"granted\",\"fdFlags\":7,"));
  assert!(text.contains("\"configuredReceiveBytes\":65536"));
  let mut failed = ReaderJobScript::empty();
  failed.probe(&ReaderJobProbe {
   stage: 10,
   fd_flags: 0,
   operation_result: -1,
   configured_receive_bytes: 0,
   configured_send_bytes: 0,
   ..probe
  }).unwrap();
  let text = String::from_utf16(failed.units()).unwrap();
  assert!(text.starts_with("{\"stage\":\"grantFailed\",\"fdFlags\":0,"));
  assert!(text.contains("\"operationResult\":-1,\"osError\":0,\"closeError\":0"));
  for (stage, expected) in [(11, "retarget"), (12, "retargetPeerUnverified")] {
   let mut retarget = ReaderJobScript::empty();
   retarget.probe(&ReaderJobProbe {
    stage,
    fd_flags: 0,
    operation_result: -1,
    os_error: 56,
    configured_receive_bytes: 0,
    configured_send_bytes: 0,
    ..probe
   }).unwrap();
   let text = String::from_utf16(retarget.units()).unwrap();
   assert!(text.starts_with(&format!("{{\"stage\":\"{expected}\",\"fdFlags\":0,")));
  }
  assert!(matches!(
   ReaderJobScript::empty().probe(&ReaderJobProbe { stage: 13, ..probe }),
   Err(E::Invariant)
  ));
 }
 #[test]
 fn reported_fixed_evidence_preserves_full_u64_words_and_fits_prepaid_whole_capacity(){
  let hash=[255;32];let correlation=[[255;32];12];let word=[255;8];let counters=[[255;8];25];
  let probes=std::array::from_fn(|_|ReaderJobProbe{stage:7,fd_flags:7,poll_result:-1,operation_result:-1,
   os_error:i32::MAX,close_error:0,initial_receive_bytes:1024*1024,initial_send_bytes:1024*1024,
   configured_receive_bytes:1024*1024,configured_send_bytes:1024*1024});
  let snapshot=||ReaderJobEvidenceSnapshot{bytes:&word,kerberos_bytes:&word,ipc_bytes:&word,
   namenode_channels:1,datanode_attempts:2,tasks:4,queues:2};
  let mut script=ReaderJobScript::empty();script.fill(u32::MAX,9_007_199_254_740_991,
   ReaderJobEvent::ReaderTestEvidence{job:"job-real",evidence:ReaderJobEvidence{
    phase:Some(crate::native_reader_test::ReaderTestPhase::BeforeFinal),reported:true,correlation:Some(&correlation),
    connection_revision:Some(&word),bootstrap_digest:Some(&hash),outcome:Some(2),failure_code:Some(u16::MAX),
    attempt_plan:Some(ReaderJobAttemptPlan{original_physical_cap:u32::MAX,grant_namenode:u32::MAX/3,
      grant_datanode:u32::MAX/3,grant_final:u32::MAX/3}),counters:Some(&counters),
    observation:Some(ReaderJobObservation{binding_digest:&hash,bootstrap_digest:&hash,supply_nonce:&hash,
      barrier_nonce:&hash,plan_digest:&hash,fixture_tag:&hash,results:&probes,live:snapshot(),peak:snapshot(),
      attempts_admitted:7,flags:63}),host_reap_observed:true,withheld_ack_cut:None,
   }}).unwrap();
  assert!(script.units().len()<READER_JOB_UNITS);
  let text=String::from_utf16(script.units()).unwrap();
  assert!(text.contains("[255,255,255,255,255,255,255,255]"));
  assert!(text.contains("\"availability\":\"reported\""));
  assert!(text.contains("\"hostReapObserved\":true"));
  assert!(!text.contains("wholeAccountZero"));
 }
 #[test]
 fn missing_report_is_structured_unavailable_and_no_job_is_refused(){
  let mut canonical=ReaderCanonicalJobMetadata::empty();
  let event=||ReaderJobEvidence{phase:Some(crate::native_reader_test::ReaderTestPhase::AfterInitial),
   reported:false,correlation:None,connection_revision:None,bootstrap_digest:None,
   outcome:None,attempt_plan:None,failure_code:None,counters:None,observation:None,host_reap_observed:false,withheld_ack_cut:None};
  assert!(canonical.fill(1,ReaderJobEvent::ReaderTestEvidence{job:"",evidence:event()}).is_err());
  canonical.fill(1,ReaderJobEvent::ReaderTestEvidence{job:"job-real",evidence:event()}).unwrap();
  assert!(canonical.is_evidence());assert!(!canonical.is_terminal());
  let mut actual=ReaderJobScript::empty();actual.fill_canonical(&canonical,1,9).unwrap();
  let text=String::from_utf16(actual.units()).unwrap();
  assert!(text.contains("\"availability\":\"unavailable\""));
  assert!(text.contains("\"counters\":null"));assert!(text.contains("\"hostReapObserved\":false"));
  assert!(!text.contains("wholeAccountZero"));
 }
}
