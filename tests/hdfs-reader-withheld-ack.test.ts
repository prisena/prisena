import { expect, test } from "bun:test";
import { dispatchFormatOperation, runFormatJob, type FormatOperationTransport } from "../src/api/formatOperation";
import { createHdfsReaderAcceptanceStore } from "../src/diagnostics/hdfsReaderAcceptance";
import type { FormatJobEvent, HdfsReaderTestSnapshot, HdfsReaderTestWithheldAckCode, HdfsReaderTestWithheldAckRejection } from "../src/generated/wire/types";
const CODE: HdfsReaderTestWithheldAckCode = "hdfsReaderTestPostSubmittedWithheldAck";
const snapshot: HdfsReaderTestSnapshot = { bytes: [0,0,0,0,0,0,4,0], kerberosBytes: [0,0,0,0,0,0,0,0], ipcBytes: [0,0,0,0,0,0,2,0], namenodeChannels:0,datanodeAttempts:0,tasks:1,queues:1 };
function cleanup(): HdfsReaderTestWithheldAckRejection {
 const word: HdfsReaderTestWithheldAckRejection["releasedRequestOrdinal"]=[255,255,255,255,255,255,255,255];
 return {code:CODE,jobId:"job-real",releasedRequestOrdinal:word,succeededObservedBeforeRelease:true,
   originalLiveAtReleasedConfirmation:{live:[word,word,word,word,word,word,word,word,word,word,word,word],admissionClosed:true,accountingFault:false},
   outputGenerations:["retired","retired","retired"],hostRunnerJoined:null,lastNativeAliasRetired:null,sourcePhysicalRetired:null,wholeOriginalZero:null};
}
function evidence(): Extract<FormatJobEvent,{kind:"readerTestEvidence"}> {
  return {kind:"readerTestEvidence",jobId:"job-real",evidence:{phase:null,availability:"unavailable",correlation:null,
    connectionRevision:null,bootstrapDigest:null,outcome:null,failureCode:null,attemptPlan:null,counters:null,observation:null,hostReapObserved:false,
    withheldAckCut:{mode:CODE,nativeSubmittedObserved:true,originalCancelRequested:true,originalLiveAtCut:snapshot}}};
}
test("postSubmitted withheld-ACK preserves actual completed reading and still rejects without claiming a result", async()=>{
 const store=createHdfsReaderAcceptanceStore();expect(store.armWithheldAck()).toBe(true);const run=store.begin("open-real",async<T,>()=>undefined as T)!;
 expect(run.phase).toBeNull();expect(run.withholdDispatchAck).toBe(true);
 const rejection=cleanup();
 const promise=runFormatJob(async(channel)=>{
  channel.onmessage({kind:"submitted",jobId:"job-real"});channel.onmessage(evidence());channel.onmessage({kind:"completed",jobId:"job-real"});
  throw rejection;
 },{channel:()=>({onmessage(){}}),onJob:run.onJob,onReading:run.onReading,
   readerTest:{phase:null,onReached:run.onReached,onEvidence:run.onEvidence,withheldAck:{onRejected:run.onWithheldAckRejected}}});
 await expect(promise).rejects.toBe(rejection);
 expect(store.getSnapshot().run?.reading?.state).toBe("succeeded");
 expect(store.getSnapshot().run?.withheldAckObservation).toBe(rejection);
 expect(()=>run.onWithheldAckRejected(CODE,rejection)).toThrow("Mismatch");
 expect(store.getSnapshot().run?.withheldAckRejected).toBe(CODE);expect(store.getSnapshot().run?.reached).toBeNull();
});
test("no actual Submitted cannot acquire a Job from the native fault code",async()=>{
 const seen:string[]=[];await expect(runFormatJob(async()=>{throw CODE;},{channel:()=>({onmessage(){}}),
  readerTest:{phase:null,onReached(){},onEvidence(){},withheldAck:{onRejected:c=>seen.push(c)}}})).rejects.toBe(CODE);
 expect(seen).toEqual([]);
});
test("independent fault selector sends no fake Reader barrier",async()=>{
 const requests:unknown[]=[];const transport:FormatOperationTransport=async<T,>(_c:string,args?:Record<string,unknown>)=>{
  requests.push(args?.request);return {jobId:"job-real"} as T;};
 await dispatchFormatOperation("parquet.open.v1",{kind:"opening",openRequestId:"open-real"},{},{onmessage(){}},transport,undefined,true);
 expect(requests).toEqual([{operationKey:"parquet.open.v1",target:{kind:"opening",openRequestId:"open-real"},privatePayload:{},readerTestWithholdDispatchAck:true}]);
});
