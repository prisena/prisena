// Illustrative state/ports only. This does not validate Tauri or NSSavePanel.
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { I18nProvider } from "../../src/i18n";
import { PerformanceCaptureButton } from "../../src/components/workbench/PerformanceCaptureButton";
import { PerformanceCaptureClient } from "../../src/api/performanceCapture";
import type { PerformanceCapturePreviewV1, PerformanceCaptureStateView } from "../../src/generated/wire/types";
import "../../src/styles.css";

const params=new URLSearchParams(location.search);
const theme=params.get("theme") === "system" ? (matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light") : params.get("theme") === "light" ? "light" : "dark";
document.documentElement.dataset.theme=theme;
document.documentElement.style.colorScheme=theme;
document.body.style.cssText="height:auto;overflow:auto;padding:20px";
const report=document.querySelector<HTMLPreElement>("#report")!;
const token="a".repeat(32);
let seq=1,generation=0,ticket=0;
let state:PerformanceCaptureStateView={stateSequence:seq,captureGeneration:0,phase:"off",stderrMode:false,recordedHere:false,extendUntilJobsSettle:false,recordingAvailable:true,watchingAvailable:true,frozenRecords:0};
const coverage={workerTailUnavailable:1,skippedEntries:36,skippedEntriesSaturated:false,reportOmittedRows:28,summaryOmittedRows:60,rateLimited:3,quotaExceeded:4,invalid:0,duplicate:0,localOverflow:2,afterCutoff:1,otherOwnerRecords:0,identityOverflow:0,missingSegments:1,closedRealms:0,missingFinal:0,projectionOmitted:0,exportOmitted:0,outsideWindow:0,unalignedWindow:0};
const preview:PerformanceCapturePreviewV1={recordCount:55,unplacedCount:12,unalignedCount:1,beforeCaptureCount:2,coverage,unavailable:["physicalWebContentMemory","windowOcclusion","reactRenderDuration"],summary:"Prisena local performance capture\nIllustrative browser fixture only.\n",report:Array.from({length:55},(_,i)=>({realm:i%3===0?"worker":"webview",operation:"query",partial:i%3===0?2:undefined,maxBytes:i%3===0?123456:undefined,maxCalls:i%3===0?3:undefined,stage:i%3===0?"querySpill":i%2?"reactRenderActual":"inputHandlerDelay",code:i%2?"profilerEditorProjectionNestedUpdate":"actionDocument",variant:"ordinary",count:7,failed:1,canceled:0,medianUs:3000+i,maxUs:15000+i}))};
let exported=0;let copied="";
Object.defineProperty(navigator,"clipboard",{configurable:true,value:{writeText:async(text:string)=>{copied=text;}}});
const client=new PerformanceCaptureClient({
 async invoke(command,args){const request=args instanceof Uint8Array?JSON.parse(new TextDecoder().decode(args)) as Record<string,unknown>:{};
  if(command==="performance_capture_state")return state;
  if(command==="performance_clock_probe")return{captureGeneration:request.captureGeneration,ticket:++ticket,hostReceiveUs:0,hostSendUs:0};
  if(command==="submit_performance_segment")return{disposition:"accepted",acceptedRecords:0,droppedRecords:0};
  if(command==="control_performance_capture"){
   seq++;const action=request.action;
   if(action==="record"||action==="watch"){generation++;state={...state,stateSequence:seq,captureGeneration:generation,phase:action==="record"?"recording":"watching",recordedHere:true,extendUntilJobsSettle:request.extendUntilJobsSettle===true,captureToken:undefined,endReason:undefined};}
   else if(action==="saveWatch"){state={...state,stateSequence:seq,captureToken:token,endReason:"watchingSnapshot",frozenRecords:55};}
   else if(action==="discard"){state={...state,stateSequence:seq,captureToken:undefined,endReason:undefined,frozenRecords:0};}
   else if(action==="stop"){state={...state,stateSequence:seq,phase:"off",recordedHere:false,captureToken:token,endReason:"manual",frozenRecords:55};}
   return state;
  }
  if(command==="preview_performance_capture")return preview;
  if(command==="export_performance_capture"){if(Object.keys(request).join()!=="captureToken")throw new Error("unexpected export authority");exported++;return"canceled";}
  throw new Error("unexpected command");
 },async listen(){return()=>undefined;},now:()=>performance.now(),timer:(callback,delay)=>setTimeout(callback,delay),cancelTimer:handle=>clearTimeout(handle),
});
await client.start();
createRoot(document.querySelector("#fixture")!).render(<StrictMode><I18nProvider locale="en"><PerformanceCaptureButton client={client}/></I18nProvider></StrictMode>);
const settle=async()=>{await new Promise(resolve=>requestAnimationFrame(resolve));await new Promise(resolve=>requestAnimationFrame(resolve));};
const results:string[]=[];
const check=(condition:boolean,message:string)=>{if(!condition)throw new Error(message);results.push(`PASS ${message}`);};
const click=async(text:string)=>{const button=[...document.querySelectorAll<HTMLButtonElement>("button")].find(b=>b.textContent?.trim()===text);if(!button)throw new Error(`missing button ${text}`);button.click();await settle();};
try{
 await settle();await click("Performance");check(document.querySelector("dialog")?.open===true,"ordinary entry opens modal");
 await click("Start Watching");check(client.snapshot().phase==="watching","explicit Watching starts");
 await click("Save last 30 seconds");check(client.snapshot().phase==="watching"&&client.snapshot().frozenRecords===55,"Frozen and Watching coexist");
 check(document.querySelectorAll("tbody tr").length===40,"report is paged at forty rows");
 await click("Next");check(document.querySelectorAll("tbody tr").length===15,"second page contains remaining rows");await click("Previous");
 await click("Copy summary");check(copied===preview.summary,"copy uses the bounded prefetched summary");
 await click("Export JSON…");check(exported===1&&client.snapshot().captureToken===token&&client.snapshot().phase==="watching","canceled export retains Frozen and Watching");
 await click("Discard capture");check(client.snapshot().phase==="watching"&&!client.snapshot().captureToken,"discard does not stop Watching");
 await click("Save last 30 seconds");
 check(document.querySelector("dialog")!.scrollWidth<=document.querySelector("dialog")!.clientWidth,"minimum window has no horizontal dialog overflow");
 check([...document.querySelectorAll("tbody tr")].every(r=>r.textContent?.includes("Unavailable")),"small samples do not fabricate p95");
 for(const [index,reason] of (["manual","deadline","jobsSettled","extensionLimit","watchingSnapshot"] as const).entries()){
  await click("Close");
  state={...state,stateSequence:++seq,captureGeneration:0,phase:"off",recordedHere:false,captureToken:(index+11).toString(16).repeat(32),endReason:reason};
  client.apply(state);await settle();
  const explicit=reason==="manual"||reason==="watchingSnapshot";
  check(document.querySelector("dialog")!.open===explicit,`Host ${reason} ${explicit?"opens":"does not open"} preview`);
  check(Boolean(document.querySelector('[aria-live="polite"]')!.textContent)===!explicit,`Host ${reason} has the correct live announcement`);
  if(!explicit)await click("Performance · Ready to preview");
 }
 report.textContent=results.join("\n");report.dataset.result="passed";
}catch(error){report.textContent=results.join("\n")+`\nFAIL ${String(error)}`;report.dataset.result="failed";}
