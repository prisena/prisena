//! Finite allocation-free parser of the actual native input. It issues no
//! Source, account, binding or payment. Selected routing still checks origin,
//! real invoke key and Window ACL before asking Wry to mint a UI capsule.
use tauri_runtime::webview::ReaderTestBorrowedInput;
#[derive(Clone, Copy)]
struct Span { start: usize, end: usize }
struct Parser<'a> { input: &'a dyn ReaderTestBorrowedInput, at: usize }
impl Parser<'_> {
  fn byte(&self) -> Option<u8> { self.input.ascii_unit(self.at) }
  fn ws(&mut self) { while self.byte().is_some_and(|b| matches!(b,b' '|b'\n'|b'\r'|b'\t')) { self.at += 1; } }
  fn eat(&mut self,b:u8) -> Option<()> { self.ws(); if self.byte()? != b { return None; } self.at+=1; Some(()) }
  fn string(&mut self) -> Option<Span> {
    self.eat(b'"')?; let start=self.at;
    loop { match self.byte()? { b'"' => { let end=self.at; self.at+=1; return Some(Span{start,end}); }, b'\\'|0..=31|127..=255 => return None, _ => self.at+=1 } }
  }
  fn equals(&self,s:Span,expected:&str) -> bool { s.end-s.start==expected.len() && expected.bytes().enumerate().all(|(i,b)| self.input.ascii_unit(s.start+i)==Some(b)) }
  fn literal(&mut self,v:&[u8]) -> Option<()> { for b in v { if self.byte()? != *b { return None; } self.at+=1; } Some(()) }
  fn number(&mut self) -> Option<()> {
    if self.byte()==Some(b'-') { self.at+=1; }
    match self.byte()? { b'0' => self.at+=1, b'1'..=b'9' => { self.at+=1; while self.byte().is_some_and(|b|b.is_ascii_digit()) { self.at+=1; } }, _=>return None }
    if self.byte()==Some(b'.') { self.at+=1; let start=self.at; while self.byte().is_some_and(|b|b.is_ascii_digit()) { self.at+=1; } if self.at==start { return None; } }
    if self.byte().is_some_and(|b|matches!(b,b'e'|b'E')) { self.at+=1; if self.byte().is_some_and(|b|matches!(b,b'+'|b'-')) { self.at+=1; } let start=self.at; while self.byte().is_some_and(|b|b.is_ascii_digit()) { self.at+=1; } if self.at==start { return None; } }
    Some(())
  }
  fn value(&mut self, depth:u8) -> Option<Span> {
    if depth>32 { return None; } self.ws(); let start=self.at;
    match self.byte()? {
      b'"'=> { self.string()?; },
      b'{' => { self.at+=1; self.ws(); if self.byte()==Some(b'}') { self.at+=1; } else { loop { self.string()?; self.eat(b':')?; self.value(depth+1)?; self.ws(); match self.byte()? { b'}'=>{self.at+=1;break},b','=>self.at+=1,_=>return None } } } },
      b'[' => { self.at+=1; self.ws(); if self.byte()==Some(b']') { self.at+=1; } else { loop { self.value(depth+1)?; self.ws(); match self.byte()? { b']'=>{self.at+=1;break},b','=>self.at+=1,_=>return None } } } },
      b't'=>self.literal(b"true")?,b'f'=>self.literal(b"false")?,b'n'=>self.literal(b"null")?,b'-'|b'0'..=b'9'=>self.number()?,_=>return None,
    }
    Some(Span{start,end:self.at})
  }
  fn field(&mut self,object:Span,key:&str) -> Option<Span> {
    self.at=object.start; self.eat(b'{')?; self.ws(); let mut found=None;
    if self.byte()==Some(b'}') { return None; }
    loop {
      let name=self.string()?; self.eat(b':')?; let value=self.value(0)?;
      if self.equals(name,key) { if found.is_some() { return None; } found=Some(value); }
      self.ws(); match self.byte()? { b'}'=>{self.at+=1;break}, b','=>self.at+=1,_=>return None }
    }
    if self.at!=object.end { return None; } found
  }
  fn exact_fields(&mut self,object:Span,required:&[&str],optional:&[&str])->Option<()> {
    if required.len()+optional.len()>32{return None;}self.at=object.start;self.eat(b'{')?;self.ws();let mut seen=0u32;
    if self.byte()!=Some(b'}'){loop{
      let key=self.string()?;let mut selected=None;
      for (index,name) in required.iter().chain(optional.iter()).enumerate(){if self.equals(key,name){selected=Some(index);break;}}
      let index=selected?;let bit=1u32.checked_shl(index as u32)?;if seen&bit!=0{return None;}seen|=bit;
      self.eat(b':')?;self.value(0)?;self.ws();match self.byte()?{b'}'=>break,b','=>self.at+=1,_=>return None}
    }}self.eat(b'}')?;if self.at!=object.end||seen&((1u32<<required.len())-1)!=((1u32<<required.len())-1){return None;}Some(())
  }
  fn uint(&self,value:Span)->Option<u32>{if value.start==value.end||value.end-value.start>10{return None;}if value.end-value.start>1&&self.input.ascii_unit(value.start)==Some(b'0'){return None;}let mut number=0u32;for at in value.start..value.end{let b=self.input.ascii_unit(at)?;if !b.is_ascii_digit(){return None;}number=number.checked_mul(10)?.checked_add(u32::from(b-b'0'))?;}Some(number)}
  fn string_value(&mut self,value:Span) -> Option<Span> { self.at=value.start;let s=self.string()?; if self.at!=value.end {return None;} Some(s) }
}
pub(crate) fn channel_callback(input:&dyn ReaderTestBorrowedInput,key:&str,command:&str)->Option<u32> {
  if input.units_len()==0 || input.units_len()>4096 { return None; }
  let mut p=Parser{input,at:0};let root=p.value(0)?;p.ws();if p.at!=input.units_len(){return None;}
  let cmd=p.field(root,"cmd")?;let cmd=p.string_value(cmd)?;if !p.equals(cmd,command){return None;}
  let secret=p.field(root,"__TAURI_INVOKE_KEY__")?;let secret=p.string_value(secret)?;if !p.equals(secret,key){return None;}
  let payload=p.field(root,"payload")?;
  let request=p.field(payload,"request")?;
  let barrier=p.field(request,"readerTestBarrier")?;if p.equals(barrier,"null"){return None;}
  let event=p.field(payload,"onEvent")?;let event=p.string_value(event)?;
  const PREFIX:&str="__CHANNEL__:";
  if event.end-event.start<=PREFIX.len() || !p.equals(Span{start:event.start,end:event.start+PREFIX.len()},PREFIX){return None;}
  let mut number=0u32;
  for i in event.start+PREFIX.len()..event.end { let b=input.ascii_unit(i)?; if !b.is_ascii_digit(){return None;} number=number.checked_mul(10)?.checked_add(u32::from(b-b'0'))?; }
  Some(number)
}
pub(crate) struct ReaderInputMatch {pub(crate) callback:u32,open:Span,pub(crate) phase:tauri_runtime_wry::wry::native_reader_test::ReaderTestPhase}
fn reader_phase(p:&mut Parser<'_>, value:Span)->Option<tauri_runtime_wry::wry::native_reader_test::ReaderTestPhase>{
    use tauri_runtime_wry::wry::native_reader_test::ReaderTestPhase;
    let value=p.string_value(value)?;
    if p.equals(value,ReaderTestPhase::AfterInitial.wire_name()){Some(ReaderTestPhase::AfterInitial)}
    else if p.equals(value,ReaderTestPhase::AfterData.wire_name()){Some(ReaderTestPhase::AfterData)}
    else if p.equals(value,ReaderTestPhase::BeforeFinal.wire_name()){Some(ReaderTestPhase::BeforeFinal)}
    else if p.equals(value,ReaderTestPhase::C2Isolation.wire_name()){Some(ReaderTestPhase::C2Isolation)}
    else{None}
}
impl ReaderInputMatch {
    pub(crate) fn matches_open(&self,input:&dyn ReaderTestBorrowedInput,actual:&str)->bool{
        self.open.end-self.open.start==actual.len()&&actual.bytes().enumerate().all(|(i,b)|input.ascii_unit(self.open.start+i)==Some(b))
    }
}
pub(crate) fn reader_input(input:&dyn ReaderTestBorrowedInput,key:&str,command:&str)->Option<ReaderInputMatch>{
    let callback=channel_callback(input,key,command)?;let mut p=Parser{input,at:0};let root=p.value(0)?;
    let payload=p.field(root,"payload")?;let request=p.field(payload,"request")?;
    let phase=p.field(request,"readerTestBarrier")?;
    let phase=reader_phase(&mut p,phase)?;
    let target=p.field(request,"target")?;let kind=p.field(target,"kind")?;let kind=p.string_value(kind)?;if !p.equals(kind,"opening"){return None;}
    let open=p.field(target,"openRequestId")?;let open=p.string_value(open)?;if open.start==open.end{return None;}
    Some(ReaderInputMatch{callback,open,phase})
}
/// Native-private borrowed projection of EXISTING FormatDispatchRequest's
/// finite Open profile. Not a new Webview DTO and not a financial witness.
pub(crate) struct FixedReaderMetadataMatch {withhold_dispatch_ack:bool,callback:u32,open:Span,phase:Option<tauri_runtime_wry::wry::native_reader_test::ReaderTestPhase>,operation:Span,pub(crate) promise:u32,pub(crate) error:u32}
impl FixedReaderMetadataMatch {
    pub(crate) fn matches_open(&self,input:&dyn ReaderTestBorrowedInput,actual:&str)->bool{self.open.end-self.open.start==actual.len()&&actual.bytes().enumerate().all(|(i,b)|input.ascii_unit(self.open.start+i)==Some(b))}
    pub(crate) fn matches_operation(&self,input:&dyn ReaderTestBorrowedInput,actual:&str)->bool{self.operation.end-self.operation.start==actual.len()&&actual.bytes().enumerate().all(|(i,b)|input.ascii_unit(self.operation.start+i)==Some(b))}
    pub(crate) fn callback(&self)->u32{self.callback}
    pub(crate) fn phase(&self)->Option<tauri_runtime_wry::wry::native_reader_test::ReaderTestPhase>{self.phase}
    pub(crate) fn withhold_dispatch_ack(&self)->bool{self.withhold_dispatch_ack}
}
pub(crate) fn fixed_metadata_input(input:&dyn ReaderTestBorrowedInput,key:&str,command:&str)->Option<FixedReaderMetadataMatch>{
    if input.units_len()==0||input.units_len()>4096{return None;}
    let mut p=Parser{input,at:0};let root=p.value(0)?;p.ws();if p.at!=input.units_len(){return None;}
    let cmd=p.field(root,"cmd")?;let cmd=p.string_value(cmd)?;if !p.equals(cmd,command){return None;}
    let secret=p.field(root,"__TAURI_INVOKE_KEY__")?;let secret=p.string_value(secret)?;if !p.equals(secret,key){return None;}
    p.exact_fields(root,&["cmd","callback","error","payload","__TAURI_INVOKE_KEY__"],&["options"])?;
    let callback=p.field(root,"callback")?;let promise=p.uint(callback)?;let error=p.field(root,"error")?;let error=p.uint(error)?;
    if let Some(options)=p.field(root,"options"){
        p.exact_fields(options,&[],&["headers","customProtocolIpcBlocked"])?;
        if let Some(headers)=p.field(options,"headers"){p.exact_fields(headers,&[],&[])?;}
        if let Some(blocked)=p.field(options,"customProtocolIpcBlocked"){if !p.equals(blocked,"true")&&!p.equals(blocked,"false"){return None;}}
    }
    let payload=p.field(root,"payload")?;p.exact_fields(payload,&["request","onEvent"],&[])?;
    let request=p.field(payload,"request")?;p.exact_fields(request,&["operationKey","target","privatePayload"],&["readerTestBarrier","readerTestWithholdDispatchAck"])?;
    let target=p.field(request,"target")?;p.exact_fields(target,&["kind","openRequestId"],&[])?;
    let kind=p.field(target,"kind")?;let kind=p.string_value(kind)?;if !p.equals(kind,"opening"){return None;}
    let open=p.field(target,"openRequestId")?;let open=p.string_value(open)?;if open.start==open.end{return None;}
    let event=p.field(payload,"onEvent")?;let event=p.string_value(event)?;
    const PREFIX:&str="__CHANNEL__:";
    if event.end-event.start<=PREFIX.len()||!p.equals(Span{start:event.start,end:event.start+PREFIX.len()},PREFIX){return None;}
    let callback=p.uint(Span{start:event.start+PREFIX.len(),end:event.end})?;
    let phase=match p.field(request,"readerTestBarrier"){
        None=>None,
        Some(value) if p.equals(value,"null")=>None,
        Some(value)=>Some(reader_phase(&mut p,value)?),
    };
    let withhold_dispatch_ack=match p.field(request,"readerTestWithholdDispatchAck"){
        None=>false,Some(value)if p.equals(value,"false")=>false,
        Some(value)if p.equals(value,"true")=>true,_=>return None,
    };
    // Native withheld-ACK is independent from the three Reader barriers.
    if withhold_dispatch_ack&&phase.is_some(){return None;}
    let private=p.field(request,"privatePayload")?;p.exact_fields(private,&[],&[])?;
    let operation=p.field(request,"operationKey")?;let operation=p.string_value(operation)?;
    if operation.start==operation.end||operation.end-operation.start>128{return None;}
    Some(FixedReaderMetadataMatch{withhold_dispatch_ack,callback,open,phase,operation,promise,error})
}
#[cfg(test)]
mod tests {
  use super::*;
  struct Input(&'static str);
  impl ReaderTestBorrowedInput for Input {
    fn units_len(&self)->usize{self.0.len()}
    fn ascii_unit(&self,i:usize)->Option<u8>{self.0.as_bytes().get(i).copied()}
    fn origin_is_loaded_root(&self)->bool{false}
    fn origin_matches_ascii(&self,_:&str)->bool{false}
  }
  #[test]
  fn real_borrowed_grammar_requires_complete_input_and_unique_identity_fields() {
    let valid=Input(r#"{"cmd":"dispatch_format_operation","__TAURI_INVOKE_KEY__":"actual-key","payload":{"request":{"readerTestBarrier":{"phase":"afterInitial"}},"onEvent":"__CHANNEL__:42"}}"#);
    assert_eq!(channel_callback(&valid,"actual-key","dispatch_format_operation"),Some(42));
    assert_eq!(channel_callback(&valid,"foreign-key","dispatch_format_operation"),None);
    let duplicate=Input(r#"{"cmd":"dispatch_format_operation","cmd":"other","__TAURI_INVOKE_KEY__":"actual-key","payload":{"request":{"readerTestBarrier":{}},"onEvent":"__CHANNEL__:42"}}"#);
    assert_eq!(channel_callback(&duplicate,"actual-key","dispatch_format_operation"),None);
    let trailing=Input(r#"{"cmd":"dispatch_format_operation","__TAURI_INVOKE_KEY__":"actual-key","payload":{"request":{"readerTestBarrier":{}},"onEvent":"__CHANNEL__:42"}} null"#);
    assert_eq!(channel_callback(&trailing,"actual-key","dispatch_format_operation"),None);
    let ordinary=Input(r#"{"cmd":"dispatch_format_operation","__TAURI_INVOKE_KEY__":"actual-key","payload":{"request":{"readerTestBarrier":null},"onEvent":"__CHANNEL__:42"}}"#);
    assert_eq!(channel_callback(&ordinary,"actual-key","dispatch_format_operation"),None);
  }
  #[test]
  fn actual_reader_input_requires_canonical_phase_and_exact_borrowed_opening_id(){
    let valid=Input(r#"{"cmd":"dispatch_format_operation","__TAURI_INVOKE_KEY__":"actual-key","payload":{"request":{"operationKey":"parquet.inspect","target":{"kind":"opening","openRequestId":"open-actual-0001"},"privatePayload":{},"readerTestBarrier":"beforeFinal"},"onEvent":"__CHANNEL__:42"}}"#);
    let matched=reader_input(&valid,"actual-key","dispatch_format_operation").expect("real Rust wire phase is a string");
    assert_eq!(matched.callback,42);assert!(matched.matches_open(&valid,"open-actual-0001"));assert!(!matched.matches_open(&valid,"open-foreign-0001"));assert_eq!(matched.phase,tauri_runtime_wry::wry::native_reader_test::ReaderTestPhase::BeforeFinal);
    let wrong=Input(r#"{"cmd":"dispatch_format_operation","__TAURI_INVOKE_KEY__":"actual-key","payload":{"request":{"target":{"kind":"opening","openRequestId":"open-actual-0001"},"readerTestBarrier":{"phase":"beforeFinal"}},"onEvent":"__CHANNEL__:42"}}"#);
    assert!(reader_input(&wrong,"actual-key","dispatch_format_operation").is_none());
    let duplicate=Input(r#"{"cmd":"dispatch_format_operation","__TAURI_INVOKE_KEY__":"actual-key","payload":{"request":{"target":{"kind":"opening","openRequestId":"open-actual-0001","openRequestId":"open-foreign-0001"},"readerTestBarrier":"beforeFinal"},"onEvent":"__CHANNEL__:42"}}"#);
    assert!(reader_input(&duplicate,"actual-key","dispatch_format_operation").is_none());
  }

  #[test]
  fn fixed_metadata_profile_borrows_only_existing_empty_open_wire_shape(){
    let valid=Input(r#"{"cmd":"dispatch_format_operation","callback":11,"error":12,"__TAURI_INVOKE_KEY__":"actual-key","payload":{"request":{"operationKey":"parquet.open","target":{"kind":"opening","openRequestId":"open-real"},"privatePayload":{},"readerTestBarrier":"afterData"},"onEvent":"__CHANNEL__:42"},"options":{"customProtocolIpcBlocked":true}}"#);
    let matched=fixed_metadata_input(&valid,"actual-key","dispatch_format_operation").unwrap();assert!(matched.matches_open(&valid,"open-real"));assert!(matched.matches_operation(&valid,"parquet.open"));assert!(!matched.matches_operation(&valid,"other.open"));assert_eq!(matched.callback(),42);assert_eq!(matched.promise,11);assert_eq!(matched.error,12);assert_eq!(matched.phase(),Some(tauri_runtime_wry::wry::native_reader_test::ReaderTestPhase::AfterData));
    let payload=Input(r#"{"cmd":"dispatch_format_operation","callback":11,"error":12,"__TAURI_INVOKE_KEY__":"actual-key","payload":{"request":{"operationKey":"parquet.open","target":{"kind":"opening","openRequestId":"open-real"},"privatePayload":{"unfunded":[]},"readerTestBarrier":"afterData"},"onEvent":"__CHANNEL__:42"}}"#);assert!(fixed_metadata_input(&payload,"actual-key","dispatch_format_operation").is_none());
    let headers=Input(r#"{"cmd":"dispatch_format_operation","callback":11,"error":12,"__TAURI_INVOKE_KEY__":"actual-key","payload":{"request":{"operationKey":"parquet.open","target":{"kind":"opening","openRequestId":"open-real"},"privatePayload":{},"readerTestBarrier":"afterData"},"onEvent":"__CHANNEL__:42"},"options":{"headers":{"new":"allocation"}}}"#);assert!(fixed_metadata_input(&headers,"actual-key","dispatch_format_operation").is_none());
  }

}

#[cfg(test)]
mod normal_metadata_tests {
    use super::*;
    struct Input(&'static str);
    impl ReaderTestBorrowedInput for Input {
        fn units_len(&self)->usize{self.0.len()}
        fn ascii_unit(&self,index:usize)->Option<u8>{self.0.as_bytes().get(index).copied()}
        fn origin_is_loaded_root(&self)->bool{false}
        fn origin_matches_ascii(&self,_:&str)->bool{false}
    }
    #[test]
    fn fixed_metadata_normal_open_is_independent_of_test_barrier(){
        for text in [
            r#"{"cmd":"dispatch_format_operation","callback":11,"error":12,"__TAURI_INVOKE_KEY__":"actual-key","payload":{"request":{"operationKey":"parquet.open","target":{"kind":"opening","openRequestId":"open-real"},"privatePayload":{}},"onEvent":"__CHANNEL__:42"}}"#,
            r#"{"cmd":"dispatch_format_operation","callback":11,"error":12,"__TAURI_INVOKE_KEY__":"actual-key","payload":{"request":{"operationKey":"parquet.open","target":{"kind":"opening","openRequestId":"open-real"},"privatePayload":{},"readerTestBarrier":null},"onEvent":"__CHANNEL__:42"}}"#,
        ] {
            let input=Input(text);let found=fixed_metadata_input(&input,"actual-key","dispatch_format_operation").unwrap();
            assert_eq!(found.phase(),None);assert_eq!(found.callback(),42);assert_eq!((found.promise,found.error),(11,12));assert!(found.matches_open(&input,"open-real"));assert!(found.matches_operation(&input,"parquet.open"));
            assert!(reader_input(&input,"actual-key","dispatch_format_operation").is_none(),"the old barrier branch retains its own strict grammar");
            assert!(fixed_metadata_input(&input,"foreign-key","dispatch_format_operation").is_none());
        }
    }
}

/// Borrowed view of the real Controller's stored full echo, never an owned DTO
/// materialized from WebView bytes. Its complete finite grammar compares every
/// byte/integer/field before Task-only release finance can open.
pub(crate) struct FixedReaderReleaseMatch { job:Span,reached:Span,pub(crate) promise:u32,pub(crate) error:u32,pub(crate) abort:bool }
impl FixedReaderReleaseMatch {
 pub(crate) fn matches_job(&self,input:&dyn ReaderTestBorrowedInput,actual:&str)->bool{Parser{input,at:0}.equals(self.job,actual)}
 pub(crate) fn matches_echo(&self,input:&dyn ReaderTestBorrowedInput,actual:tauri_runtime_wry::wry::native_reader_test_channel_source::ReaderTestEchoView<'_>)->bool{
  let mut p=Parser{input,at:0};
  let matches=(||{
   let correlations=p.field(self.reached,"correlation")?;p.at=correlations.start;p.eat(b'[')?;
   for (index,bytes) in actual.correlation.iter().enumerate(){if index!=0{p.eat(b',')?;}p.byte_array(bytes)?;}
   p.eat(b']')?;if p.at!=correlations.end{return None;}
   for (key,bytes) in [("connectionRevision",actual.connection_revision.as_slice()),("bootstrapDigest",actual.bootstrap_digest.as_slice()),("supplyNonce",actual.supply_nonce.as_slice()),("barrierNonce",actual.barrier_nonce.as_slice()),("rangeOrdinal",actual.range_ordinal.as_slice()),("eventOrdinal",actual.event_ordinal.as_slice()),("holdDeadlineNs",actual.hold_deadline_ns.as_slice())]{let field=p.field(self.reached,key)?;p.at=field.start;p.byte_array(bytes)?;if p.at!=field.end{return None;}}
   let phase=p.field(self.reached,"phase")?;let phase=p.string_value(phase)?;
   if !p.equals(phase,actual.phase.wire_name()){return None;}Some(())
  })();matches.is_some()
 }
}
impl Parser<'_>{
 fn byte_array(&mut self,expected:&[u8])->Option<()>{
  self.eat(b'[')?;for (index,byte) in expected.iter().enumerate(){if index!=0{self.eat(b',')?;}self.ws();let value=self.value(0)?;if self.uint(value)?!=u32::from(*byte){return None;}}self.eat(b']')
 }
}
pub(crate) fn fixed_release_input(input:&dyn ReaderTestBorrowedInput,key:&str,command:&str)->Option<FixedReaderReleaseMatch>{
 if input.units_len()==0||input.units_len()>4096{return None;}
 let mut p=Parser{input,at:0};let root=p.value(0)?;p.ws();if p.at!=input.units_len(){return None;}
 p.exact_fields(root,&["cmd","callback","error","payload","__TAURI_INVOKE_KEY__"],&["options"])?;
 let cmd=p.field(root,"cmd")?;let cmd=p.string_value(cmd)?;if !p.equals(cmd,command){return None;}
 let secret=p.field(root,"__TAURI_INVOKE_KEY__")?;let secret=p.string_value(secret)?;if !p.equals(secret,key){return None;}
 let promise=p.field(root,"callback")?;let promise=p.uint(promise)?;let error=p.field(root,"error")?;let error=p.uint(error)?;
 if let Some(options)=p.field(root,"options"){
  p.exact_fields(options,&[],&["headers","customProtocolIpcBlocked"])?;
  if let Some(headers)=p.field(options,"headers"){p.exact_fields(headers,&[],&[])?;}
  if let Some(blocked)=p.field(options,"customProtocolIpcBlocked"){if !p.equals(blocked,"true")&&!p.equals(blocked,"false"){return None;}}
 }
 let payload=p.field(root,"payload")?;p.exact_fields(payload,&["request"],&[])?;
 let request=p.field(payload,"request")?;p.exact_fields(request,&["jobId","reached"],&["abort"])?;
 let job=p.field(request,"jobId")?;let job=p.string_value(job)?;if job.start==job.end||job.end-job.start>96{return None;}
 let reached=p.field(request,"reached")?;
 p.exact_fields(reached,&["correlation","connectionRevision","phase","bootstrapDigest","supplyNonce","barrierNonce","rangeOrdinal","eventOrdinal","holdDeadlineNs"],&[])?;
 let abort=match p.field(request,"abort"){None=>false,Some(value) if p.equals(value,"true")=>true,Some(value) if p.equals(value,"false")=>false,_=>return None};
 Some(FixedReaderReleaseMatch{job,reached,promise,error,abort})
}

#[cfg(test)]
mod release_borrowed_tests{
 use super::*;
 use tauri_runtime_wry::wry::native_reader_test_channel_source::{ReaderTestEchoView,ReaderTestPhase};
 struct Input<'a>(&'a str);
 impl ReaderTestBorrowedInput for Input<'_>{
  fn units_len(&self)->usize{self.0.len()}
  fn ascii_unit(&self,i:usize)->Option<u8>{self.0.as_bytes().get(i).copied()}
  fn origin_is_loaded_root(&self)->bool{false}
  fn origin_matches_ascii(&self,_:&str)->bool{false}
 }
 const C:[[u8;32];12]=[[1;32];12];const R:[u8;8]=[2;8];const D:[u8;32]=[3;32];
 fn echo()->ReaderTestEchoView<'static>{ReaderTestEchoView{correlation:&C,connection_revision:&R,phase:ReaderTestPhase::BeforeFinal,bootstrap_digest:&D,supply_nonce:&D,barrier_nonce:&D,range_ordinal:&R,event_ordinal:&R,hold_deadline_ns:&R}}
 fn input()->serde_json::Value{serde_json::json!({"cmd":"release_hdfs_reader_test_barrier","callback":11,"error":12,"__TAURI_INVOKE_KEY__":"actual-key","payload":{"request":{"jobId":"job-real","reached":{"correlation":C,"connectionRevision":R,"phase":"beforeFinal","bootstrapDigest":D,"supplyNonce":D,"barrierNonce":D,"rangeOrdinal":R,"eventOrdinal":R,"holdDeadlineNs":R}}}})}
 fn matches(value:&serde_json::Value)->bool{let text=serde_json::to_string(value).unwrap();let input=Input(&text);fixed_release_input(&input,"actual-key","release_hdfs_reader_test_barrier").is_some_and(|m|m.matches_echo(&input,echo()))}
 #[test]
 fn fixed_release_matches_complete_stored_echo_and_default_abort_without_owned_decode(){
  let value=input();let text=serde_json::to_string(&value).unwrap();let input=Input(&text);let m=fixed_release_input(&input,"actual-key","release_hdfs_reader_test_barrier").unwrap();
  assert_eq!((m.promise,m.error,m.abort),(11,12,false));assert!(m.matches_job(&input,"job-real"));assert!(!m.matches_job(&input,"job-other"));assert!(m.matches_echo(&input,echo()));
  assert!(fixed_release_input(&input,"foreign-key","release_hdfs_reader_test_barrier").is_none());
 }
 #[test]
 fn fixed_release_full_echo_compares_every_correlation_and_other_byte(){
  for row in 0..12{for column in 0..32{let mut v=input();v["payload"]["request"]["reached"]["correlation"][row][column]=serde_json::json!(4);assert!(!matches(&v));}}
  for (key,len) in [("connectionRevision",8),("bootstrapDigest",32),("supplyNonce",32),("barrierNonce",32),("rangeOrdinal",8),("eventOrdinal",8),("holdDeadlineNs",8)]{for index in 0..len{let mut v=input();v["payload"]["request"]["reached"][key][index]=serde_json::json!(4);assert!(!matches(&v));}}
  let mut v=input();v["payload"]["request"]["reached"]["phase"]=serde_json::json!("afterData");assert!(!matches(&v));
 }
 #[test]
 fn fixed_release_rejects_unknown_duplicate_fractional_and_extra_array_fields(){
  let mut v=input();v["payload"]["request"]["unpaid"]=serde_json::json!([]);assert!(!matches(&v));
  let mut v=input();v["payload"]["request"]["reached"]["eventOrdinal"][0]=serde_json::json!(2.0);assert!(!matches(&v));
  let mut v=input();v["payload"]["request"]["reached"]["eventOrdinal"].as_array_mut().unwrap().push(serde_json::json!(2));assert!(!matches(&v));
  let text=serde_json::to_string(&input()).unwrap().replace("\"jobId\":\"job-real\"","\"jobId\":\"job-real\",\"jobId\":\"job-other\"");assert!(fixed_release_input(&Input(&text),"actual-key","release_hdfs_reader_test_barrier").is_none());
 }
}

#[cfg(test)]
mod withheld_ack_input_tests{
 use super::*;
 struct Input(String);
 impl ReaderTestBorrowedInput for Input{fn units_len(&self)->usize{self.0.len()}fn ascii_unit(&self,i:usize)->Option<u8>{self.0.as_bytes().get(i).copied()}}
 fn input(selector:&str)->Input{Input(format!(r#"{{"cmd":"dispatch_format_operation","callback":11,"error":12,"__TAURI_INVOKE_KEY__":"actual-key","payload":{{"request":{{"operationKey":"parquet.open","target":{{"kind":"opening","openRequestId":"open-real"}},"privatePayload":{{}},{selector}}},"onEvent":"__CHANNEL__:42"}}}}"#))}
 #[test]
 fn c2_isolation_is_one_exact_phase_and_excludes_withheld_ack(){
  let value=input(r#""readerTestBarrier":"c2Isolation""#);
  let matched=fixed_metadata_input(&value,"actual-key","dispatch_format_operation").unwrap();
  assert_eq!(matched.phase(),Some(tauri_runtime_wry::wry::native_reader_test::ReaderTestPhase::C2Isolation));
  assert!(matched.matches_open(&value,"open-real"));
  for selector in [
   r#""readerTestBarrier":"c2isolation""#,
   r#""readerTestBarrier":"c2Isolation","readerTestWithholdDispatchAck":true"#,
  ]{
   assert!(fixed_metadata_input(&input(selector),"actual-key","dispatch_format_operation").is_none());
  }
 }
 #[test]
 fn explicit_withheld_ack_is_independent_and_borrowed_before_owned_decode(){
  let value=input(r#""readerTestWithholdDispatchAck":true"#);let m=fixed_metadata_input(&value,"actual-key","dispatch_format_operation").unwrap();
  assert!(m.withhold_dispatch_ack());assert!(m.phase().is_none());assert!(m.matches_open(&value,"open-real"));
  let mixed=input(r#""readerTestWithholdDispatchAck":true,"readerTestBarrier":"afterInitial""#);
  assert!(fixed_metadata_input(&mixed,"actual-key","dispatch_format_operation").is_none());
  let wrong=input(r#""readerTestWithholdDispatchAck":"true""#);
  assert!(fixed_metadata_input(&wrong,"actual-key","dispatch_format_operation").is_none());
  let ordinary=input(r#""readerTestWithholdDispatchAck":false"#);
  assert!(!fixed_metadata_input(&ordinary,"actual-key","dispatch_format_operation").unwrap().withhold_dispatch_ack());
 }
}
