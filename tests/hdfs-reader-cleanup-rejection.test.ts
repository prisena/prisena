import { expect, test } from "bun:test";
import { runFormatJob } from "../src/api/formatOperation";
import type { FormatJobEvent, HdfsReaderTestWithheldAckRejection } from "../src/generated/wire/types";
const code="hdfsReaderTestPostSubmittedWithheldAck" as const;
function rejection():HdfsReaderTestWithheldAckRejection {
 const word:HdfsReaderTestWithheldAckRejection["releasedRequestOrdinal"]=[255,255,255,255,255,255,255,255];
 return {code,jobId:"job-real",releasedRequestOrdinal:word,succeededObservedBeforeRelease:false,
  originalLiveAtReleasedConfirmation:{live:[word,word,word,word,word,word,word,word,word,word,word,word],admissionClosed:true,accountingFault:true},
  outputGenerations:["unused","retired","unavailable"],hostRunnerJoined:null,lastNativeAliasRetired:null,sourcePhysicalRetired:null,wholeOriginalZero:null};
}
function evidence(cut=true):Extract<FormatJobEvent,{kind:"readerTestEvidence"}>{return {kind:"readerTestEvidence",jobId:"job-real",evidence:{phase:null,availability:"unavailable",correlation:null,connectionRevision:null,bootstrapDigest:null,outcome:null,attemptPlan:null,failureCode:null,counters:null,observation:null,hostReapObserved:false,
 withheldAckCut:cut?{mode:code,nativeSubmittedObserved:true,originalCancelRequested:true,originalLiveAtCut:{bytes:[0,0,0,0,0,0,1,0],kerberosBytes:[0,0,0,0,0,0,0,0],ipcBytes:[0,0,0,0,0,0,0,0],namenodeChannels:0,datanodeAttempts:0,tasks:1,queues:0}}:null}};}
test.each(["completed","failed","canceled"] as const)("typed native cleanup preserves %s and all exact original words",async(kind)=>{
 const native=rejection();const seen:HdfsReaderTestWithheldAckRejection[]=[];
 const promise=runFormatJob(async channel=>{channel.onmessage({kind:"submitted",jobId:"job-real"});channel.onmessage(evidence());
  if(kind==="failed")channel.onmessage({kind,jobId:"job-real",code:"actualFailure"});else channel.onmessage({kind,jobId:"job-real"});throw native;
 },{channel:()=>({onmessage(){}}),readerTest:{phase:null,onReached(){},onEvidence(){},withheldAck:{onRejected:(_code,value)=>seen.push(value)}}});
 await expect(promise).rejects.toBe(native);expect(seen).toEqual([native]);
 expect(seen[0]!.originalLiveAtReleasedConfirmation.live).toHaveLength(12);
 expect(seen[0]!.originalLiveAtReleasedConfirmation.accountingFault).toBe(true);
 expect(seen[0]!.wholeOriginalZero).toBeNull();
});
test.each(["foreignJob","zeroOrdinal","missingCut","noSubmitted","zeroLive","fakeWholeZero","missingTerminal","badByte","legacyString"] as const)("cleanup observation refuses %s without a confirmed callback",async(kind)=>{
 const original=rejection();const zero:HdfsReaderTestWithheldAckRejection["releasedRequestOrdinal"]=[0,0,0,0,0,0,0,0];
 const source:unknown=kind==="foreignJob"?{...original,jobId:"job-other"}:kind==="zeroOrdinal"?{...original,releasedRequestOrdinal:zero}:
  kind==="zeroLive"?{...original,originalLiveAtReleasedConfirmation:{...original.originalLiveAtReleasedConfirmation,live:[zero,...original.originalLiveAtReleasedConfirmation.live.slice(1)]}}:
  kind==="fakeWholeZero"?{...original,wholeOriginalZero:true}:kind==="badByte"?{...original,releasedRequestOrdinal:[256,0,0,0,0,0,0,0]}:kind==="legacyString"?code:original;
 const seen:unknown[]=[];const promise=runFormatJob(async channel=>{
  if(kind!=="noSubmitted"){channel.onmessage({kind:"submitted",jobId:"job-real"});channel.onmessage(evidence(kind!=="missingCut"));if(kind!=="missingTerminal")channel.onmessage({kind:"completed",jobId:"job-real"});}throw source;
 },{channel:()=>({onmessage(){}}),readerTest:{phase:null,onReached(){},onEvidence(){},withheldAck:{onRejected:(_code,value)=>seen.push(value)}}});
 await expect(promise).rejects.toBeDefined();expect(seen).toEqual([]);
});
test("ordinary rejection remains its original value",async()=>{const ordinary="hdfsNativeUnavailable";
 await expect(runFormatJob(async()=>{throw ordinary;},{channel:()=>({onmessage(){}})})).rejects.toBe(ordinary);
});
