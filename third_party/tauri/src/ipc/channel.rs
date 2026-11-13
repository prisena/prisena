// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

use std::{
    collections::HashMap,
    str::FromStr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
};

#[cfg(not(all(target_os = "macos", feature = "wry")))]
use std::sync::atomic::AtomicUsize;
#[cfg(all(target_os = "macos", feature = "wry"))]
use tauri_runtime_wry::wry::native_reader_test_channel::{
    ReaderTestChannelCounter, ReaderTestIndexLease,
};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{
    Manager, Runtime, State, Webview, command,
    ipc::{CommandArg, CommandItem},
    plugin::{Builder as PluginBuilder, TauriPlugin},
};

use super::{
    CallbackFn, InvokeError, InvokeResponseBody, IpcResponse, Request, Response,
    format_callback::format_raw_js,
};

pub const IPC_PAYLOAD_PREFIX: &str = "__CHANNEL__:";
// TODO: Change this to `channel` in v3
pub const CHANNEL_PLUGIN_NAME: &str = "__TAURI_CHANNEL__";
// TODO: Change this to `plugin:channel|fetch` in v3
pub const FETCH_CHANNEL_DATA_COMMAND: &str = "plugin:__TAURI_CHANNEL__|fetch";
const CHANNEL_ID_HEADER_NAME: &str = "Tauri-Channel-Id";

/// Maximum size a JSON we should send directly without going through the fetch process
// 8192 byte JSON payload runs roughly 2x faster through eval than through fetch on WebView2 v135
const MAX_JSON_DIRECT_EXECUTE_THRESHOLD: usize = 8192;
// 1024 byte payload runs  roughly 30% faster through eval than through fetch on macOS
const MAX_RAW_DIRECT_EXECUTE_THRESHOLD: usize = 1024;

static CHANNEL_COUNTER: AtomicU32 = AtomicU32::new(0);
static CHANNEL_DATA_COUNTER: AtomicU32 = AtomicU32::new(0);

/// Maps a channel id to a pending data that must be send to the JavaScript side via the IPC.
#[derive(Default, Clone)]
pub struct ChannelDataIpcQueue(Arc<Mutex<HashMap<u32, InvokeResponseBody>>>);

/// An IPC channel.
pub struct Channel<TSend = InvokeResponseBody> {
    inner: Option<Arc<ChannelInner>>,
    phantom: std::marker::PhantomData<TSend>,
}

#[cfg(feature = "specta")]
const _: () = {
    #[derive(specta::Type)]
    #[specta(remote = super::Channel)]
    #[allow(dead_code, non_camel_case_types)]
    struct TAURI_CHANNEL<TSend>(std::marker::PhantomData<TSend>);
};

impl<TSend> Clone for Channel<TSend> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            phantom: self.phantom,
        }
    }
}

trait ChannelOnDrop:Send+Sync+'static {fn on_drop(&self);}
impl<F:Fn()+Send+Sync+'static> ChannelOnDrop for F {fn on_drop(&self){self();}}
trait ChannelOnMessage:Send+Sync+'static {fn on_message(&self,body:InvokeResponseBody,index:Option<usize>)->crate::Result<()>;}
impl<F:Fn(InvokeResponseBody,Option<usize>)->crate::Result<()>+Send+Sync+'static> ChannelOnMessage for F {
    fn on_message(&self,body:InvokeResponseBody,index:Option<usize>)->crate::Result<()>{self(body,index)}
}
type OnDropFn=Option<Box<dyn ChannelOnDrop>>;
type OnMessageFn=Box<dyn ChannelOnMessage>;

#[cfg(all(target_os="macos",feature="wry"))]
struct ReaderChannelMessage<R:Runtime>{webview:Webview<R>,callback:CallbackFn}
#[cfg(all(target_os="macos",feature="wry"))]
impl<R:Runtime> ChannelOnMessage for ReaderChannelMessage<R>{
    fn on_message(&self,body:InvokeResponseBody,index:Option<usize>)->crate::Result<()>{
        let webview=&self.webview;let callback_fn=self.callback;let callback_id=callback_fn.0;
        let current_index=index.ok_or(crate::Error::NativeReaderTestChannelUnavailable)?;
        if let Some(interceptor)=&webview.manager.channel_interceptor {
            if interceptor(webview,callback_fn,current_index,&body){return Ok(());}
        }
        match body {
            InvokeResponseBody::Native(body)=>{body.retain_unqualified();return Ok(());}
            InvokeResponseBody::Json(json) if json.len()<MAX_JSON_DIRECT_EXECUTE_THRESHOLD=>{
                webview.eval(format_raw_js(callback_id,format!("{{ message: {json}, index: {current_index} }}")))?;
            }
            InvokeResponseBody::Raw(bytes) if bytes.len()<MAX_RAW_DIRECT_EXECUTE_THRESHOLD=>{
                let json=serde_json::to_string(&bytes)?;
                webview.eval(format_raw_js(callback_id,format!("{{ message: new Uint8Array({json}).buffer, index: {current_index} }}")))?;
            }
            body=>{
                let data_id=CHANNEL_DATA_COUNTER.fetch_add(1,Ordering::Relaxed);
                webview.state::<ChannelDataIpcQueue>().0.lock().unwrap().insert(data_id,body);
                webview.eval(format!("window.__TAURI_INTERNALS__.invoke('{FETCH_CHANNEL_DATA_COMMAND}', null, {{ headers: {{ '{CHANNEL_ID_HEADER_NAME}': '{data_id}' }} }}).then((response) => window.__TAURI_INTERNALS__.runCallback({callback_id}, {{ message: response, index: {current_index} }})).catch(console.error)"))?;
            }
        }
        Ok(())
    }
}
#[cfg(all(target_os="macos",feature="wry"))]
struct ReaderChannelDrop<R:Runtime>{webview:Webview<R>,counter:Arc<ReaderTestChannelCounter>,callback:u32}
#[cfg(all(target_os="macos",feature="wry"))]
impl<R:Runtime> ChannelOnDrop for ReaderChannelDrop<R>{
    fn on_drop(&self){let current=self.counter.current();let _=self.webview.eval(format_raw_js(self.callback,format!("{{ end: true, index: {current} }}")));}
}
// An actual temporary source object, separately paid before its construction.
// Declaration order keeps every new owner free before pending Plan loans drop.
#[cfg(all(target_os="macos",feature="wry"))]
struct ReaderChannelConstruction<R:Runtime>{
    first:Option<Webview<R>>,second:Option<Webview<R>>,counter:Option<Arc<ReaderTestChannelCounter>>,
    channel:Option<Channel<InvokeResponseBody>>,
    binding:Option<tauri_runtime_wry::wry::native_reader_test::ReaderTestBinding>,
    pending:Option<tauri_runtime_wry::wry::native_reader_test_channel_source::ReaderTestChannelPlan>,
}
#[cfg(all(target_os="macos",feature="wry"))]
struct ReaderMetadataCallbackCutWork {channel:Option<Channel<InvokeResponseBody>>}
#[cfg(all(target_os="macos",feature="wry"))]
impl Drop for ReaderMetadataCallbackCutWork {
    fn drop(&mut self){if std::thread::panicking(){std::mem::forget(self.channel.take());}else{drop(self.channel.take());}}
}
#[cfg(all(target_os="macos",feature="wry"))]
struct ReaderChannelConstructionFee<L:tauri_runtime_wry::wry::native_response::NativeResponseLoan>(std::mem::ManuallyDrop<L>);
#[cfg(all(target_os="macos",feature="wry"))]
impl<L:tauri_runtime_wry::wry::native_response::NativeResponseLoan> Drop for ReaderChannelConstructionFee<L>{
    fn drop(&mut self){if std::thread::panicking(){self.0.poison_original();}else{drop(unsafe{std::mem::ManuallyDrop::take(&mut self.0)});}}
}
#[cfg(all(target_os="macos",feature="wry"))]
fn reader_test_paid_label(original:&str)->String{
    let mut bytes=Box::<[u8]>::new_uninit_slice(original.len());
    // The original label is already valid UTF8. Box->Vec->String reuses that
    // exact one previously paid allocation and preserves capacity==len.
    unsafe{
        std::ptr::copy_nonoverlapping(original.as_ptr(),bytes.as_mut_ptr().cast::<u8>(),original.len());
        String::from_utf8_unchecked(bytes.assume_init().into_vec())
    }
}


struct ChannelInner {
    #[cfg(all(target_os = "macos",feature = "wry"))]
    reader_test_binding: super::native_ingress::ReaderTestInvokeBinding,
    #[cfg(all(target_os="macos",feature="wry"))]
    reader_test_census: Option<[std::alloc::Layout;5]>,
    #[cfg(all(target_os="macos",feature="wry"))]
    reader_test_state: std::sync::atomic::AtomicU8,
    #[cfg(all(target_os="macos",feature="wry"))]
    reader_test_source: std::cell::UnsafeCell<Option<tauri_runtime_wry::wry::native_reader_test_channel_source::ReaderTestChannelSource>>,
    id: u32,
    on_message: Option<OnMessageFn>,
    on_drop: OnDropFn,
    #[cfg(all(target_os="macos",feature="wry"))]
    reader_metadata:bool,
    #[cfg(all(target_os = "macos", feature = "wry"))]
    reader_test_counter: Option<Arc<ReaderTestChannelCounter>>,
}

// The private strong owner is consumed outside its allocation. No Weak/raw Arc
// escapes; only the last into_inner winner can run the physical finalizer.
impl<TSend> Drop for Channel<TSend> {
    fn drop(&mut self) {
        let Some(inner) = self.inner.take() else {
            return;
        };
        let Some(inner) = Arc::into_inner(inner) else {
            return;
        };
        // Arc::into_inner has already freed the real header/backing. Destroying
        // callback boxes (and each captured Webview label) happens afterwards.
        inner.finish_after_arc_free();
    }
}
#[cfg(all(target_os="macos",feature="wry"))]
// SAFETY: source slot is written once after complete payment under state CAS,
// published with Release and read after Acquire. The new metadata constructor
// may consume callback owners only with exclusive Arc::get_mut before queueing;
// no shared callback mutation occurs. Final consumption has exclusive ownership
// after actual last Arc free.
unsafe impl Sync for ChannelInner {}
impl ChannelInner {
    fn finish_after_arc_free(self) {
        let ChannelInner {id:_,on_message,on_drop,
            #[cfg(all(target_os="macos",feature="wry"))] reader_test_counter,
            #[cfg(all(target_os="macos",feature="wry"))] reader_test_binding,
            #[cfg(all(target_os="macos",feature="wry"))] reader_test_census:_,
            #[cfg(all(target_os="macos",feature="wry"))] reader_metadata:_,
            #[cfg(all(target_os="macos",feature="wry"))] reader_test_state,
            #[cfg(all(target_os="macos",feature="wry"))] reader_test_source,
        }=self;
        #[cfg(all(target_os="macos",feature="wry"))]
        let ordinary=reader_test_state.load(Ordering::Acquire)==0;
        #[cfg(not(all(target_os="macos",feature="wry")))]
        let ordinary=true;
        if ordinary { if let Some(callback)=&on_drop {callback.on_drop();} }
        // Free both actual closure Boxes, including their independent Webview
        // String capacities, before requesting native End. No placeholder Box.
        drop(on_message);drop(on_drop);
        #[cfg(all(target_os="macos",feature="wry"))]
        {
            drop(reader_test_counter);
            drop(reader_test_binding);
            if let Some(source)=reader_test_source.into_inner() {
                unsafe { source.finish_after_channel_free(); }
            }
        }
    }
}

impl<TSend> Serialize for Channel<TSend> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&format!("{IPC_PAYLOAD_PREFIX}{}", self.inner().id))
    }
}

/// The ID of a channel that was defined on the JavaScript layer.
///
/// Useful when expecting [`Channel`] as part of a JSON object instead of a top-level command argument.
///
/// # Examples
///
/// ```rust
/// use tauri::{ipc::JavaScriptChannelId, Runtime, Webview};
///
/// #[derive(serde::Deserialize)]
/// #[serde(rename_all = "camelCase")]
/// struct Button {
///   label: String,
///   on_click: JavaScriptChannelId,
/// }
///
/// #[tauri::command]
/// fn add_button<R: Runtime>(webview: Webview<R>, button: Button) {
///   let channel = button.on_click.channel_on(webview);
///   channel.send("clicked").unwrap();
/// }
/// ```
pub struct JavaScriptChannelId(pub(crate) CallbackFn);

impl FromStr for JavaScriptChannelId {
    type Err = &'static str;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.strip_prefix(IPC_PAYLOAD_PREFIX)
            .ok_or("invalid channel string")
            .and_then(|id| id.parse().map_err(|_| "invalid channel ID"))
            .map(|id| Self(CallbackFn(id)))
    }
}

impl JavaScriptChannelId {
    /// Construct the exact named native Channel from genuine original early
    /// payment. No component gate or identifier supplies financial authority.
    /// # Safety
    /// Caller is on the actual authorized borrowed UI-input stack, has the
    /// same original pending Task scope, and its binder can mint ONLY that real
    /// source's matching native UI capsule. Unknown runtime remains refused.
    #[cfg(all(target_os="macos",feature="wry"))]
    #[doc(hidden)]
    pub unsafe fn reader_test_channel_on_prepaid<R,P,C,F>(&self,webview:&Webview<R>,payer:P,scope:C,bind:F)->crate::Result<Channel<InvokeResponseBody>>
    where R:Runtime,P:tauri_runtime_wry::wry::native_response::NativeResponsePayer,
        C:tauri_runtime_wry::wry::native_reader_test_channel_source::ReaderTestChannelScope,
        F:FnOnce(&mut Option<tauri_runtime_wry::wry::native_reader_test::ReaderTestBinding>)->Result<(),tauri_runtime_wry::wry::native_response::NativeResponseError> {
        unsafe{self.reader_test_channel_on_prepaid_inner(webview,payer,scope,bind,None)}
    }
    /// Finite fixed metadata Channel: same source, with independent pre-ACK
    /// Promise storage. No ordinary resolver or macro async Task is constructed.
    /// # Safety
    /// Same authorization/payment contract as reader_test_channel_on_prepaid;
    /// promise/error must come from that exact borrowed native input.
    #[cfg(all(target_os="macos",feature="wry"))]
    #[doc(hidden)]
    pub unsafe fn reader_metadata_channel_on_prepaid<R,P,C,F>(&self,webview:&Webview<R>,promise:u32,error:u32,payer:P,scope:C,bind:F)->crate::Result<Channel<InvokeResponseBody>>
    where R:Runtime,P:tauri_runtime_wry::wry::native_response::NativeResponsePayer,
        C:tauri_runtime_wry::wry::native_reader_test_channel_source::ReaderTestChannelScope,
        F:FnOnce(&mut Option<tauri_runtime_wry::wry::native_reader_test::ReaderTestBinding>)->Result<(),tauri_runtime_wry::wry::native_response::NativeResponseError>{
        use tauri_runtime_wry::wry::native_response::NativeResponseLoan;
        let _cut_fee=ReaderChannelConstructionFee(std::mem::ManuallyDrop::new(payer.reserve(std::alloc::Layout::new::<ReaderMetadataCallbackCutWork>(),0).map_err(|_|crate::Error::NativeReaderTestChannelUnavailable)?));
        #[cfg(feature="native-reader-test-oracle")]
        _cut_fee.0.observe_constructor(tauri_runtime_wry::wry::native_response::NativeConstructorObservation::NonHeapSpan{layout:std::alloc::Layout::new::<ReaderMetadataCallbackCutWork>()});
        let mut work=ReaderMetadataCallbackCutWork{channel:None};
        work.channel=Some(unsafe{self.reader_test_channel_on_prepaid_inner(webview,payer,scope,bind,Some((promise,error)))}?);
        // The genuine native gate and source are already committed, while the
        // actual new Inner has no external alias. No WB/funding/finance lock is
        // held here: these real callback/Window/global-route drops can reenter.
        work.channel.as_mut().ok_or(crate::Error::NativeReaderTestChannelUnavailable)?.detach_reader_metadata_ordinary_routes()?;
        work.channel.take().ok_or(crate::Error::NativeReaderTestChannelUnavailable)
    }
    #[cfg(all(target_os="macos",feature="wry"))]
    unsafe fn reader_test_channel_on_prepaid_inner<R,P,C,F>(&self,webview:&Webview<R>,payer:P,scope:C,bind:F,reply:Option<(u32,u32)>)->crate::Result<Channel<InvokeResponseBody>>
    where R:Runtime,P:tauri_runtime_wry::wry::native_response::NativeResponsePayer,
        C:tauri_runtime_wry::wry::native_reader_test_channel_source::ReaderTestChannelScope,
        F:FnOnce(&mut Option<tauri_runtime_wry::wry::native_reader_test::ReaderTestBinding>)->Result<(),tauri_runtime_wry::wry::native_response::NativeResponseError>{
        use std::alloc::Layout;
        use tauri_runtime_wry::wry::native_reader_test_channel_source::ReaderTestChannelPlan;
        if std::any::TypeId::of::<R>()!=std::any::TypeId::of::<crate::Wry>(){return Err(crate::Error::NativeReaderTestChannelUnavailable);}
        // The real temporary object is independent from every future heap
        // destination. Its owner is created only after this exact source quote.
        let _temporary_fee=ReaderChannelConstructionFee(std::mem::ManuallyDrop::new(payer.reserve(Layout::new::<ReaderChannelConstruction<R>>(),0).map_err(|_|crate::Error::NativeReaderTestChannelUnavailable)?));
        #[cfg(feature="native-reader-test-oracle")]
        {
            use tauri_runtime_wry::wry::native_response::NativeResponseLoan;
            _temporary_fee.0.observe_constructor(tauri_runtime_wry::wry::native_response::NativeConstructorObservation::NonHeapSpan{layout:Layout::new::<ReaderChannelConstruction<R>>()});
        }

        let arc=Layout::new::<[usize;2]>().extend(Layout::new::<ChannelInner>()).map_err(|_|crate::Error::NativeReaderTestChannelUnavailable)?.0.pad_to_align();
        let label=Layout::array::<u8>(webview.webview.label.len()).map_err(|_|crate::Error::NativeReaderTestChannelUnavailable)?;
        let census=[arc,Layout::new::<ReaderChannelMessage<R>>(),Layout::new::<ReaderChannelDrop<R>>(),label,label];
        let pending=unsafe{match reply{
            Some((promise,error))=>ReaderTestChannelPlan::prepare_metadata(self.0.0,promise,error,census,payer,scope),
            None=>ReaderTestChannelPlan::prepare(self.0.0,census,payer,scope),
        }}.map_err(|_|crate::Error::NativeReaderTestChannelUnavailable)?;
        let mut work=ReaderChannelConstruction{first:None,second:None,counter:None,channel:None,binding:None,pending:Some(pending)};
        // Every unique nested destination and native/control/fee/UTF16 body is
        // now already paid, before any String/Box/Arc/counter/native retain.
        #[cfg(feature="native-reader-test-oracle")]
        work.pending.as_ref().expect("paid plan").observe_capture(3,tauri_runtime_wry::wry::native_response::NativeConstructorObservation::Begin{layout:census[3]});
        work.first=Some(webview.clone_reader_test_with_paid_label(reader_test_paid_label(&webview.webview.label)));
        #[cfg(feature="native-reader-test-oracle")]
        {
            work.pending.as_ref().expect("paid plan").observe_capture(3,tauri_runtime_wry::wry::native_response::NativeConstructorObservation::Bind{pointer:work.first.as_ref().expect("actual first label").webview.label.as_ptr() as usize,layout:census[3]});
            work.pending.as_ref().expect("paid plan").observe_capture(4,tauri_runtime_wry::wry::native_response::NativeConstructorObservation::Begin{layout:census[4]});
        }
        work.second=Some(webview.clone_reader_test_with_paid_label(reader_test_paid_label(&webview.webview.label)));
        #[cfg(feature="native-reader-test-oracle")]
        {
            work.pending.as_ref().expect("paid plan").observe_capture(4,tauri_runtime_wry::wry::native_response::NativeConstructorObservation::Bind{pointer:work.second.as_ref().expect("actual second label").webview.label.as_ptr() as usize,layout:census[4]});
            let layout=Layout::new::<[usize;2]>().extend(Layout::new::<ReaderTestChannelCounter>()).expect("actual counter").0.pad_to_align();
            work.pending.as_ref().expect("paid plan").observe_counter(tauri_runtime_wry::wry::native_response::NativeConstructorObservation::Begin{layout});
        }
        work.counter=Some(Arc::new(ReaderTestChannelCounter::ordinary()));
        #[cfg(feature="native-reader-test-oracle")]
        {
            let (layout,offset)=Layout::new::<[usize;2]>().extend(Layout::new::<ReaderTestChannelCounter>()).expect("actual counter");
            work.pending.as_ref().expect("paid plan").observe_counter(tauri_runtime_wry::wry::native_response::NativeConstructorObservation::Bind{pointer:Arc::as_ptr(work.counter.as_ref().expect("actual counter")) as usize-offset,layout:layout.pad_to_align()});
            work.pending.as_ref().expect("paid plan").observe_capture(1,tauri_runtime_wry::wry::native_response::NativeConstructorObservation::Begin{layout:census[1]});
        }

        let on_message:OnMessageFn=Box::new(ReaderChannelMessage{webview:work.first.take().ok_or(crate::Error::NativeReaderTestChannelUnavailable)?,callback:self.0});
        #[cfg(feature="native-reader-test-oracle")]
        {
            work.pending.as_ref().expect("paid plan").observe_capture(1,tauri_runtime_wry::wry::native_response::NativeConstructorObservation::Bind{pointer:std::ptr::from_ref(&*on_message).cast::<()>() as usize,layout:census[1]});
            work.pending.as_ref().expect("paid plan").observe_capture(2,tauri_runtime_wry::wry::native_response::NativeConstructorObservation::Begin{layout:census[2]});
        }
        let on_drop:OnDropFn=Some(Box::new(ReaderChannelDrop{webview:work.second.take().ok_or(crate::Error::NativeReaderTestChannelUnavailable)?,counter:Arc::clone(work.counter.as_ref().ok_or(crate::Error::NativeReaderTestChannelUnavailable)?),callback:self.0.0}));
        #[cfg(feature="native-reader-test-oracle")]
        {
            work.pending.as_ref().expect("paid plan").observe_capture(2,tauri_runtime_wry::wry::native_response::NativeConstructorObservation::Bind{pointer:std::ptr::from_ref(&**on_drop.as_ref().expect("actual drop Box")).cast::<()>() as usize,layout:census[2]});
            work.pending.as_ref().expect("paid plan").observe_capture(0,tauri_runtime_wry::wry::native_response::NativeConstructorObservation::Begin{layout:census[0]});
        }
        work.channel=Some(Channel{inner:Some(Arc::new(ChannelInner{
            id:self.0.0,on_message:Some(on_message),on_drop,reader_metadata:reply.is_some(),reader_test_counter:work.counter.take(),
            reader_test_binding:super::native_ingress::ReaderTestInvokeBinding::new(None),reader_test_census:Some(census),
            reader_test_state:std::sync::atomic::AtomicU8::new(1),reader_test_source:std::cell::UnsafeCell::new(None),
        })),phantom:Default::default()});
        #[cfg(feature="native-reader-test-oracle")]
        {
            let offset=Layout::new::<[usize;2]>().extend(Layout::new::<ChannelInner>()).expect("actual Inner").1;
            work.pending.as_ref().expect("paid plan").observe_capture(0,tauri_runtime_wry::wry::native_response::NativeConstructorObservation::Bind{pointer:Arc::as_ptr(work.channel.as_ref().expect("actual Channel").inner.as_ref().expect("actual Inner")) as usize-offset,layout:census[0]});
        }
        bind(&mut work.binding).map_err(|_|crate::Error::NativeReaderTestChannelUnavailable)?;
        let inner=work.channel.as_ref().ok_or(crate::Error::NativeReaderTestChannelUnavailable)?.inner();
        let made=unsafe{ReaderTestChannelPlan::commit_in_place(&mut work.pending,&mut work.binding,inner.reader_test_counter.as_ref().ok_or(crate::Error::NativeReaderTestChannelUnavailable)?)}.map_err(|_|crate::Error::NativeReaderTestChannelUnavailable)?;
        unsafe{*inner.reader_test_source.get()=Some(made);}
        inner.reader_test_state.store(2,Ordering::Release);
        work.channel.take().ok_or(crate::Error::NativeReaderTestChannelUnavailable)
    }

    /// Gets a [`Channel`] for this channel ID on the given [`Webview`].
    pub fn channel_on<R: Runtime, TSend>(&self, webview: Webview<R>) -> Channel<TSend> {
        let callback_fn = self.0;
        let callback_id = callback_fn.0;

        #[cfg(all(target_os = "macos", feature = "wry"))]
        let counter = Arc::new(ReaderTestChannelCounter::ordinary());
        #[cfg(not(all(target_os = "macos", feature = "wry")))]
        let counter = Arc::new(AtomicUsize::new(0));
        #[cfg(all(target_os = "macos", feature = "wry"))]
        let reader_test_counter = Arc::clone(&counter);
        let counter_clone = counter.clone();
        let webview_clone = webview.clone();
        #[cfg(all(target_os="macos",feature="wry"))]
        let label_census=if std::any::TypeId::of::<R>()==std::any::TypeId::of::<crate::Wry>() {
            // The selected Wry Webview/Handle/Dispatcher clone paths retain
            // existing global routing/control Arcs only; their borrowed alias
            // inventory is documented alongside this source. The only fresh
            // nested clone allocations are these TWO independent Strings.
            std::alloc::Layout::array::<u8>(webview.webview.label.capacity()).ok()
                .zip(std::alloc::Layout::array::<u8>(webview_clone.webview.label.capacity()).ok())
        }else{None};

        #[allow(unused_mut)]
        let mut channel=Channel::new_with_id(
            callback_id,
            Box::new(move |body: InvokeResponseBody, reserved_index: Option<usize>| {
                #[cfg(all(target_os = "macos", feature = "wry"))]
                let current_index =
                    reserved_index.ok_or(crate::Error::NativeReaderTestChannelUnavailable)?;
                #[cfg(not(all(target_os = "macos", feature = "wry")))]
                let current_index = {
                    let _ = reserved_index;
                    counter.fetch_add(1, Ordering::Relaxed)
                };

                if let Some(interceptor) = &webview.manager.channel_interceptor {
                    if interceptor(&webview, callback_fn, current_index, &body) {
                        return Ok(());
                    }
                }

                match body {
                    InvokeResponseBody::Native(body) => {
                        // The generic Channel queue/JS fallback has no native custodian.
                        body.retain_unqualified();
                        return Ok(());
                    }
                    // Don't go through the fetch process if the payload is small
                    InvokeResponseBody::Json(json_string)
                        if json_string.len() < MAX_JSON_DIRECT_EXECUTE_THRESHOLD =>
                    {
                        webview.eval(format_raw_js(
                            callback_id,
                            format!("{{ message: {json_string}, index: {current_index} }}"),
                        ))?;
                    }
                    InvokeResponseBody::Raw(bytes)
                        if bytes.len() < MAX_RAW_DIRECT_EXECUTE_THRESHOLD =>
                    {
                        let bytes_as_json_array = serde_json::to_string(&bytes)?;
                        webview.eval(format_raw_js(callback_id, format!("{{ message: new Uint8Array({bytes_as_json_array}).buffer, index: {current_index} }}")))?;
                    }
                    // use the fetch API to speed up larger response payloads
                    _ => {
                        let data_id = CHANNEL_DATA_COUNTER.fetch_add(1, Ordering::Relaxed);

                        webview
                            .state::<ChannelDataIpcQueue>()
                            .0
                            .lock()
                            .unwrap()
                            .insert(data_id, body);

                        webview.eval(format!(
              "window.__TAURI_INTERNALS__.invoke('{FETCH_CHANNEL_DATA_COMMAND}', null, {{ headers: {{ '{CHANNEL_ID_HEADER_NAME}': '{data_id}' }} }}).then((response) => window.__TAURI_INTERNALS__.runCallback({callback_id}, {{ message: response, index: {current_index} }})).catch(console.error)",
            ))?;
                    }
                }

                Ok(())
            }),
            Some(Box::new(move || {
                #[cfg(all(target_os = "macos", feature = "wry"))]
                let current_index = counter_clone.current();
                #[cfg(not(all(target_os = "macos", feature = "wry")))]
                let current_index = counter_clone.load(Ordering::Relaxed);
                let _ = webview_clone.eval(format_raw_js(
                    callback_id,
                    format!("{{ end: true, index: {current_index} }}"),
                ));
            })),
            #[cfg(all(target_os = "macos", feature = "wry"))]
            Some(reader_test_counter),
        );
        #[cfg(all(target_os="macos",feature="wry"))]
        if let Some((first,second))=label_census {
            let inner=Arc::get_mut(channel.inner.as_mut().expect("private new Channel")).expect("new macOS Channel unique");
            let arc=std::alloc::Layout::new::<[usize;2]>().extend(std::alloc::Layout::new::<ChannelInner>()).ok().map(|v|v.0.pad_to_align());
            if let (Some(arc),Some(on_drop))=(arc,inner.on_drop.as_deref()) {
                inner.reader_test_census=Some([arc,std::alloc::Layout::for_value(&**inner.on_message.as_ref().expect("ordinary new Channel callback")),std::alloc::Layout::for_value(on_drop),first,second]);
            }
        }
        channel
    }
}

impl<'de> Deserialize<'de> for JavaScriptChannelId {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value: String = Deserialize::deserialize(deserializer)?;
        Self::from_str(&value).map_err(|_| {
      serde::de::Error::custom(format!(
        "invalid channel value `{value}`, expected a string in the `{IPC_PAYLOAD_PREFIX}ID` format"
      ))
    })
    }
}

impl<TSend> Channel<TSend> {
    #[cfg(all(target_os="macos",feature="wry"))]
    pub(crate) fn reader_test_into_send<T>(mut self)->Channel<T>{Channel{inner:self.inner.take(),phantom:Default::default()}}


    fn inner(&self) -> &ChannelInner {
        self.inner.as_deref().expect("private Channel strong owner")
    }

    /// Creates a new channel with the given message handler.
    pub fn new<F: Fn(InvokeResponseBody) -> crate::Result<()> + Send + Sync + 'static>(
        on_message: F,
    ) -> Self {
        Self::new_with_id(
            CHANNEL_COUNTER.fetch_add(1, Ordering::Relaxed),
            Box::new(move |body: InvokeResponseBody, _: Option<usize>| on_message(body)),
            None,
            #[cfg(all(target_os = "macos", feature = "wry"))]
            None,
        )
    }

    fn new_with_id(
        id: u32,
        on_message: OnMessageFn,
        on_drop: OnDropFn,
        #[cfg(all(target_os = "macos", feature = "wry"))] reader_test_counter: Option<
            Arc<ReaderTestChannelCounter>,
        >,
    ) -> Self {
        #[allow(clippy::let_and_return)]
        let channel = Self {
            inner: Some(Arc::new(ChannelInner {
                #[cfg(all(target_os = "macos",feature = "wry"))]
                reader_test_binding: super::native_ingress::ReaderTestInvokeBinding::new(None),
                #[cfg(all(target_os="macos",feature="wry"))]
                reader_test_census:None,
                #[cfg(all(target_os="macos",feature="wry"))]
                reader_test_state:std::sync::atomic::AtomicU8::new(0),
                #[cfg(all(target_os="macos",feature="wry"))]
                reader_test_source:std::cell::UnsafeCell::new(None),
                id,
                on_message:Some(on_message),
                on_drop,
                #[cfg(all(target_os="macos",feature="wry"))]
                reader_metadata:false,
                #[cfg(all(target_os = "macos", feature = "wry"))]
                reader_test_counter,
            })),
            phantom: Default::default(),
        };

        #[cfg(mobile)]
        crate::plugin::mobile::register_channel(Channel {
            inner: channel.inner.clone(),
            phantom: Default::default(),
        });

        channel
    }

    // This is used from the IPC handler
    pub(crate) fn from_callback_fn<R: Runtime>(webview: Webview<R>, callback: CallbackFn) -> Self {
        let callback_id = callback.0;
        Channel::new_with_id(
            callback_id,
            Box::new(move |body: InvokeResponseBody, _: Option<usize>| {
                match body {
                    InvokeResponseBody::Native(body) => {
                        // The generic Channel queue/JS fallback has no native custodian.
                        body.retain_unqualified();
                        return Ok(());
                    }
                    // Don't go through the fetch process if the payload is small
                    InvokeResponseBody::Json(json_string)
                        if json_string.len() < MAX_JSON_DIRECT_EXECUTE_THRESHOLD =>
                    {
                        webview.eval(format_raw_js(callback_id, json_string))?;
                    }
                    InvokeResponseBody::Raw(bytes)
                        if bytes.len() < MAX_RAW_DIRECT_EXECUTE_THRESHOLD =>
                    {
                        let bytes_as_json_array = serde_json::to_string(&bytes)?;
                        webview.eval(format_raw_js(
                            callback_id,
                            format!("new Uint8Array({bytes_as_json_array}).buffer"),
                        ))?;
                    }
                    // use the fetch API to speed up larger response payloads
                    _ => {
                        let data_id = CHANNEL_DATA_COUNTER.fetch_add(1, Ordering::Relaxed);

                        webview
                            .state::<ChannelDataIpcQueue>()
                            .0
                            .lock()
                            .unwrap()
                            .insert(data_id, body);

                        webview.eval(format!(
              "window.__TAURI_INTERNALS__.invoke('{FETCH_CHANNEL_DATA_COMMAND}', null, {{ headers: {{ '{CHANNEL_ID_HEADER_NAME}': '{data_id}' }} }}).then((response) => window.__TAURI_INTERNALS__.runCallback({callback_id}, response)).catch(console.error)",
            ))?;
                    }
                }

                Ok(())
            }),
            None,
            #[cfg(all(target_os = "macos", feature = "wry"))]
            None,
        )
    }

    /// Borrow the source-owned counter exclusively for exactly one named event.
    /// No weak/raw counter handle, new counter or financial allowance is exposed.
    ///
    /// # Safety
    /// Selected actual Channel source has already prepaid/adopted the complete
    /// original Inner/callback/capture/counter census and all native constructors.
    /// The caller must keep the real counter loan through this lease and last
    /// actual Arc free, and complete or conservatively retain unknown evaluation.
    #[cfg(all(target_os = "macos", feature = "wry"))]
    #[doc(hidden)]
    pub unsafe fn pause_reader_test_source(&self) -> crate::Result<ReaderTestIndexLease> {
        let counter = self
            .inner()
            .reader_test_counter
            .as_ref()
            .ok_or(crate::Error::NativeReaderTestChannelUnavailable)?;
        unsafe { counter.pause_native() }
            .map_err(|_| crate::Error::NativeReaderTestChannelUnavailable)
    }

    /// This source-created Channel has an authorized once-only UI capsule.
    #[cfg(all(target_os = "macos",feature = "wry"))]
    #[doc(hidden)]
    pub fn has_reader_test_binding(&self) -> bool { self.inner().reader_test_binding.is_present() }

    /// Construct/adopt only from the same actual early original-task grant.
    /// # Safety
    /// The caller supplies the exact registered Window/Task scope; no DTO,
    /// route selector, echo or Runtime TypeId is a financial/source witness.
    #[cfg(all(target_os="macos",feature="wry"))]
    #[doc(hidden)]
    pub unsafe fn prepare_reader_test_source<P,C>(&self,payer:P,scope:C)->crate::Result<()>
    where P:tauri_runtime_wry::wry::native_response::NativeResponsePayer,
      C:tauri_runtime_wry::wry::native_reader_test_channel_source::ReaderTestChannelScope {
        use tauri_runtime_wry::wry::native_reader_test_channel_source::ReaderTestChannelPlan;
        let inner=self.inner();
        if !inner.reader_test_binding.is_present(){return Err(crate::Error::NativeReaderTestChannelUnavailable);}
        let census=inner.reader_test_census.ok_or(crate::Error::NativeReaderTestChannelUnavailable)?;
        let counter=inner.reader_test_counter.as_ref().ok_or(crate::Error::NativeReaderTestChannelUnavailable)?;
        // All exact old backing, source/control/body/fee/UTF16 reservations
        // succeed BEFORE any binding claim, counter clone or native field write.
        let mut pending=Some(unsafe{ReaderTestChannelPlan::prepare(inner.id,census,payer,scope)}.map_err(|_|crate::Error::NativeReaderTestChannelUnavailable)?);
        inner.reader_test_state.compare_exchange(0,1,Ordering::AcqRel,Ordering::Acquire).map_err(|_|crate::Error::NativeReaderTestChannelUnavailable)?;
        let made=inner.reader_test_binding.with_paid_slot(|binding|unsafe{ReaderTestChannelPlan::commit_in_place(&mut pending,binding,counter)});
        match made {
            Some(Ok(source))=>{
                unsafe{*inner.reader_test_source.get()=Some(source);}
                inner.reader_test_state.store(2,Ordering::Release);Ok(())
            }
            _=>{
                // pending Some proves no old custody moved. None means the
                // native ctor began: its whole Info/loans are poisoned/retained.
                inner.reader_test_state.store(if pending.is_some(){0}else{3},Ordering::Release);
                Err(crate::Error::NativeReaderTestChannelUnavailable)
            }
        }
    }
    #[cfg(all(target_os="macos",feature="wry"))]
    #[doc(hidden)]
    pub fn submit_reader_test_actual_job(&self,job:&str)->crate::Result<()> {
        let inner=self.inner();
        if inner.reader_test_state.load(Ordering::Acquire)!=2{return Err(crate::Error::NativeReaderTestChannelUnavailable);}
        unsafe{(&*inner.reader_test_source.get()).as_ref()}.ok_or(crate::Error::NativeReaderTestChannelUnavailable)?
          .submit_actual_job(job).map_err(|_|crate::Error::NativeReaderTestChannelUnavailable)
    }

    /// Signal the original-paid no-ACK Promise refusal on its existing source.
    #[cfg(all(target_os="macos",feature="wry"))]
    #[doc(hidden)]
    pub fn refuse_reader_metadata_before_ack(&self)->crate::Result<()> {
        let inner=self.inner();if inner.reader_test_state.load(Ordering::Acquire)!=2{return Err(crate::Error::NativeReaderTestChannelUnavailable);}
        unsafe{(&*inner.reader_test_source.get()).as_ref()}.ok_or(crate::Error::NativeReaderTestChannelUnavailable)?.refuse_metadata_before_ack().map_err(|_|crate::Error::NativeReaderTestChannelUnavailable)
    }

    #[cfg(all(target_os="macos",feature="wry"))]
    #[doc(hidden)]
    pub fn is_reader_test_source(&self)->bool {
        self.inner().reader_test_state.load(Ordering::Acquire)==2
    }
    /// Borrow only the actual source's concrete scope; no scope or paid
    /// allowance is minted from the callback, Job string or Runtime selector.
    #[cfg(all(target_os="macos",feature="wry"))]
    #[doc(hidden)]
    pub fn with_reader_test_source_scope<T>(&self,f:impl FnOnce(&dyn tauri_runtime_wry::wry::native_reader_test_channel_source::ReaderTestChannelScope)->T)->Option<T> {
        let inner=self.inner();
        if inner.reader_test_state.load(Ordering::Acquire)!=2 {return None;}
        unsafe{(&*inner.reader_test_source.get()).as_ref()}.map(|source|f(source.scope()))
    }

    /// True only when the existing native progress body is exclusively reusable.
    #[cfg(all(target_os="macos",feature="wry"))]
    #[doc(hidden)]
    pub fn reader_test_progress_available(&self)->bool{
        self.with_reader_test_source_scope(|_|()).is_some()&&unsafe{(&*self.inner().reader_test_source.get()).as_ref()}.is_some_and(|s|s.progress_available())
    }
    /// Offer all actual typed progress fields without ordinary DTO serialization.
    #[cfg(all(target_os="macos",feature="wry"))]
    #[doc(hidden)]
    pub fn offer_reader_test_progress(&self,event:tauri_runtime_wry::wry::native_reader_test_job::ReaderJobEvent<'_>)->crate::Result<bool>{
        let inner=self.inner();if inner.reader_test_state.load(Ordering::Acquire)!=2{return Err(crate::Error::NativeReaderTestChannelUnavailable);}
        unsafe{(&*inner.reader_test_source.get()).as_ref()}.ok_or(crate::Error::NativeReaderTestChannelUnavailable)?.offer_progress(event).map_err(|_|crate::Error::NativeReaderTestChannelUnavailable)
    }
    /// Offer the independent once-only pre-paid terminal body. A busy result
    /// never permits the caller to discard an observed terminal or detail field.
    #[cfg(all(target_os="macos",feature="wry"))]
    #[doc(hidden)]
    pub fn offer_reader_test_terminal(&self,event:tauri_runtime_wry::wry::native_reader_test_job::ReaderJobEvent<'_>)->crate::Result<bool>{
        let inner=self.inner();if inner.reader_test_state.load(Ordering::Acquire)!=2{return Err(crate::Error::NativeReaderTestChannelUnavailable);}
        unsafe{(&*inner.reader_test_source.get()).as_ref()}.ok_or(crate::Error::NativeReaderTestChannelUnavailable)?.offer_terminal(event).map_err(|_|crate::Error::NativeReaderTestChannelUnavailable)
    }
    /// Source-only closed canonical metadata staging; generic send remains
    /// gated before data.body and cannot enter this native family.
    #[cfg(all(target_os="macos",feature="wry"))]
    #[doc(hidden)]
    pub fn offer_reader_canonical_metadata(&self,event:&tauri_runtime_wry::wry::native_reader_test_job::ReaderCanonicalJobMetadata)->crate::Result<bool>{
        let inner=self.inner();if inner.reader_test_state.load(Ordering::Acquire)!=2{return Err(crate::Error::NativeReaderTestChannelUnavailable);}
        unsafe{(&*inner.reader_test_source.get()).as_ref()}.ok_or(crate::Error::NativeReaderTestChannelUnavailable)?.offer_canonical(event).map_err(|_|crate::Error::NativeReaderTestChannelUnavailable)
    }

    /// Same actual source emission handle; caller prepays its complete
    /// controller graph before retaining this operational alias.
    #[cfg(all(target_os="macos",feature="wry"))]
    #[doc(hidden)]
    pub fn reader_metadata_emission_handle(&self)->crate::Result<tauri_runtime_wry::wry::native_reader_test_channel_source::ReaderMetadataEmissionHandle>{
        let inner=self.inner();if !inner.reader_metadata||inner.reader_test_state.load(Ordering::Acquire)!=2{return Err(crate::Error::NativeReaderTestChannelUnavailable);}
        unsafe{(&*inner.reader_test_source.get()).as_ref()}.ok_or(crate::Error::NativeReaderTestChannelUnavailable)?.metadata_emission_handle().map_err(|_|crate::Error::NativeReaderTestChannelUnavailable)
    }

    /// Actual native terminal eval completed, separately from any real alias,
    /// Reader producer, source or original Task retirement.
    #[cfg(all(target_os="macos",feature="wry"))]
    #[doc(hidden)]
    pub fn reader_test_terminal_performed(&self)->bool{
        let inner=self.inner();inner.reader_test_state.load(Ordering::Acquire)==2&&unsafe{(&*inner.reader_test_source.get()).as_ref()}.is_some_and(|s|s.terminal_performed())
    }

    /// Consume actual ordinary callback owners only after this new metadata
    /// constructor's real native commit. No placeholder/noop handler is stored.
    /// A shared/foreign/nonmetadata prefix refuses without touching callbacks.
    #[cfg(all(target_os="macos",feature="wry"))]
    #[doc(hidden)]
    pub fn detach_reader_metadata_ordinary_routes(&mut self)->crate::Result<()> {
        let inner=Arc::get_mut(self.inner.as_mut().ok_or(crate::Error::NativeReaderTestChannelUnavailable)?)
            .ok_or(crate::Error::NativeReaderTestChannelUnavailable)?;
        if !inner.reader_metadata || inner.reader_test_state.load(Ordering::Acquire)!=2 || inner.reader_test_source.get_mut().is_none(){return Err(crate::Error::NativeReaderTestChannelUnavailable);}
        // Both actual Boxes include independent real paid label allocations.
        // Their fees conservatively stay in Source Info until its real free;
        // they cannot be quoted again as surviving captures or another payer.
        drop(inner.on_message.take());drop(inner.on_drop.take());Ok(())
    }
    #[cfg(all(target_os="macos",feature="wry",feature="native-reader-test-oracle"))]
    #[doc(hidden)]
    pub fn reader_metadata_routes_detached(&self)->bool {
        let inner=self.inner();inner.reader_metadata && inner.reader_test_state.load(Ordering::Acquire)==2 && inner.on_message.is_none() && inner.on_drop.is_none()
    }
    #[cfg(all(target_os="macos",feature="wry",feature="native-reader-test-oracle"))]
    #[doc(hidden)]
    pub fn reader_metadata_clone_cut_is_refused(&self)->bool {
        let mut clone=self.clone();clone.detach_reader_metadata_ordinary_routes().is_err()
    }
    #[cfg(all(target_os="macos",feature="wry",feature="native-reader-test-oracle"))]
    #[doc(hidden)]
    pub fn reader_metadata_clone_refuses_before_body(&self)->bool {
        struct Body<'a>(&'a std::sync::atomic::AtomicBool);
        impl IpcResponse for Body<'_>{fn body(self)->crate::Result<InvokeResponseBody>{self.0.store(true,Ordering::SeqCst);Ok(InvokeResponseBody::Json("{}".into()))}}
        let called=std::sync::atomic::AtomicBool::new(false);
        let channel:Channel<Body<'_>>=self.clone().reader_test_into_send();
        channel.send(Body(&called)).is_err() && !called.load(Ordering::SeqCst)
    }

    /// Bind only the already-paid finite input receipt to THIS actual source.
    /// No original identity is synthesized from a callback or descriptor.
    #[cfg(all(target_os="macos",feature="wry"))]
    #[doc(hidden)]
    pub fn bind_reader_metadata_input<C:tauri_runtime_wry::wry::native_reader_metadata_input::ReaderMetadataInputIdentity>(
        &self,pending:&mut tauri_runtime_wry::wry::native_reader_metadata_input::PreparedMetadataInput<C>,
    )->crate::Result<()>{
        let inner=self.inner();
        if !inner.reader_metadata || inner.reader_test_state.load(Ordering::Acquire)!=2 || inner.on_message.is_some() || inner.on_drop.is_some(){return Err(crate::Error::NativeReaderTestChannelUnavailable);}
        unsafe{(&*inner.reader_test_source.get()).as_ref()}.ok_or(crate::Error::NativeReaderTestChannelUnavailable)?.bind_metadata_input(pending).map_err(|_|crate::Error::NativeReaderTestChannelUnavailable)
    }

    /// The channel identifier.
    pub fn id(&self) -> u32 {
        self.inner().id
    }

    /// Sends the given data through the channel.
    pub fn send(&self, data: TSend) -> crate::Result<()>
    where
        TSend: IpcResponse,
    {
        #[cfg(all(target_os="macos",feature="wry"))]
        if self.inner().reader_test_state.load(Ordering::Acquire)!=0 {
            // Adopted events must use the named native source. This gate is
            // shared by every clone and precedes any data.body allocation.
            return Err(crate::Error::NativeReaderTestChannelUnavailable);
        }
        #[cfg(all(target_os = "macos", feature = "wry"))]
        if let Some(counter) = &self.inner().reader_test_counter {
            // Every Channel clone shares this actual gate. Refuse before JSON/Vec
            // encoding; an existing watch flag alone cannot exclude another sender.
            let mut permit = counter
                .begin_ordinary()
                .map_err(|_| crate::Error::NativeReaderTestChannelUnavailable)?;
            let body = data.body()?;
            let index = permit
                .commit_index()
                .map_err(|_| crate::Error::NativeReaderTestChannelUnavailable)?;
            return self.inner().on_message.as_ref().ok_or(crate::Error::NativeReaderTestChannelUnavailable)?.on_message(body, Some(index));
        }
        self.inner().on_message.as_ref().expect("ordinary Channel has its original callback").on_message(data.body()?, None)
    }
}

impl<'de, R: Runtime, TSend> CommandArg<'de, R> for Channel<TSend> {
    /// Grabs the [`Webview`] from the [`CommandItem`] and returns the associated [`Channel`].
    fn from_command(command: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        let name = command.name;
        let arg = command.key;
        let message = command.message;
        #[cfg(all(target_os="macos",feature="wry"))]
        if command.key=="onEvent" {
            if let super::InvokeBody::Json(value)=message.payload() {
                if let Some(value)=value.get(command.key).and_then(serde_json::Value::as_str) {
                    if let Ok(id)=JavaScriptChannelId::from_str(value) {
                        if let Some(channel)=message.take_reader_test_channel(id.0.0){return Ok(channel);}
                    }
                }
            }
        }
        let webview = message.webview();
        let value: String = Deserialize::deserialize(command)
            .map_err(|e| crate::Error::InvalidArgs(name, arg, e))?;
        JavaScriptChannelId::from_str(&value)
      .map(|id| id.channel_on(webview))
      .map_err(|_| {
        InvokeError::from(format!(
	        "invalid channel value `{value}`, expected a string in the `{IPC_PAYLOAD_PREFIX}ID` format"
	      ))
      })
    }
}

#[command(root = "crate")]
fn fetch(
    request: Request<'_>,
    cache: State<'_, ChannelDataIpcQueue>,
) -> Result<Response, &'static str> {
    if let Some(id) = request
        .headers()
        .get(CHANNEL_ID_HEADER_NAME)
        .and_then(|v| v.to_str().ok())
        .and_then(|id| id.parse().ok())
    {
        if let Some(data) = cache.0.lock().unwrap().remove(&id) {
            Ok(Response::new(data))
        } else {
            Err("data not found")
        }
    } else {
        Err("missing channel id header")
    }
}

pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    PluginBuilder::new(CHANNEL_PLUGIN_NAME)
        .invoke_handler(crate::generate_handler![
          #![plugin(__TAURI_CHANNEL__)]
          fetch
        ])
        .build()
}

#[cfg(all(test, target_os = "macos", feature = "wry"))]
mod reader_test_counter_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    struct TrackedBody(Arc<AtomicUsize>);
    impl IpcResponse for TrackedBody {
        fn body(self) -> crate::Result<InvokeResponseBody> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(InvokeResponseBody::Json("{}".into()))
        }
    }
    fn source_channel() -> (Channel<TrackedBody>, Arc<Mutex<Vec<usize>>>) {
        let observed = Arc::new(Mutex::new(Vec::new()));
        let receiving = Arc::clone(&observed);
        let counter = Arc::new(ReaderTestChannelCounter::ordinary());
        let channel = Channel::new_with_id(
            77,
            Box::new(move |_: InvokeResponseBody, index: Option<usize>| {
                receiving.lock().unwrap().push(index.unwrap());
                Ok(())
            }),
            None,
            Some(counter),
        );
        (channel, observed)
    }
    #[test]
    fn same_channel_clone_pause_refuses_before_body_encoding_then_known_refusal_has_no_gap() {
        // Real Channel implementation, synthetic ordinary source controls only;
        // this test grants no native origin/payment/Source qualification.
        let (channel, observed) = source_channel();
        let calls = Arc::new(AtomicUsize::new(0));
        let mut pause = unsafe { channel.pause_reader_test_source() }.unwrap();
        let clone = channel.clone();
        let attempted = Arc::clone(&calls);
        assert!(
            std::thread::spawn(move || clone.send(TrackedBody(attempted)).is_err())
                .join()
                .unwrap()
        );
        assert_eq!(
            calls.load(Ordering::SeqCst),
            0,
            "paused data.body must not allocate/encode"
        );
        pause.refuse_before_eval().unwrap();
        channel.send(TrackedBody(calls.clone())).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(*observed.lock().unwrap(), [0]);
    }
    #[test]
    fn ordinary_clone_cannot_cross_native_cas_until_actual_eval_completes() {
        let (channel, observed) = source_channel();
        let calls = Arc::new(AtomicUsize::new(0));
        let mut pause = unsafe { channel.pause_reader_test_source() }.unwrap();
        let commit = pause.commit_for_eval().unwrap();
        assert!(channel.clone().send(TrackedBody(calls.clone())).is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        commit.complete();
        channel.send(TrackedBody(calls.clone())).unwrap();
        assert_eq!(
            *observed.lock().unwrap(),
            [1],
            "native event used exact prior index zero"
        );
    }
}

#[cfg(all(test,target_os="macos",feature="wry"))]
mod metadata_callback_cut_tests {
    use super::*;
    #[test]
    fn ordinary_channel_cut_refuses_and_keeps_real_fn_semantics(){
        let calls=Arc::new(std::sync::atomic::AtomicUsize::new(0));let observing=calls.clone();
        let mut channel:Channel<InvokeResponseBody>=Channel::new(move |_|{observing.fetch_add(1,Ordering::SeqCst);Ok(())});
        assert!(channel.inner().on_message.is_some());assert!(channel.detach_reader_metadata_ordinary_routes().is_err());
        let clone=channel.clone();assert!(channel.detach_reader_metadata_ordinary_routes().is_err());
        clone.send(InvokeResponseBody::Json("{}".into())).unwrap();drop(clone);
        channel.send(InvokeResponseBody::Json("{}".into())).unwrap();assert_eq!(calls.load(Ordering::SeqCst),2);assert!(channel.inner().on_message.is_some());
    }
}
