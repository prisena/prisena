import { StrictMode, useLayoutEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { flushSync } from "react-dom";
import { performanceCaptureClient } from "../../src/api/performanceCapture";
import { enabledPluginPerformanceContext, pluginPerformanceLog } from "../../src/api/pluginPerformance";
import { webviewPerformance } from "../../src/performance/webviewPerformance";
import { PerformanceProfiler, type PerformanceRegion } from "../../src/performance/PerformanceProfiler";
import { REACT_PROFILING } from "../../src/performance/build";
import { measureUiAction, uiActionPerformance } from "../../src/performance/uiActionPerformance";
import { EditorProjectionOwner, EditorProjectionReceiver } from "../../src/performance/editorProjectionPerformance";
import { DataActionButton } from "../../src/components/primitives/DataActionButton";
import { I18nProvider } from "../../src/i18n";
import "../../src/styles.css";

const report=document.querySelector<HTMLPreElement>("#report")!, results:string[]=[];
const check=(ok:boolean,what:string)=>{if(!ok)throw Error(what);results.push(`PASS ${what}`);};
const settle=async()=>{await new Promise(resolve=>requestAnimationFrame(resolve));await new Promise(resolve=>requestAnimationFrame(resolve));};
const regions:PerformanceRegion[]=["Workbench","Document","ResultGrid","Tools","EditorProjection"];
let setProjection:((value:object)=>void)|undefined;
const owner=new EditorProjectionOwner(),receiver=new EditorProjectionReceiver(),entry={},connection=owner.connection(entry);
let shellRenders=0;
const childSetters: Array<() => void>=[];
function ChildOnly(){const [n,setN]=useState(0);childSetters.push(()=>setN(v=>v+1));useLayoutEffect(()=>uiActionPerformance.committed());return <button onClick={event=>measureUiAction("tool",event.nativeEvent,()=>setN(v=>v+1))}>Child-only Tool {n}</button>;}
function ChildOnlyShell(){shellRenders++;return <PerformanceProfiler region="Tools"><ChildOnly/></PerformanceProfiler>;}
function Surfaces(){
 const [revision,setRevision]=useState(0),[snapshot,updateProjection]=useState<object>({});setProjection=updateProjection;
 useLayoutEffect(()=>uiActionPerformance.committed());
 useLayoutEffect(()=>{const token=receiver.committed(snapshot);if(token)owner.committed(entry,snapshot,token);},[snapshot]);
 return <I18nProvider locale="en">{regions.map(region=><PerformanceProfiler key={region} region={region}><section><h2>{region}</h2><div>{revision}</div></section></PerformanceProfiler>)}
 <DataActionButton kind="run" busy={false} disabled={false} title="SENTINEL button text" onInvoke={()=>setRevision(n=>n+1)} />
 <button onClick={event=>measureUiAction("tab",event.nativeEvent,()=>setRevision(n=>n+1))}>Registered tab action</button></I18nProvider>;
}
// Manual browser capture has no native transport; preserve observations for assertions.
performanceCaptureClient.flush=async()=>undefined;
const root=createRoot(document.querySelector("#fixture")!);
try {
 pluginPerformanceLog.setEnabled(false);flushSync(()=>root.render(<StrictMode><ChildOnlyShell/></StrictMode>));await settle();
 const shellBefore=shellRenders;
 pluginPerformanceLog.setCaptureScope(1);pluginPerformanceLog.setEnabled(true);
 document.querySelector<HTMLButtonElement>("button")!.click();await settle();
 check(shellRenders===shellBefore,"Tool child updates without rerendering the profiling wrapper");
 check(REACT_PROFILING ? pluginPerformanceLog.snapshot().records.some(r=>r.stage==="reactRenderActual"&&r.safeCode==="profilerToolsUpdate") : !pluginPerformanceLog.snapshot().records.some(r=>r.stage==="reactRenderActual"),"wrapper mounted Off observes genuine child-only render after On only in profiling build");
 check(pluginPerformanceLog.snapshot().records.some(r=>r.stage==="feedbackCommit"),"child-only Tool action acknowledges its actual local layout commit");
 pluginPerformanceLog.setEnabled(false);document.querySelector<HTMLButtonElement>("button")!.click();await settle();
 pluginPerformanceLog.setEnabled(true);document.querySelector<HTMLButtonElement>("button")!.click();await settle();
 check(REACT_PROFILING ? pluginPerformanceLog.snapshot().records.some(r=>r.stage==="reactRenderActual"&&r.safeCode==="profilerToolsUpdate") : !pluginPerformanceLog.snapshot().records.some(r=>r.stage==="reactRenderActual"),"Off/on child-only render uses the new capture epoch");
 pluginPerformanceLog.clear();
 flushSync(()=>root.render(<StrictMode><Surfaces/></StrictMode>));await settle();
 const records=()=>pluginPerformanceLog.snapshot().records;
 check(REACT_PROFILING ? regions.every(region=>records().some(r=>r.stage==="reactRenderActual"&&r.safeCode===`profiler${region}Mount`)) : records().every(r=>r.stage!=="reactRenderActual"&&r.stage!=="reactRenderBase"),"actual callbacks match explicit build flavor");
 document.querySelector<HTMLButtonElement>(".data-action")?.click();
 const run=[...document.querySelectorAll<HTMLButtonElement>("button")].find(b=>b.title==="SENTINEL button text")!;run.click();await settle();
 check(records().some(r=>r.stage==="actionHandler"&&r.safeCode==="actionExecute"),"actual registered Run handler is measured");
 check(records().some(r=>r.stage==="inputHandlerDelay"&&r.safeCode==="actionExecute"),"same-realm Event timestamp fallback is separate");
 check(records().some(r=>r.stage==="feedbackCommit"),"registered handler uses actual feedback layout commit");
 check(!JSON.stringify(records()).includes("SENTINEL"),"button text is absent from all observation bytes");
 const snapshot={};const build=owner.begin(connection);owner.built(build);
 owner.send(entry,snapshot,build,token=>{receiver.receive(snapshot,token);receiver.receive(snapshot,token);flushSync(()=>setProjection!(snapshot));});await settle();
 check(records().filter(r=>r.stage==="editorProjectionCommit").length===1,"duplicate receipt and StrictMode produce one real projection commit");
 pluginPerformanceLog.setEnabled(false);await settle();run.click();await settle();
 check(records().length===0,"Off immediately stops production handler/render/projection measurements");
 pluginPerformanceLog.setEnabled(true);flushSync(()=>setProjection!({}));await settle();
 check(!records().some(r=>r.stage==="editorProjectionCommit"),"a new capture cannot consume an old projection");
 // Probe real API availability/options without pretending a missing API emitted entries.
 let options:PerformanceObserverInit|undefined;
 const original=PerformanceObserver.prototype.observe;
 PerformanceObserver.prototype.observe=function(value){options=value;return original.call(this,value);};
 webviewPerformance.update(enabledPluginPerformanceContext("job"));
 if(webviewPerformance.environment().eventTiming==="available")check(options?.type==="event"&&(options as PerformanceObserverInit & {durationThreshold?:number})?.durationThreshold===16,"native browser Event Timing observer uses type event and16ms threshold");
 else check(webviewPerformance.environment().eventTiming==="unavailable","missing Event Timing is unavailable");
 webviewPerformance.stop();PerformanceObserver.prototype.observe=original;
 pluginPerformanceLog.setEnabled(false);receiver.cancel();owner.cancel(entry);root.unmount();
 report.textContent=`Build: ${REACT_PROFILING?"profiling":"normal"}\n`+results.join("\n");report.dataset.result="passed";
}catch(error){webviewPerformance.stop();pluginPerformanceLog.setEnabled(false);report.textContent=results.join("\n")+`\nFAIL ${String(error)}`;report.dataset.result="failed";}
