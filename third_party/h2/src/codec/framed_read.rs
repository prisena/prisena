use crate::frame::{self, Frame, Kind, Reason};
use crate::frame::{
    DEFAULT_MAX_FRAME_SIZE, DEFAULT_SETTINGS_HEADER_TABLE_SIZE, MAX_MAX_FRAME_SIZE,
};
use crate::proto::Error;

use super::native_current_cell::{Current,Prepared};
use crate::hpack;

use futures_core::Stream;

use bytes::{Buf, BytesMut};

use std::io;

use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, ReadBuf};
use tokio_util::codec::FramedRead as InnerFramedRead;
use tokio_util::codec::{LengthDelimitedCodec, LengthDelimitedCodecError};

// 16 MB "sane default" taken from golang http2
const DEFAULT_SETTINGS_MAX_HEADER_LIST_SIZE: usize = 16 << 20;

#[derive(Debug)]
pub struct FramedRead<T> {
    inner: InnerFramedRead<T, LengthDelimitedCodec>,

    // hpack decoder state
    hpack: hpack::Decoder,

    max_header_list_size: usize,

    max_continuation_frames: usize,

    partial: Option<Current<Partial>>,
    native_current_read: Option<crate::native_read::NativeCurrentReadHook>,
    native_frame: NativeFrameStorage,
    native_ping_origin:Option<crate::native_connection_origin::NativeConnectionOrigin>,
    native_ping_epoch_stage:Option<Box<crate::native_read::NativePingEpochStage>>,
    native_ping_current_stage:Option<crate::native_ping::NativePingStage>,
}

/// Generic ordinary connections retain their existing inline framing state;
/// only an actual selected private source creates the separate ordinary-born
/// epoch Box. No generic H2 handshake receives an extra native allocation.
#[derive(Debug,Default)]
struct NativeFrameStorage{ordinary:NativeFrameRead,epoch:Option<Box<NativeFrameRead>>,
}
impl NativeFrameStorage{
    fn select_raw(&mut self)->Result<(),io::Error>{
        if self.epoch.is_some(){return Ok(());}
        if self.ordinary.header_read!=0||self.ordinary.frame.is_some(){return Err(io::Error::from(io::ErrorKind::PermissionDenied));}
        let owner=Box::<NativeFrameRead>::default();
        #[cfg(test)] crate::proto::current_cell_probe::bind((&*owner as *const NativeFrameRead).cast(),std::alloc::Layout::new::<NativeFrameRead>(),
        );
        self.epoch=Some(owner);Ok(())
    }
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox_native_epoch(owner:Box<NativeFrameRead>)->NativeFrameRead{*owner}
impl Drop for NativeFrameStorage{
    fn drop(&mut self){
        if let Some(owner)=self.epoch.take(){
            // Consuming unbox actually frees this exact controller Box before
            // its moved child owners. No strong_count or field Drop credits it.
            let mut frame=unbox_native_epoch(owner);
            let custody=std::mem::ManuallyDrop::new(frame.raw_prior.take());
            drop(frame);
            if let Some(custody)=std::mem::ManuallyDrop::into_inner(custody){custody.after_physical_controller_free();}
        }
    }
}
impl std::ops::Deref for NativeFrameStorage{type Target=NativeFrameRead;fn deref(&self)->&Self::Target{self.epoch.as_deref().unwrap_or(&self.ordinary)}}
impl std::ops::DerefMut for NativeFrameStorage{fn deref_mut(&mut self)->&mut Self::Target{self.epoch.as_deref_mut().unwrap_or(&mut self.ordinary)}}

#[derive(Debug, Default)]
struct NativeFrameRead {
    header: [u8; 9],
    header_read: usize,
    window_update: [u8; frame::WindowUpdate::PAYLOAD_LEN],
    frame: Option<BytesMut>,
    used: usize,
    physical_scope: Option<bytes::native_funding::ScopeRef>,
    metadata: Option<crate::native_raw_response_metadata::MetadataFrame>,
    // The original covers the complete reader and its fixed frame storage.
    raw_prior:Option<crate::native_read::NativeRawStagePriorCustody>,
    raw:Option<NativeRawStreamRead>,
    raw_remaining:Option<usize>,
    raw_fragment_prefix:usize,
}
#[derive(Debug)]
struct NativeRawStreamRead{stream:u32,stage:crate::native_message_stage::NativeRawMessageStage,
}

/// Partially loaded headers frame
#[derive(Debug)]
pub(super) struct Partial {
    physical_scope: Option<bytes::native_funding::ScopeRef>,
    /// Empty frame
    frame: Continuable,

    /// Partial header payload
    buf: BytesMut,

    continuation_frames_count: usize,
}

#[derive(Debug)]
enum Continuable {
    Headers(frame::Headers),
    PushPromise(frame::PushPromise),
}

impl<T> FramedRead<T> {
    pub fn new(inner: InnerFramedRead<T, LengthDelimitedCodec>) -> FramedRead<T> {
        let max_header_list_size = DEFAULT_SETTINGS_MAX_HEADER_LIST_SIZE;
        let max_continuation_frames =
            calc_max_continuation_frames(max_header_list_size, inner.decoder().max_frame_length());
        FramedRead {
            inner,
            hpack: hpack::Decoder::new(DEFAULT_SETTINGS_HEADER_TABLE_SIZE),
            max_header_list_size,
            max_continuation_frames,
            partial: None,
            native_current_read: None,
            native_frame: NativeFrameStorage::default(),
            native_ping_origin:None,
            native_ping_epoch_stage:None,
            native_ping_current_stage:None,
        }
    }

    pub(crate) fn set_native_current_read(&mut self, hook: Option<crate::native_read::NativeCurrentReadHook>,
    ) {
        // Source-private setter is called only by handshake before first poll;
        // no buffered old reader bytes can be lost at a live framing switch.
        // The server's fixed empty Stage Box is born during ordinary gRPC
        // setup before Hello/Watch/any HDFS descriptor or native payload.
        if hook.as_ref().map_or(false,|hook|hook.is_server()){
            self.native_ping_epoch_stage=Some(crate::native_read::NativePingEpochStage::ordinary_setup_empty());
        }
        if hook.is_some(){self.native_frame.select_raw().expect("handshake before first read");}
        self.native_current_read = hook;
    }

    pub(crate) fn set_native_ping_origin(&mut self,origin:crate::native_connection_origin::NativeConnectionOrigin,
    ){self.native_ping_origin=Some(origin);}
    pub fn get_ref(&self) -> &T {
        self.inner.get_ref()
    }

    pub fn get_mut(&mut self) -> &mut T {
        self.inner.get_mut()
    }

    /// Returns the current max frame size setting
    #[inline]
    pub fn max_frame_size(&self) -> usize {
        self.inner.decoder().max_frame_length()
    }

    /// Updates the max frame size setting.
    ///
    /// Must be within 16,384 and 16,777,215.
    #[inline]
    pub fn set_max_frame_size(&mut self, val: usize) {
        assert!(DEFAULT_MAX_FRAME_SIZE as usize <= val && val <= MAX_MAX_FRAME_SIZE as usize);
        self.inner.decoder_mut().set_max_frame_length(val);
        // Update max CONTINUATION frames too, since its based on this
        self.max_continuation_frames = calc_max_continuation_frames(self.max_header_list_size, val);
    }

    /// Update the max header list size setting.
    #[inline]
    pub fn set_max_header_list_size(&mut self, val: usize) {
        self.max_header_list_size = val;
        // Update max CONTINUATION frames too, since its based on this
        self.max_continuation_frames = calc_max_continuation_frames(val, self.max_frame_size());
    }

    /// Update the header table size setting.
    #[inline]
    pub fn set_header_table_size(&mut self, val: usize) {
        self.hpack.queue_size_update(val);
    }
}

fn calc_max_continuation_frames(header_max: usize, frame_max: usize) -> usize {
    // At least this many frames needed to use max header list size
    let min_frames_for_list = (header_max / frame_max).max(1);
    // Some padding for imperfectly packed frames
    // 25% without floats
    let padding = min_frames_for_list >> 2;
    min_frames_for_list.saturating_add(padding).max(5)
}

/// Decodes a frame.
///
/// This method is intentionally de-generified and outlined because it is very large.
fn decode_frame(
    hpack: &mut hpack::Decoder,
    max_header_list_size: usize,
    max_continuation_frames: usize,
    partial_inout: &mut Option<Current<Partial>>,
    mut bytes: BytesMut,
    physical_scope: Option<bytes::native_funding::ScopeRef>,
    native_read_binding: Option<crate::native_read::NativeCurrentReadBinding>,
) -> Result<Option<Frame>, Error> {
    let span = tracing::trace_span!("FramedRead::decode_frame", offset = bytes.len());
    let _e = span.enter();

    tracing::trace!("decoding frame from {}B", bytes.len());

    // Parse the head
    let head = frame::Head::parse(&bytes);

    if partial_inout.is_some() && head.kind() != Kind::Continuation {
        proto_err!(conn: "expected CONTINUATION, got {:?}", head.kind());
        return Err(Error::library_go_away(Reason::PROTOCOL_ERROR));
    }

    let kind = head.kind();

    tracing::trace!(frame.kind = ?kind);

    macro_rules! header_block {
        ($frame:ident, $head:ident, $bytes:ident) => ({
            // Drop the frame header
            $bytes.advance(frame::HEADER_LEN);

            // Parse the header frame w/o parsing the payload
            let loaded = match physical_scope.as_ref() {
                Some(scope) => frame::$frame::load_native($head, $bytes, scope),
                None => frame::$frame::load($head, $bytes),
            };
            let (mut frame, mut payload) = match loaded {
                Ok(res) => res,
                Err(frame::Error::InvalidDependencyId) => {
                    proto_err!(stream: "invalid HEADERS dependency ID");
                    // A stream cannot depend on itself. An endpoint MUST
                    // treat this as a stream error (Section 5.4.2) of type
                    // `PROTOCOL_ERROR`.
                    return Err(Error::library_reset($head.stream_id(), Reason::PROTOCOL_ERROR));
                },
                Err(e) => {
                    proto_err!(conn: "failed to load frame; err={:?}", e);
                    return Err(Error::library_go_away(Reason::PROTOCOL_ERROR));
                }
            };

            if let Some(binding) = native_read_binding.clone() {
                frame.set_native_read_binding(binding);
            }
            let is_end_headers = frame.is_end_headers();

            // Load the HPACK encoded headers
            let loaded = match physical_scope.as_ref() {
                Some(scope) => frame.load_hpack_native(&mut payload, max_header_list_size, hpack, scope),
                None => frame.load_hpack(&mut payload, max_header_list_size, hpack),
            };
            match loaded {
                Ok(_) => {},
                Err(frame::Error::Hpack(hpack::DecoderError::NeedMore(_))) if !is_end_headers => {},
                Err(frame::Error::MalformedMessage) => {
                    let id = $head.stream_id();
                    proto_err!(stream: "malformed header block; stream={:?}", id);
                    return Err(Error::library_reset(id, Reason::PROTOCOL_ERROR));
                },
                Err(frame::Error::HeaderListWayTooLarge) => {
                    proto_err!(conn: "decoded header list size over abuse limit");
                    return Err(Error::library_go_away_data(
                        Reason::ENHANCE_YOUR_CALM,
                        "header_list_way_too_large",
                    ));
                },
                Err(e) => {
                    proto_err!(conn: "failed HPACK decoding; err={:?}", e);
                    return Err(Error::library_go_away(Reason::PROTOCOL_ERROR));
                }
            }

            if is_end_headers {
                frame.into()
            } else {
                tracing::trace!("loaded partial header block");
                // Defer returning the frame
                // The actual partial-controller Box is a distinct original
                // obligation from HeaderMap/HPACK/byte children. Its source
                // operation is fixed here, not inferred from a shared layout.
                let owner=Prepared::<Partial>::new(physical_scope.as_ref(),bytes::native_funding::SourceOperation::H2DecoderPartial)
                    .map_err(|_|Error::library_go_away(Reason::ENHANCE_YOUR_CALM))?;
                *partial_inout = Some(owner.construct(Partial {
                    physical_scope,
                    frame: Continuable::$frame(frame),
                    buf: payload,
                    continuation_frames_count: 0,
                }));

                return Ok(None);
            }
        });
    }

    let frame = match kind {
        Kind::Settings => {
            let res = frame::Settings::load(head, &bytes[frame::HEADER_LEN..]);

            res.map_err(|e| {
                proto_err!(conn: "failed to load SETTINGS frame; err={:?}", e);
                Error::library_go_away(Reason::PROTOCOL_ERROR)
            })?
            .into()
        }
        Kind::Ping => {
            let res = frame::Ping::load(head, &bytes[frame::HEADER_LEN..]);

            res.map_err(|e| {
                proto_err!(conn: "failed to load PING frame; err={:?}", e);
                Error::library_go_away(Reason::PROTOCOL_ERROR)
            })?
            .into()
        }
        Kind::WindowUpdate => {
            let res = frame::WindowUpdate::load(head, &bytes[frame::HEADER_LEN..]);

            res.map_err(|e| {
                proto_err!(conn: "failed to load WINDOW_UPDATE frame; err={:?}", e);
                Error::library_go_away(Reason::PROTOCOL_ERROR)
            })?
            .into()
        }
        Kind::Data => {
            bytes.advance(frame::HEADER_LEN);
            let res = frame::Data::load(head, bytes.freeze());

            // TODO: Should this always be connection level? Probably not...
            res.map_err(|e| {
                proto_err!(conn: "failed to load DATA frame; err={:?}", e);
                Error::library_go_away(Reason::PROTOCOL_ERROR)
            })?
            .into()
        }
        Kind::Headers => header_block!(Headers, head, bytes),
        Kind::Reset => {
            let res = frame::Reset::load(head, &bytes[frame::HEADER_LEN..]);
            res.map_err(|e| {
                proto_err!(conn: "failed to load RESET frame; err={:?}", e);
                Error::library_go_away(Reason::PROTOCOL_ERROR)
            })?
            .into()
        }
        Kind::GoAway => {
            let res = frame::GoAway::load(&bytes[frame::HEADER_LEN..]);
            res.map_err(|e| {
                proto_err!(conn: "failed to load GO_AWAY frame; err={:?}", e);
                Error::library_go_away(Reason::PROTOCOL_ERROR)
            })?
            .into()
        }
        Kind::PushPromise => header_block!(PushPromise, head, bytes),
        Kind::Priority => {
            if head.stream_id() == 0 {
                // Invalid stream identifier
                proto_err!(conn: "invalid stream ID 0");
                return Err(Error::library_go_away(Reason::PROTOCOL_ERROR));
            }

            match frame::Priority::load(head, &bytes[frame::HEADER_LEN..]) {
                Ok(frame) => frame.into(),
                Err(frame::Error::InvalidDependencyId) => {
                    // A stream cannot depend on itself. An endpoint MUST
                    // treat this as a stream error (Section 5.4.2) of type
                    // `PROTOCOL_ERROR`.
                    let id = head.stream_id();
                    proto_err!(stream: "PRIORITY invalid dependency ID; stream={:?}", id);
                    return Err(Error::library_reset(id, Reason::PROTOCOL_ERROR));
                }
                Err(e) => {
                    proto_err!(conn: "failed to load PRIORITY frame; err={:?};", e);
                    return Err(Error::library_go_away(Reason::PROTOCOL_ERROR));
                }
            }
        }
        Kind::Continuation => {
            let is_end_headers = (head.flag() & 0x4) == 0x4;

            let mut partial_owner = match partial_inout.take() {
                Some(partial) => partial,
                None => {
                    proto_err!(conn: "received unexpected CONTINUATION frame");
                    return Err(Error::library_go_away(Reason::PROTOCOL_ERROR));
                }
            };

            // Borrow disjoint fields of the SAME live actual Box; continuation
            // Pending restores this exact owner, no pop/unbox/refinancing.
            let partial=&mut*partial_owner;
            match (partial.physical_scope.as_ref(), physical_scope.as_ref()) {
                (Some(a), Some(b)) if a.is_same_scope(b) => (),
                (None, None) => (),
                _ => return Err(Error::library_go_away(Reason::PROTOCOL_ERROR)),
            }

            // The stream identifiers must match
            if partial.frame.stream_id() != head.stream_id() {
                proto_err!(conn: "CONTINUATION frame stream ID does not match previous frame stream ID");
                return Err(Error::library_go_away(Reason::PROTOCOL_ERROR));
            }

            // Check for CONTINUATION flood
            if is_end_headers {
                partial.continuation_frames_count = 0;
            } else {
                let cnt = partial.continuation_frames_count + 1;
                if cnt > max_continuation_frames {
                    tracing::debug!("too_many_continuations, max = {}", max_continuation_frames);
                    return Err(Error::library_go_away_data(
                        Reason::ENHANCE_YOUR_CALM,
                        "too_many_continuations",
                    ));
                } else {
                    partial.continuation_frames_count = cnt;
                }
            }

            // Extend the buf
            if partial.buf.is_empty() {
                partial.buf = bytes.split_off(frame::HEADER_LEN);
            } else {
                if partial.frame.is_over_size() {
                    // If there was left over bytes previously, they may be
                    // needed to continue decoding, even though we will
                    // be ignoring this frame. This is done to keep the HPACK
                    // decoder state up-to-date.
                    //
                    // Still, we need to be careful, because if a malicious
                    // attacker were to try to send a gigantic string, such
                    // that it fits over multiple header blocks, we could
                    // grow memory uncontrollably again, and that'd be a shame.
                    //
                    // Instead, we use a simple heuristic to determine if
                    // we should continue to ignore decoding, or to tell
                    // the attacker to go away.
                    if partial.buf.len() + bytes.len() > max_header_list_size {
                        proto_err!(conn: "CONTINUATION frame header block size over ignorable limit");
                        return Err(Error::library_go_away(Reason::COMPRESSION_ERROR));
                    }
                }
                if let Some(scope) = partial.physical_scope.as_ref() {
                    let amount = bytes.len() - frame::HEADER_LEN;
                    let capacity = partial.buf.len().checked_add(amount)
                        .ok_or_else(|| Error::library_go_away(Reason::ENHANCE_YOUR_CALM))?;
                    let ipc = [bytes::native_funding::IpcSubshare { layout_index: 0, bytes: capacity,
                    }];
                    partial.buf.try_extend_from_slice_native_request(&bytes[frame::HEADER_LEN..], scope,
                        bytes::native_funding::IpcCharge::Subshares(&ipc),
                        )
                        .map_err(|_| Error::library_go_away(Reason::ENHANCE_YOUR_CALM))?;
                } else {
                    partial.buf.extend_from_slice(&bytes[frame::HEADER_LEN..]);
                }
            }

            match partial
                .frame
                .load_hpack_scoped(&mut partial.buf, max_header_list_size, hpack, partial.physical_scope.as_ref(),
            )
            {
                Ok(_) => {}
                Err(frame::Error::Hpack(hpack::DecoderError::NeedMore(_))) if !is_end_headers => {}
                Err(frame::Error::MalformedMessage) => {
                    let id = head.stream_id();
                    proto_err!(stream: "malformed CONTINUATION frame; stream={:?}", id);
                    return Err(Error::library_reset(id, Reason::PROTOCOL_ERROR));
                }
                Err(frame::Error::HeaderListWayTooLarge) => {
                    proto_err!(conn: "decoded CONTINUATION header list size over abuse limit");
                    return Err(Error::library_go_away_data(
                        Reason::ENHANCE_YOUR_CALM,
                        "header_list_way_too_large",
                    ));
                }
                Err(e) => {
                    proto_err!(conn: "failed HPACK decoding; err={:?}", e);
                    return Err(Error::library_go_away(Reason::PROTOCOL_ERROR));
                }
            }

            if is_end_headers {
                partial_owner.into_inner().frame.into()
            } else {
                *partial_inout = Some(partial_owner);
                return Ok(None);
            }
        }
        Kind::Unknown => {
            // Unknown frames are ignored
            return Ok(None);
        }
    };

    Ok(Some(frame))
}

#[derive(Debug)]
enum ReadShapeError{Oversized,InvalidPing,ExpectedContinuation,
}
impl std::fmt::Display for ReadShapeError{fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{f.write_str("invalid HTTP/2 frame shape")}}
impl std::error::Error for ReadShapeError{}
enum ReadFrame{
    Metadata(BytesMut, crate::native_raw_response_metadata::MetadataFrame),
    Bytes(BytesMut,Option<bytes::native_funding::ScopeRef>),Ping(crate::native_ping::NativePing),Data(frame::Data),Discard,
    WindowUpdate(Result<frame::WindowUpdate, Error>),
}

/// Source getter for the complete actual ordinary-born controller. Its Box
/// lifetime is independent of current payload Byte/RecvEvent/encoder owners.
pub(crate) fn native_raw_read_stage_requested_layout()->std::alloc::Layout{std::alloc::Layout::new::<NativeFrameRead>()}
impl<T: AsyncRead + Unpin> FramedRead<T> {
    fn poll_native_frame(&mut self, cx: &mut Context<'_>,
    )
        -> Poll<Option<Result<ReadFrame, io::Error>>> {
        let deny = || io::Error::from(io::ErrorKind::PermissionDenied);
        let invalid = || io::Error::from(io::ErrorKind::InvalidData);
        if self.native_frame.epoch.is_none()&&self.native_current_read.is_none()
            &&self.native_ping_origin.as_ref().ok_or_else(deny)?.raw_read_route(0,cx.waker()).map_err(|_|deny())?.is_some()
            &&self.native_frame.header_read==0&&self.native_frame.frame.is_none(){self.native_frame.select_raw()?;}
        // Always before the first byte of a new physical header. Initial
        // ordinary traffic may use the empty ordinary-born stage, but a raw
        // DATA path below is closed until actual source adoption has succeeded.
        if self.native_frame.epoch.is_some()&&self.native_frame.header_read==0&&self.native_frame.raw_prior.is_none(){
            let origin=self.native_ping_origin.as_ref().ok_or_else(deny)?.clone();
            let proof=crate::native_read::NativeRawReadStageProof::from_actual_setup(origin.clone());
            let prior=if let Some(hook)=self.native_current_read.as_ref(){crate::native_read::NativeRawReadSource::Server(hook.clone()).adopt(&proof).map_err(|_|deny())?}
            else if let Some(route)=origin.raw_read_route(0,cx.waker()).map_err(|_|deny())?{
                let resolver=route.resolver.ok_or_else(deny)?.upgrade().ok_or_else(deny)?;
                crate::native_read::NativeRawReadSource::Client(resolver).adopt(&proof).map_err(|_|deny())?
            }else{None};
            self.native_frame.raw_prior=prior;
        }
        while self.native_frame.header_read < frame::HEADER_LEN {
            let state: &mut NativeFrameRead = &mut self.native_frame;
            let mut buffer = ReadBuf::new(&mut state.header[state.header_read..]);
            ready!(Pin::new(self.inner.get_mut()).poll_read(cx, &mut buffer))?;
            let n = buffer.filled().len();
            if n == 0 {
                return Poll::Ready(if state.header_read == 0 { None } else {
                    Some(Err(io::Error::from(io::ErrorKind::UnexpectedEof)))
                });
            }
            state.header_read += n;
        }
        if self.native_frame.header[3] == Kind::WindowUpdate as u8 {
            return self.poll_window_update(cx);
        }
        if self.native_frame.header[3]==0{
            let id=u32::from_be_bytes(self.native_frame.header[5..9].try_into().expect("complete frame header"),
            )&0x7fff_ffff;
            let origin=self.native_ping_origin.as_ref().ok_or_else(deny)?;
            let route=origin.raw_read_route(id,cx.waker()).map_err(|_|deny())?;
            if route.as_ref().map_or(false, |route|!route.valid_profile){return Poll::Ready(Some(Err(deny())));}
            let source=if let Some(hook)=self.native_current_read.as_ref(){
                match hook.raw_kind(id).map_err(|_|deny())?{
                    Some(kind)=>{
                        if !route.as_ref().map_or(false, |route|route.kind==kind){return Poll::Ready(Some(Err(deny())));}
                        Some((kind,crate::native_read::NativeRawReadSource::Server(hook.clone()),
                        ))
                    }
                    None if route.is_some()=>return Poll::Pending,
                    None=>None,
                }
            }else if let Some(route)=route{
                let Some(resolver)=route.resolver else{return Poll::Pending;};
                Some((route.kind,crate::native_read::NativeRawReadSource::Client(resolver.upgrade().ok_or_else(deny)?,
                    ),
                ))
            }else{None};
            if let Some((kind,source))=source{
                if self.native_frame.raw_prior.is_none(){return Poll::Ready(Some(Err(deny())));}
                if self.partial.is_some()||id==0||self.native_frame.header[4]&8!=0{return Poll::Ready(Some(Err(invalid())));}
                // PADDED is rejected only for the fixed private raw profile.
                // Ordinary RFC DATA padding remains in its original decoder.
                let length=((self.native_frame.header[0]as usize)<<16)|((self.native_frame.header[1]as usize)<<8)|self.native_frame.header[2]as usize;
                if length>self.max_frame_size(){return Poll::Ready(Some(Err(io::Error::new(io::ErrorKind::InvalidData,ReadShapeError::Oversized,
                    ))));}
                if self.native_frame.raw.is_none(){self.native_frame.raw=Some(NativeRawStreamRead{stream:id,stage:crate::native_message_stage::NativeRawMessageStage::new(kind),
                    });}
                let raw=self.native_frame.raw.as_ref().expect("source raw stage");
                if raw.stream!=id||raw.stage.kind()!=kind{return Poll::Ready(Some(Err(deny())));}
                if self.native_frame.raw_remaining.is_none(){self.native_frame.raw_remaining=Some(length);}
                return self.poll_raw_data(cx,source);
            }
        }
        // Validate structural PING shape before borrowing any original or
        // reading opaque bytes. No body allocation/read-ahead has occurred.
        if self.native_frame.header[3]==6{
            if self.partial.is_some(){return Poll::Ready(Some(Err(io::Error::new(io::ErrorKind::InvalidData,ReadShapeError::ExpectedContinuation,
                ))));}
            let header=&self.native_frame.header;
            if header[..3]!=[0,0,8]||(header[5]&0x7f)!=0||header[6..9]!=[0,0,0]{return Poll::Ready(Some(Err(io::Error::new(io::ErrorKind::InvalidData,ReadShapeError::InvalidPing,
                ))));}
            let ack=header[4]&1!=0;
            let server=self.native_current_read.as_ref().map_or(false,|hook|hook.is_server());
            let native_server=if server{
                let hook=self.native_current_read.as_ref().expect("actual server hook");
                let stage=self.native_ping_epoch_stage.as_mut().expect("ordinary-born server stage");
                if !stage.is_adopted(){
                    // None is permitted ONLY before the actual epoch's first
                    // validated144 receipt. Err never falls back to ordinary.
                    if let Some(prior)=hook.adopt_ping_staging(self.native_ping_origin.as_ref().ok_or_else(deny)?.clone(),
                        ).map_err(|_|deny())?{
                        stage.adopt(prior).map_err(|_|deny())?;
                    }
                }
                stage.is_adopted()
            }else{false};
            if native_server{
                let hook=self.native_current_read.as_ref().expect("actual server hook");
                let stage=self.native_ping_epoch_stage.as_mut().expect("ordinary-born server stage");
                while stage.storage.selector().is_none(){
                    let mut buffer=ReadBuf::new(stage.storage.remaining_mut());
                    ready!(Pin::new(self.inner.get_mut()).poll_read(cx,&mut buffer))?;
                    let n=buffer.filled().len();if n==0{return Poll::Ready(Some(Err(io::Error::from(io::ErrorKind::UnexpectedEof,
                        ))));}
                    stage.storage.advance(n).map_err(|_|invalid())?;
                }
                let selector=stage.storage.selector().expect("complete source staging");
                let selected=hook.before_ping(selector,ack).map_err(|_|deny())?;
                let result=match selected{
                    crate::native_read::NativePingReadScope::Bound{selector:expected,scope,
                    } if &expected==selector=> ReadFrame::Ping(crate::native_ping::NativePing::try_new(selector,ack,&scope).map_err(|_|deny())?,
                    ),
                    crate::native_read::NativePingReadScope::Discard{selector:expected} if &expected==selector=>
                    {
                        ReadFrame::Discard
                    }
                    _=>return Poll::Ready(Some(Err(deny()))),
                };
                stage.storage.clear_after_frame();self.native_frame.header_read=0;return Poll::Ready(Some(Ok(result)));
            }
            let origin=self.native_ping_origin.as_ref().ok_or_else(deny)?;
            if !server&&self.native_ping_current_stage.is_none(){
                if let Some(scope)=origin.native_ping_staging_scope().map_err(|_|deny())?{
                    if !ack{return Poll::Ready(Some(Err(deny())));}
                    self.native_ping_current_stage=Some(crate::native_ping::NativePingStage::try_new(&scope).map_err(|_|deny())?,
                    );
                }
            }
            if let Some(stage)=self.native_ping_current_stage.as_mut(){
                while stage.storage().selector().is_none(){
                    let mut buffer=ReadBuf::new(stage.storage_mut().remaining_mut());
                    ready!(Pin::new(self.inner.get_mut()).poll_read(cx,&mut buffer))?;
                    let n=buffer.filled().len();if n==0{return Poll::Ready(Some(Err(io::Error::from(io::ErrorKind::UnexpectedEof,
                        ))));}
                    stage.storage_mut().advance(n).map_err(|_|invalid())?;
                }
                let selector=stage.storage().selector().expect("complete paid ACK stage");
                // Matching/removal is under the SAME source lock; actual Cell
                // and wake owner/fee destructors run after that lock is released.
                origin.check_native_ping_ack(selector,stage.physical_scope()).map_err(|_|deny())?;
                let ping=crate::native_ping::NativePing::try_new(selector,ack,stage.physical_scope()).map_err(|_|deny())?;
                origin.finish_native_ping_ack(selector,stage.physical_scope()).map_err(|_|deny())?;
                drop(self.native_ping_current_stage.take());self.native_frame.header_read=0;
                return Poll::Ready(Some(Ok(ReadFrame::Ping(ping))));
            }
            // This is allowed only BEFORE this actual source's selected native
            // boundary. Once selected, no pending/late/foreign is ordinary.
        }
        if self.native_frame.frame.is_none() {
            let header = self.native_frame.header;
            let length = ((header[0] as usize) << 16) | ((header[1] as usize) << 8) | header[2] as usize;
            if length > self.max_frame_size() { return Poll::Ready(Some(Err(io::Error::new(io::ErrorKind::InvalidData,ReadShapeError::Oversized,
                )))); }
            let plan = match self.native_current_read.as_ref(){
                Some(hook)=> crate::native_raw_response_metadata::ClientFramePlan::ordinary(
                    hook.before_frame(&header).map_err(|_|deny())?,
                ),
                None=>self.native_ping_origin.as_ref().ok_or_else(deny)?.before_client_frame(&header).map_err(|_|deny())?,
            };
            let scope = match plan {
                crate::native_raw_response_metadata::ClientFramePlan::Ordinary(scope) => scope,
                crate::native_raw_response_metadata::ClientFramePlan::Metadata(role) => {
                    if self.partial.is_some() {
                        return Poll::Ready(Some(Err(deny())));
                    }
                    let scope = role.scope().clone();
                    self.native_frame.metadata = Some(role);
                    Some(scope)
                }
            };
            let capacity = length + frame::HEADER_LEN;
            let mut bytes = if let Some(role) = self.native_frame.metadata.as_ref() {
                role.check_header(&header).map_err(|_| deny())?;
                role.allocate_wire().map_err(|_| deny())?
            } else if let Some(scope) = scope.as_ref() {
                // Full source requested byte capacity is explicit IPC storage;
                // fixed framing has not copied a header or payload into it yet.
                let ipc = [bytes::native_funding::IpcSubshare { layout_index: 0, bytes: capacity,
                }];
                BytesMut::try_with_native_capacity_request(capacity, scope,
                    bytes::native_funding::IpcCharge::Subshares(&ipc),
                ).map_err(|_| deny())?
            } else { BytesMut::with_capacity(capacity) };
            bytes.resize(capacity, 0);
            bytes[..frame::HEADER_LEN].copy_from_slice(&header);
            self.native_frame.physical_scope = scope;
            self.native_frame.used = frame::HEADER_LEN;
            self.native_frame.frame = Some(bytes);
        }
        let state: &mut NativeFrameRead = &mut self.native_frame;
        let bytes = state.frame.as_mut().expect("paid native frame");
        while state.used < bytes.len() {
            let mut buffer = ReadBuf::new(&mut bytes[state.used..]);
            ready!(Pin::new(self.inner.get_mut()).poll_read(cx, &mut buffer))?;
            let n = buffer.filled().len();
            if n == 0 { return Poll::Ready(Some(Err(io::Error::from(io::ErrorKind::UnexpectedEof)))); }
            state.used += n;
        }
        let bytes = state.frame.take().expect("complete native frame");
        let scope = state.physical_scope.take();
        state.header_read = 0;
        state.used = 0;
        if let Some(role) = state.metadata.take() {
            return Poll::Ready(Some(Ok(ReadFrame::Metadata(bytes, role))));
        }
        Poll::Ready(Some(Ok(ReadFrame::Bytes(bytes, scope))))
    }

    // WINDOW_UPDATE carries a fixed increment, independent of message owners.
    // The connection reader owns these four bytes across Pending. The ordinary
    // frame handler still checks the stream state and applies the increment.
    fn poll_window_update(
        &mut self,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<ReadFrame, io::Error>>> {
        let header = &self.native_frame.header;
        let length = (usize::from(header[0]) << 16)
            | (usize::from(header[1]) << 8)
            | usize::from(header[2]);
        if length > self.max_frame_size() {
            return Poll::Ready(Some(Err(io::Error::new(
                io::ErrorKind::InvalidData,
                ReadShapeError::Oversized,
            ))));
        }
        let state = &mut *self.native_frame;
        if self.partial.is_some() || length != frame::WindowUpdate::PAYLOAD_LEN {
            return Poll::Ready(Some(Ok(ReadFrame::WindowUpdate(Err(
                Error::library_go_away(Reason::PROTOCOL_ERROR),
            )))));
        }
        while state.used < state.window_update.len() {
            let mut buffer = ReadBuf::new(&mut state.window_update[state.used..]);
            ready!(Pin::new(self.inner.get_mut()).poll_read(cx, &mut buffer))?;
            let read = buffer.filled().len();
            if read == 0 {
                return Poll::Ready(Some(Err(io::ErrorKind::UnexpectedEof.into())));
            }
            state.used += read;
        }
        let head = frame::Head::parse(&state.header);
        let update = frame::WindowUpdate::load(head, &state.window_update)
            .map_err(|_| Error::library_go_away(Reason::PROTOCOL_ERROR));
        state.header_read = 0;
        state.used = 0;
        Poll::Ready(Some(Ok(ReadFrame::WindowUpdate(update))))
    }

    fn raw_piece(&mut self,payload:bytes::Bytes,flow:usize,content:usize,release:usize,metadata:bool,
    )->Result<ReadFrame,io::Error>{
        let deny=||io::Error::from(io::ErrorKind::PermissionDenied);
        let state: &mut NativeFrameRead=&mut self.native_frame;
        let raw=state.raw.as_ref().ok_or_else(deny)?;
        let remaining=state.raw_remaining.ok_or_else(deny)?;
        let end=remaining==0&&state.header[4]&1!=0;
        if end&&!raw.stage.is_empty(){return Err(io::Error::from(io::ErrorKind::UnexpectedEof));}
        let data=frame::Data::native_fragment(raw.stream.into(),payload,flow,content,release,metadata,end,
        );
        if remaining==0{state.header_read=0;state.raw_remaining=None;}
        Ok(ReadFrame::Data(data))
    }

    /// Read only this message's exact prefix/body range. A physical DATA frame
    /// may contain A, B and registered ordinary messages; each emitted backing
    /// is separately reserved from that message's actual prepared original.
    fn poll_raw_data(&mut self,cx:&mut Context<'_>,source:crate::native_read::NativeRawReadSource,
    )
        ->Poll<Option<Result<ReadFrame,io::Error>>>{
        use crate::native_message_stage::Phase;
        let deny=||io::Error::from(io::ErrorKind::PermissionDenied);
        let invalid=||io::Error::from(io::ErrorKind::InvalidData);
        let eof=||io::Error::from(io::ErrorKind::UnexpectedEof);
        let state: &mut NativeFrameRead=&mut self.native_frame;
        let left=state.raw_remaining.ok_or_else(deny)?;
            if left==0{
                return Poll::Ready(Some(self.raw_piece(bytes::Bytes::new(),0,0,0,true)));
            }
            let raw=state.raw.as_mut().ok_or_else(deny)?;
            if raw.stage.prefix_ready(){
                // Fixed body length is wire syntax only; original eligibility
                // and every full tuple/sequence check belong to the real source.
                let prefix=raw.stage.prefix().map_err(|_|invalid())?;
                if prefix.len()<32||u32::from_be_bytes(prefix[28..32].try_into().map_err(|_|invalid())?)as usize!=raw.stage.body_bytes().map_err(|_|invalid())?{
                    return Poll::Ready(Some(Err(invalid())));
                }
                let selected=source.prepare(raw.stream,raw.stage.kind(),prefix).map_err(|_|deny())?;
                if matches!(selected,crate::native_read::NativeRawPrefixScope::SourcePending){
                    // The actual driver's existing waker was registered by
                    // raw_read_route BEFORE prepare, preventing lost readiness.
                    // Fixed full prefix/positions stay here; no body constructor
                    // or one-use phase/claim has been consumed.
                    return Poll::Pending;
                }
                raw.stage.select(selected).map_err(|_|deny())?;
            }
            let phase=state.raw.as_ref().ok_or_else(deny)?.stage.phase();
            match phase{
                Phase::Framing|Phase::Prefix=>{
                    // No backing exists yet. The actual original-paid fixed
                    // controller alone retains exact partial read positions.
                    let raw=state.raw.as_mut().ok_or_else(deny)?;
                    let suffix=if phase==Phase::Framing{raw.stage.framing_suffix()}else{raw.stage.prefix_suffix()}.map_err(|_|invalid())?;
                    let n=left.min(suffix.len());
                    let mut buffer=ReadBuf::new(&mut suffix[..n]);
                    ready!(Pin::new(self.inner.get_mut()).poll_read(cx,&mut buffer))?;
                    let n=buffer.filled().len();if n==0{return Poll::Ready(Some(Err(eof())));}
                    if phase==Phase::Framing{raw.stage.advance_framing(n)}else{raw.stage.advance_prefix(n)}.map_err(|_|invalid())?;
                    state.raw_remaining=Some(left-n);
                    // Charge the real physical stream/connection window now,
                    // but keep these bytes in-flight until the one actual
                    // prefix copy is delivered (or stream reap releases them).
                    Poll::Ready(Some(self.raw_piece(bytes::Bytes::new(),n,n,0,true)))
                }
            Phase::Body=>{
                    let raw=state.raw.as_mut().ok_or_else(deny)?;
                    let prefix=raw.stage.fragment_prefix_bytes().map_err(|_|invalid())?;
                    let body=left.min(raw.stage.remaining_body().map_err(|_|invalid())?);
                    let capacity=prefix.checked_add(body).ok_or_else(invalid)?;
                    if capacity==0&&state.frame.is_none(){return Poll::Ready(Some(Err(invalid())));}
                    // The full three-part bytes backing/aliases are reserved
                    // BEFORE construction, structural copy or actual IO.
                    if state.frame.is_none(){
                        source.check(raw.stream,raw.stage.kind(),raw.stage.prefix().map_err(|_|deny())?,raw.stage.selected_scope().map_err(|_|deny())?,
                        ).map_err(|_|deny())?;
                        let scope=raw.stage.selected_scope().map_err(|_|deny())?.cloned();
                        let mut target=if let Some(scope)=scope.as_ref(){
                            bytes::BytesMut::try_with_native_capacity_request(capacity,scope,
                                bytes::native_funding::IpcCharge::Subshares(&[bytes::native_funding::IpcSubshare{layout_index:0,bytes:capacity,
                                },
                            ]),
                        ).map_err(|_|deny())?
                        }else{bytes::BytesMut::with_capacity(capacity)};
                        target.resize(capacity,0);
                        let copied=if prefix==0{0}else{raw.stage.copy_prefix_to(&mut target).map_err(|_|invalid())?};
                        state.used=copied;
                        state.raw_fragment_prefix=copied;
                        state.physical_scope=scope;
                        state.frame=Some(target);
                    }
                    let target=state.frame.as_mut().ok_or_else(deny)?;
                    while state.used<target.len(){
                        let raw=state.raw.as_ref().ok_or_else(deny)?;
                        source.check(raw.stream,raw.stage.kind(),raw.stage.prefix().map_err(|_|deny())?,raw.stage.selected_scope().map_err(|_|deny())?,
                        ).map_err(|_|deny())?;
                        let mut buffer=ReadBuf::new(&mut target[state.used..]);
                        // Pending preserves SAME backing, original and read
                        // position; it cannot re-run prepare or change scope.
                        match Pin::new(self.inner.get_mut()).poll_read(cx,&mut buffer){
                            Poll::Pending=>return Poll::Pending,
                            Poll::Ready(Err(error))=>return Poll::Ready(Some(Err(error))),
                            Poll::Ready(Ok(()))=>{}
                    }
                        let n=buffer.filled().len();if n==0{return Poll::Ready(Some(Err(eof())));}
                        state.used+=n;
                        state.raw.as_mut().ok_or_else(deny)?.stage.consume_body(n).map_err(|_|invalid())?;
                        state.raw_remaining=Some(state.raw_remaining.ok_or_else(deny)?.checked_sub(n).ok_or_else(invalid)?,
                    );
                    }
                    let payload=state.frame.take().ok_or_else(deny)?.freeze();
                    // Actual fragment body may have been read in earlier polls.
                    let body_flow=payload.len()-state.raw_fragment_prefix;
                    state.used=0;state.raw_fragment_prefix=0;drop(state.physical_scope.take());
                    if state.raw.as_ref().ok_or_else(deny)?.stage.remaining_body().map_err(|_|invalid())?==0{
                        state.raw.as_mut().ok_or_else(deny)?.stage.finish_message().map_err(|_|invalid())?;
                    }
                    Poll::Ready(Some(self.raw_piece(payload,body_flow,body_flow,0,false),
                ))
                }
            Phase::Discard=>{
                    let raw=state.raw.as_mut().ok_or_else(deny)?;
                    let n=left.min(raw.stage.remaining_body().map_err(|_|invalid())?).min(5);
                    if n==0{return Poll::Ready(Some(Err(invalid())));}
                    let mut buffer=ReadBuf::new(raw.stage.discard_suffix(n).map_err(|_|invalid())?);
                    ready!(Pin::new(self.inner.get_mut()).poll_read(cx,&mut buffer))?;
                    let n=buffer.filled().len();if n==0{return Poll::Ready(Some(Err(eof())));}
                    source.discard(raw.stream,raw.stage.prefix().map_err(|_|invalid())?,raw.stage.discard_bytes(n).map_err(|_|invalid())?,
                    ).map_err(|_|deny())?;
                    raw.stage.consume_body(n).map_err(|_|invalid())?;
                    state.raw_remaining=Some(left-n);
                    let mut release=n;
                    if raw.stage.remaining_body().map_err(|_|invalid())?==0{
                        // The real inline registry receipt wakes the original
                        // RawReader. It consumes Ended without reading a body
                        // or a fabricated structural prefix from Incoming.
                        source.finish_discard(raw.stream,raw.stage.prefix().map_err(|_|invalid())?).map_err(|_|deny())?;
                        release=release.checked_add(5+raw.stage.kind().prefix_bytes()).ok_or_else(invalid)?;
                        raw.stage.finish_message().map_err(|_|invalid())?;
                    }
                    // Real body bytes and the now-complete withheld prefix are
                    // released once, never queued as payload or fake zeros.
                    Poll::Ready(Some(self.raw_piece(bytes::Bytes::new(),n,n,release,true,
                )))
                }
        }
    }
}

impl<T> Stream for FramedRead<T>
where
    T: AsyncRead + Unpin,
{
    type Item = Result<Frame, Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let span = tracing::trace_span!("FramedRead::poll_next");
        let _e = span.enter();
        loop {
            tracing::trace!("poll");
            let (bytes, physical_scope) = if self.native_ping_origin.is_some() {
                match ready!(self.poll_native_frame(cx)) {
                    Some(Ok(ReadFrame::Metadata(bytes, role))) => {
                        let maximum = self.max_header_list_size;
                        let headers = role
                            .decode(bytes, maximum, &mut self.hpack)
                            .map_err(|_| Error::library_go_away(Reason::PROTOCOL_ERROR))?;
                        return Poll::Ready(Some(Ok(Frame::Headers(headers))));
                    }
                    Some(Ok(ReadFrame::Bytes(bytes,scope))) =>(bytes,scope),
                    Some(Ok(ReadFrame::Ping(ping)))=> {
                        return Poll::Ready(Some(Ok(Frame::NativePing(ping))));
                    }
                    Some(Ok(ReadFrame::Data(data)))=> {
                        return Poll::Ready(Some(Ok(Frame::Data(data))));
                    }
                    Some(Ok(ReadFrame::WindowUpdate(update))) => {
                        return Poll::Ready(Some(update.map(Into::into)));
                    }
                    Some(Ok(ReadFrame::Discard))=>continue,
                    Some(Err(e)) => return Poll::Ready(Some(Err(map_err(e)))),
                    None => return Poll::Ready(None),
                }
            } else {
                match ready!(Pin::new(&mut self.inner).poll_next(cx)) {
                    Some(Ok(bytes)) => (bytes, None),
                    Some(Err(e)) => return Poll::Ready(Some(Err(map_err(e)))),
                    None => return Poll::Ready(None),
                }
            };

            let native_read_binding = match (self.native_current_read.as_ref(), physical_scope.as_ref()) {
                (Some(hook), Some(scope)) => {
                        Some(crate::native_read::NativeCurrentReadBinding::from_frame(
                    hook.clone(), scope.clone(), u32::from_be_bytes(bytes[5..9].try_into().expect("complete source frame"),
                            ) & 0x7fff_ffff,
                ))
                    }
                    _ => None,
            };
            tracing::trace!(read.bytes = bytes.len());
            let Self {
                ref mut hpack,
                max_header_list_size,
                ref mut partial,
                max_continuation_frames,
                ..
            } = *self;
            if let Some(frame) = decode_frame(
                hpack,
                max_header_list_size,
                max_continuation_frames,
                partial,
                bytes,
                physical_scope,
                native_read_binding,
            )? {
                tracing::debug!(?frame, "received");
                return Poll::Ready(Some(Ok(frame)));
            }
        }
    }
}

fn map_err(err: io::Error) -> Error {
    if let io::ErrorKind::InvalidData = err.kind() {
        if let Some(custom) = err.get_ref() {
            if let Some(shape)=custom.downcast_ref::<ReadShapeError>(){
                return Error::library_go_away(match shape{ReadShapeError::Oversized=>Reason::FRAME_SIZE_ERROR,_=>Reason::PROTOCOL_ERROR,
                });
            }
            if custom.is::<LengthDelimitedCodecError>() {
                return Error::library_go_away(Reason::FRAME_SIZE_ERROR);
            }
        }
    }
    err.into()
}

// ===== impl Continuable =====

impl Continuable {
    fn stream_id(&self) -> frame::StreamId {
        match *self {
            Continuable::Headers(ref h) => h.stream_id(),
            Continuable::PushPromise(ref p) => p.stream_id(),
        }
    }

    fn is_over_size(&self) -> bool {
        match *self {
            Continuable::Headers(ref h) => h.is_over_size(),
            Continuable::PushPromise(ref p) => p.is_over_size(),
        }
    }

    fn load_hpack_scoped(
        &mut self, src: &mut BytesMut, max_header_list_size: usize,
        decoder: &mut hpack::Decoder, scope: Option<&bytes::native_funding::ScopeRef>,
    ) -> Result<(), frame::Error> {
        match (self, scope) {
            (Continuable::Headers(h), Some(scope)) => {
                h.load_hpack_native(src, max_header_list_size, decoder, scope)
            }
            (Continuable::PushPromise(p), Some(scope)) => {
                p.load_hpack_native(src, max_header_list_size, decoder, scope)
            }
            (this, None) => this.load_hpack(src, max_header_list_size, decoder),
        }
    }

    fn load_hpack(
        &mut self,
        src: &mut BytesMut,
        max_header_list_size: usize,
        decoder: &mut hpack::Decoder,
    ) -> Result<(), frame::Error> {
        match *self {
            Continuable::Headers(ref mut h) => h.load_hpack(src, max_header_list_size, decoder),
            Continuable::PushPromise(ref mut p) => p.load_hpack(src, max_header_list_size, decoder),
        }
    }
}

impl<T> From<Continuable> for Frame<T> {
    fn from(cont: Continuable) -> Self {
        match cont {
            Continuable::Headers(mut headers) => {
                headers.set_end_headers();
                headers.into()
            }
            Continuable::PushPromise(mut push) => {
                push.set_end_headers();
                push.into()
            }
        }
    }
}

pub(crate) fn native_decoder_partial_requested_layouts()->[bytes::native_funding::RequestedLayout;1]{[super::native_current_cell::requested::<Partial>()]}

#[cfg(test)]mod native_partial_controller_tests{
    use super::*;
    use crate::proto::current_cell_probe as probe;
    use bytes::native_funding::{AllocationOwner,AllocationRequest,AllocationScope,Charge,Error as FundingError,IpcCharge,IpcSubshare,RequestedLayout,ScopeRef,SourceAllocationRequest,SourceOperation,
    };
    use std::{alloc::Layout,sync::{Arc,atomic::{AtomicBool,AtomicUsize,Ordering},
        },
    };
    #[derive(Default)]struct Original{live:AtomicUsize,partial_live:AtomicUsize,calls:AtomicUsize,refuse:AtomicBool,
    }
    struct Paid{original:Arc<Original>,amount:usize,group:Option<usize>,
    }
    // SAFETY: The finite fixture checks actual partial-Cell System free before its sole Paid owner returns that exact debit; ordinary child families keep separate payments.
    unsafe impl AllocationOwner for Paid{fn destroy(self:Box<Self>){#[inline(never)]#[allow(clippy::boxed_local)]fn unbox(value:Box<Paid>)->Paid{*value}let paid=unbox(self);if let Some(group)=paid.group{probe::released(group,1);paid.original.partial_live.fetch_sub(paid.amount,Ordering::SeqCst);}paid.original.live.fetch_sub(paid.amount,Ordering::SeqCst);}}
    // SAFETY: This isolated fixture validates exact source operations, layouts and explicit IPC before predebit and preserves actual physical-free checks; it grants no application authority.
    unsafe impl AllocationScope for Original{
        fn reserve(&self,_:&[RequestedLayout])->Result<Charge,FundingError>{Err(FundingError::ScopeMismatch)}
        fn reserve_source_request(self:Arc<Self>,source:SourceAllocationRequest<'_>,
        )->Result<Charge,FundingError>{
            if source.operation()!=SourceOperation::H2DecoderPartial{return Err(FundingError::InvalidRequest);}let request=source.request();let expected=native_decoder_partial_requested_layouts();if request.actual.len()!=1||request.actual[0].role!=expected[0].role||request.actual[0].layout!=expected[0].layout||request.total_ipc_bytes()?!=0{return Err(FundingError::InvalidRequest);}self.calls.fetch_add(1,Ordering::SeqCst);if self.refuse.load(Ordering::SeqCst){return Err(FundingError::Refused);}let amount=request.actual[0].layout.size()+Layout::new::<Paid>().size();self.live.fetch_add(amount,Ordering::SeqCst);self.partial_live.fetch_add(amount,Ordering::SeqCst);let group=Some(probe::register());Ok(
                // SAFETY: The fixture debited the exact partial Cell plus its real fee owner before constructing this charge; the consuming owner checks the bound physical free before credit.
                unsafe{Charge::from_prepaid_owner(Box::new(Paid{original:self,amount,group,
                    }))},
            )
        }
        fn reserve_request(self:Arc<Self>,request:AllocationRequest<'_>,
        )->Result<Charge,FundingError>{
            request.total_ipc_bytes()?;if !bytes::native_funding::matches_bytes_layouts(request.actual)&&!http::native_funding::matches_header_map_layouts(request.actual){return Err(FundingError::InvalidRequest);}let amount=request.actual.iter().map(|part|part.layout.size()).sum::<usize>()+Layout::new::<Paid>().size();self.live.fetch_add(amount,Ordering::SeqCst);Ok(
                // SAFETY: The fixture validates byte/header-map families and explicit IPC then debits every layout and actual fee owner before charge construction.
                unsafe{Charge::from_prepaid_owner(Box::new(Paid{original:self,amount,group:None,
                    }))},
            )
        }
    }
    fn scope(original:&Arc<Original>)->ScopeRef{
        // SAFETY: The isolated fixture retains the same prepaid original and exact-family admission through this scope Arc; no source authority follows.
        unsafe{ScopeRef::from_prepaid_scope(original.clone())}}
    fn wire(scope:&ScopeRef,kind:u8,flags:u8,payload:&[u8])->BytesMut{
        let capacity=9+payload.len();let mut bytes=BytesMut::try_with_native_capacity_request(capacity,scope,IpcCharge::Subshares(&[IpcSubshare{layout_index:0,bytes:capacity,
            }]),
        ).unwrap();bytes.extend_from_slice(&[0,0,payload.len()as u8,kind,flags,0,0,0,1]);bytes.extend_from_slice(payload);bytes
    }
    #[test]fn actual_decoder_partial_cont_pending_keeps_same_box_and_complete_system_free(){
        probe::begin();let original=Arc::new(Original::default());let scope=scope(&original);let mut decoder=hpack::Decoder::new(4096);let mut partial=None;
        assert!(decode_frame(&mut decoder,16384,5,&mut partial,wire(&scope,1,0,&[0x88]),Some(scope.clone()),None).unwrap().is_none());let pointer=partial.as_ref().unwrap().allocation_pointer().unwrap();assert_eq!(original.calls.load(Ordering::SeqCst),1);assert_eq!(probe::constructed(),1);let live=original.partial_live.load(Ordering::SeqCst);assert!(live>0);
        assert!(decode_frame(&mut decoder,16384,5,&mut partial,wire(&scope,9,0,&[]),Some(scope.clone()),None).unwrap().is_none());assert_eq!(partial.as_ref().unwrap().allocation_pointer(),Some(pointer));assert_eq!(original.calls.load(Ordering::SeqCst),1);assert_eq!(probe::constructed(),1);assert_eq!(original.partial_live.load(Ordering::SeqCst),live);
        let frame=decode_frame(&mut decoder,16384,5,&mut partial,wire(&scope,9,4,&[]),Some(scope.clone()),None,
        ).unwrap().unwrap();assert!(matches!(frame,Frame::Headers(_)));assert!(partial.is_none());assert_eq!(original.partial_live.load(Ordering::SeqCst),0);drop(frame);drop(decoder);assert_eq!(original.live.load(Ordering::SeqCst),0);probe::stop();
    }
    #[test]fn actual_decoder_partial_cancel_frees_box_children_before_credit_and_foreign_cont_refuses(){
        probe::begin();let original=Arc::new(Original::default());let scope=scope(&original);let mut decoder=hpack::Decoder::new(4096);let mut partial=None;decode_frame(&mut decoder,16384,5,&mut partial,wire(&scope,1,0,&[0x88]),Some(scope.clone()),None,
        ).unwrap();assert!(original.partial_live.load(Ordering::SeqCst)>0);let foreign=Arc::new(Original::default());let foreign_scope=self::scope(&foreign);assert!(decode_frame(&mut decoder,16384,5,&mut partial,wire(&foreign_scope,9,4,&[]),Some(foreign_scope),None).is_err());assert!(partial.is_none());assert_eq!(original.partial_live.load(Ordering::SeqCst),0);assert_eq!(foreign.calls.load(Ordering::SeqCst),0,"foreign continuation cannot refinance the original controller");drop(decoder);assert_eq!(original.live.load(Ordering::SeqCst),0);assert_eq!(foreign.live.load(Ordering::SeqCst),0);probe::stop();
    }
    #[test]fn actual_decoder_partial_quota_refuses_before_controller_ctor_without_ordinary_fallback(){
        probe::begin();let original=Arc::new(Original::default());original.refuse.store(true,Ordering::SeqCst);let scope=scope(&original);let mut decoder=hpack::Decoder::new(4096);let mut partial=None;assert!(decode_frame(&mut decoder,16384,5,&mut partial,wire(&scope,1,0,&[0x88]),Some(scope),None).is_err());assert!(partial.is_none());assert_eq!(probe::constructed(),0);assert_eq!(original.partial_live.load(Ordering::SeqCst),0);drop(decoder);assert_eq!(original.live.load(Ordering::SeqCst),0);probe::stop();
    }
}


#[cfg(test)]
mod native_raw_actual_io_tests {
    use super::*;
    use crate::native_connection_origin::NativeConnectionOrigin;
    use crate::native_read::{
        NativeCurrentReadError, NativeRawPrefixKind,NativeRawPrefixScope,NativeRawReadResolver,NativeRawReadStageProof,NativeRawResponseRequired,NativeRawStagePriorCustody,
    };
    use crate::proto::current_cell_probe as system_probe;
    use bytes::{Bytes, native_funding::{AllocationOwner,AllocationRequest,AllocationScope,Charge,Error as FundingError,RequestedLayout,ScopeRef,
        },
    };
    use std::{alloc::Layout,sync::{Arc,Mutex,atomic::{AtomicBool,AtomicUsize,Ordering},
        },task::{Wake,Waker},
    };
    use tokio::io::AsyncWrite;

    #[derive(Default)]
    struct Original{live:AtomicUsize,calls:AtomicUsize,refuse:AtomicBool,panic_destroy:AtomicBool,
    }
    struct Fee{original:Arc<Original>,bytes:usize,
    }
    // SAFETY: finite fixture accepts only exact selected Bytes layouts and
    // explicit backing IPC; it is not application Source or currency authority.
    unsafe impl AllocationOwner for Fee{
        fn destroy(self:Box<Self>){
            #[inline(never)] #[allow(clippy::boxed_local)]
            fn unbox(fee:Box<Fee>)->Fee{*fee}
            let fee=unbox(self);
            if fee.original.panic_destroy.swap(false,Ordering::SeqCst){std::mem::forget(fee);panic!("selected actual child owner failure retains original debt");}
            fee.original.live.fetch_sub(fee.bytes,Ordering::SeqCst);
        }
    }
    // SAFETY: original-specific finite source fixture with no generic reserve,
    // no constructor bypass or source-operation fallback.
    unsafe impl AllocationScope for Original{
        fn reserve(&self,_:&[RequestedLayout])->Result<Charge,FundingError>{Err(FundingError::ScopeMismatch)}
        fn reserve_request(self:Arc<Self>,request:AllocationRequest<'_>,
        )->Result<Charge,FundingError>{
            if !bytes::native_funding::matches_bytes_layouts(request.actual){return Err(FundingError::InvalidRequest);}
            let ipc=request.total_ipc_bytes()?;
            if ipc==0{return Err(FundingError::InvalidRequest);}
            self.calls.fetch_add(1,Ordering::SeqCst);
            if self.refuse.load(Ordering::SeqCst){return Err(FundingError::Refused);}
            let bytes=request.actual.iter().map(|part|part.layout.size()).sum::<usize>()+Layout::new::<Fee>().size();
            self.live.fetch_add(bytes,Ordering::SeqCst);
            // SAFETY: complete finite original debit precedes the fee owner.
            Ok(unsafe{Charge::from_prepaid_owner(Box::new(Fee{original:self,bytes,
                }))})
        }
    }
    fn scope(original:&Arc<Original>)->ScopeRef{
        // SAFETY: the finite original above recognizes exact Bytes source only.
        unsafe{ScopeRef::from_prepaid_scope(original.clone())}
    }
    struct Route{
        a:ScopeRef,b:ScopeRef,origin:Mutex<Option<NativeConnectionOrigin>>,
        prepared:Mutex<Vec<u8>>,adopted:Arc<AtomicBool>,
        discard_bytes:AtomicUsize,finished:AtomicUsize,allow_discard:bool,
        prepare_pending:AtomicBool,install_in_prepare:AtomicBool,input_closed:AtomicBool,recipient_live:AtomicBool,
        local_charge:Mutex<Option<Charge>>,use_local:bool,
    }
    // SAFETY: this route is Weak-installed on the one actual source stream;
    // fixture record IDs below select only its two pre-existing original scopes.
    unsafe impl NativeRawReadResolver for Route{
        fn adopt_raw_staging(&self,proof:&NativeRawReadStageProof,
        )->Result<Option<NativeRawStagePriorCustody>,NativeCurrentReadError>{
            let origin=self.origin.lock().map_err(|_|NativeCurrentReadError)?;
            if !origin.as_ref().map_or(false, |origin|proof.is_same_connection(origin))||proof.requested_layout()!=native_raw_read_stage_requested_layout()||proof.fixed_ipc_bytes()!=NativeConnectionOrigin::raw_read_stage_fixed_ipc_bytes(){return Err(NativeCurrentReadError);}
            self.adopted.store(true,Ordering::SeqCst);
            // SAFETY: finite component-only first-stage sponsor was committed
            // before the marker/Box/first read; System free is checked below.
            if self.use_local{
                let charge=self.local_charge.lock().map_err(|_|NativeCurrentReadError)?.take().ok_or(NativeCurrentReadError)?;
                // SAFETY: this is the same finite pre-reserved original charge,
                // with exact complete stage/owner layouts and fixed IPC, already
                // created BEFORE HTTP marker/stage constructor. No backedge.
                unsafe{NativeRawStagePriorCustody::from_local_source_checked_metadata_header_original(proof,[37;32],1,charge,
                    ).map(Some)}
            }else{
                // SAFETY: finite remote-attribution oracle only, no local fee
                // or retirement/Source authority is supplied by this path.
                unsafe{NativeRawStagePriorCustody::from_remote_source_checked_metadata_header_original(proof,[37;32],1,
                    ).map(Some)}
            }
        }
        fn prepare_raw_prefix(&self,stream:u32,kind:NativeRawPrefixKind,prefix:&[u8],
        )->Result<NativeRawPrefixScope,NativeCurrentReadError>{
            if stream!=1||kind!=NativeRawPrefixKind::Response||prefix.len()!=208||&prefix[..8]!=b"PRJRAW01"{return Err(NativeCurrentReadError);}
            let tag=prefix[32];
            if self.prepare_pending.load(Ordering::SeqCst){
                if self.install_in_prepare.swap(false,Ordering::SeqCst){
                    // Actual barrier ordering: driver registered; source
                    // observed wait; readiness installs before prepare returns.
                    self.prepare_pending.store(false,Ordering::SeqCst);
                    let origin=self.origin.lock().map_err(|_|NativeCurrentReadError)?.clone().ok_or(NativeCurrentReadError)?;
                    origin.notify_raw_read_ready()?;
                }
                return Ok(NativeRawPrefixScope::SourcePending);
            }
            self.prepared.lock().map_err(|_|NativeCurrentReadError)?.push(tag);
            match tag{1=>Ok(NativeRawPrefixScope::Bound(self.a.clone())),2=>Ok(NativeRawPrefixScope::Bound(self.b.clone())),3=>Ok(NativeRawPrefixScope::RegisteredOrdinary),4 if self.allow_discard=>Ok(NativeRawPrefixScope::Discard),_=>Err(NativeCurrentReadError),
            }
        }
        fn check_raw_message_current(&self,stream:u32,kind:NativeRawPrefixKind,prefix:&[u8],expected:Option<&ScopeRef>,
        )->Result<(),NativeCurrentReadError>{
            if stream!=1||kind!=NativeRawPrefixKind::Response||!self.recipient_live.load(Ordering::SeqCst){return Err(NativeCurrentReadError);}
            // Already prepaid frozen response future: admission/input close
            // does not erase an owed terminal delivery. Recipient is separate.
            let _admission_closed=self.input_closed.load(Ordering::SeqCst);
            match(prefix[32],expected){(1,Some(scope))if scope.is_same_scope(&self.a)=>Ok(()),(2,Some(scope))if scope.is_same_scope(&self.b)=>Ok(()),(3,None)=>Ok(()),_=>Err(NativeCurrentReadError),
            }
        }
        fn raw_discard_chunk(&self,stream:u32,prefix:&[u8],chunk:&[u8],
        )->Result<(),NativeCurrentReadError>{
            if stream!=1||prefix[32]!=4||chunk.iter().any(|b|*b!=0xd4){return Err(NativeCurrentReadError);}
            self.discard_bytes.fetch_add(chunk.len(),Ordering::SeqCst);Ok(())
        }
        fn finish_raw_discard(&self,stream:u32,prefix:&[u8],
        )->Result<(),NativeCurrentReadError>{
            if stream!=1||prefix[32]!=4||self.discard_bytes.load(Ordering::SeqCst)!=u32::from_be_bytes(prefix[28..32].try_into().map_err(|_|NativeCurrentReadError)?,
                    )as usize{return Err(NativeCurrentReadError);}
            self.finished.fetch_add(1,Ordering::SeqCst);Ok(())
        }
    }
    struct SinkIo;
    impl AsyncRead for SinkIo{fn poll_read(self:Pin<&mut Self>,_:&mut Context<'_>,_:&mut ReadBuf<'_>,
        )->Poll<io::Result<()>>{Poll::Pending}}
    impl AsyncWrite for SinkIo{
        fn poll_write(self:Pin<&mut Self>,_:&mut Context<'_>,value:&[u8],
        )->Poll<io::Result<usize>>{Poll::Ready(Ok(value.len()))}
        fn poll_flush(self:Pin<&mut Self>,_:&mut Context<'_>)->Poll<io::Result<()>>{Poll::Ready(Ok(()))}
        fn poll_shutdown(self:Pin<&mut Self>,_:&mut Context<'_>)->Poll<io::Result<()>>{Poll::Ready(Ok(()))}
    }
    struct ScriptIo{wire:Vec<u8>,position:usize,step:usize,pending:bool,stage_required_at:usize,adopted:Arc<AtomicBool>,reads:Arc<AtomicUsize>,
    }
    impl AsyncRead for ScriptIo{
        fn poll_read(mut self:Pin<&mut Self>,cx:&mut Context<'_>,buffer:&mut ReadBuf<'_>,
        )->Poll<io::Result<()>>{
            if self.position>=self.stage_required_at{assert!(self.adopted.load(Ordering::SeqCst),"complete actual stage adoption precedes even header9 IO");}
            if self.pending{self.pending=false;cx.waker().wake_by_ref();return Poll::Pending;}
            self.pending=true;
            let n=buffer.remaining().min(self.step).min(self.wire.len()-self.position);
            buffer.put_slice(&self.wire[self.position..self.position+n]);self.position+=n;self.reads.fetch_add(n,Ordering::SeqCst);Poll::Ready(Ok(()))
        }
    }
    struct WakeCount(AtomicUsize);
    impl Wake for WakeCount{fn wake(self:Arc<Self>){self.0.fetch_add(1,Ordering::SeqCst);}fn wake_by_ref(self:&Arc<Self>){self.0.fetch_add(1,Ordering::SeqCst);}}
    fn message(tag:u8,body:&[u8])->Vec<u8>{
        let mut message=vec![0;5+208+body.len()];message[1..5].copy_from_slice(&(208u32+body.len()as u32).to_be_bytes());message[5..13].copy_from_slice(b"PRJRAW01");message[13]=1;message[14]=if tag==3{2}else{1};message[33..37].copy_from_slice(&(body.len()as u32).to_be_bytes());message[37]=tag;message[213..].copy_from_slice(body);message
    }
    fn data_frame(payload:&[u8],end:bool,padded:bool)->Vec<u8>{
        let n=payload.len();let mut frame=vec![(n>>16)as u8,(n>>8)as u8,n as u8,0,u8::from(end)|(if padded{8}else{0}),0,0,0,1,
        ];frame.extend_from_slice(payload);frame
    }
    // Finite transport fixture original, separate from the two message
    // originals. Exact source families only; no application Source/profile.
    #[derive(Default)]
    struct TransportOriginal { live: AtomicUsize }
    struct TransportFee { original: Arc<TransportOriginal>, bytes: usize }
    // SAFETY: the finite fixture debits the complete request and actual fee Box before construction; consuming unbox physically frees that Box before returning its original debit.
    unsafe impl AllocationOwner for TransportFee {
        fn destroy(self: Box<Self>) {
            #[inline(never)] #[allow(clippy::boxed_local)]
            fn unbox(value: Box<TransportFee>) -> TransportFee { *value }
            let paid = unbox(self);
            paid.original.live.fetch_sub(paid.bytes, Ordering::SeqCst);
        }
    }
    impl TransportOriginal {
        fn charge(self: Arc<Self>, actual: &[RequestedLayout]) -> Result<Charge, FundingError> {
            let bytes = actual.iter().try_fold(Layout::new::<TransportFee>().size(), |n, part| n.checked_add(part.layout.size())).ok_or(FundingError::Capacity)?;
            self.live.fetch_add(bytes, Ordering::SeqCst);
            // SAFETY: the exact request plus this real owner Box were independently debited above; this creates no application funding or Source qualification.
            Ok(unsafe { Charge::from_prepaid_owner(Box::new(TransportFee { original: self, bytes })) })
        }
    }
    impl Drop for TransportOriginal {
        fn drop(&mut self) { assert_eq!(self.live.load(Ordering::SeqCst), 0, "all fixture transport originals retire"); }
    }
    fn same_layouts(a: &[RequestedLayout], b: &[RequestedLayout]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a,b)| a.role == b.role && a.layout == b.layout)
    }
    // SAFETY: only this fixed fixture's independently checked source families can be charged, with exact IPC and prior original debit for every concrete owner.
    unsafe impl AllocationScope for TransportOriginal {
        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, FundingError> { Err(FundingError::ScopeMismatch) }
        fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, FundingError> {
            request.total_ipc_bytes()?;
            let a = request.actual;
            use bytes::native_funding::{IpcCharge as I, IpcSubshare};
            let fixed_pseudo = ["localhost".len(), "http".len(), "/prisena.format_worker.v2.ControlLane/RunJobs".len()];
            let bytes = fixed_pseudo.iter().any(|&capacity| {
                request.ipc == I::Subshares(&[IpcSubshare { layout_index: 0, bytes: capacity }])
                    && bytes::BytesMut::native_capacity_requested_layouts(capacity).map_or(false, |expected| same_layouts(a,&expected))
            });
            let controls = request.ipc == I::Control && (
                same_layouts(a, &http::HeaderMap::<http::HeaderValue>::native_capacity_requested_layouts(0,0).map_err(|_| FundingError::InvalidRequest)?)
                || same_layouts(a, &NativeConnectionOrigin::native_stream_state_requested_layouts())
                || same_layouts(a, &NativeConnectionOrigin::stream_store_requested_layouts(4)?)
                || same_layouts(a, &NativeConnectionOrigin::frame_buffer_requested_layouts(8)?));
            if !(bytes || controls) { return Err(FundingError::ScopeMismatch); }
            self.charge(a)
        }
        fn reserve_source_request(self: Arc<Self>, source: bytes::native_funding::SourceAllocationRequest<'_>) -> Result<Charge, FundingError> {
            use bytes::native_funding::{SourceOperation as O, H2RawResponseMetadataPart as M};
            let request = source.request();
            let valid = match source.operation() {
                O::H2SendFrame => request.ipc == bytes::native_funding::IpcCharge::Control
                    && same_layouts(request.actual, &NativeConnectionOrigin::send_frame_current_requested_layouts::<Bytes>()),
                O::H2RawResponseMetadata(M::Map) => request.ipc == bytes::native_funding::IpcCharge::Control
                    && same_layouts(request.actual, &http::HeaderMap::<http::HeaderValue>::native_capacity_requested_layouts(2,0).map_err(|_| FundingError::InvalidRequest)?),
                O::H2RawResponseMetadata(M::Wire) => {
                    // The genuine issued role pays its ACTUAL full frame, not
                    // the maximum quoted backing. Its exact header/issuer is
                    // separately checked by MetadataFrame before this callback.
                    let capacity = request.actual.first().ok_or(FundingError::InvalidRequest)?.layout.size();
                    capacity > 0 && capacity <= NativeConnectionOrigin::raw_response_metadata_encoded_capacities()?[0]
                        && same_layouts(request.actual, &bytes::BytesMut::native_capacity_requested_layouts(capacity)?)
                        && request.ipc == bytes::native_funding::IpcCharge::Subshares(&[bytes::native_funding::IpcSubshare { layout_index: 0, bytes: capacity }])
                }
                O::H2RawResponseMetadata(part @ (M::ContentTypeValue | M::ModeName | M::ModeValue)) => {
                    let index = match part { M::ContentTypeValue => 1, M::ModeName => 2, M::ModeValue => 3, _ => unreachable!() };
                    let actual = NativeConnectionOrigin::raw_response_metadata_receive_bytes_layouts()?[index];
                    let capacity = actual[0].layout.size();
                    request.ipc == bytes::native_funding::IpcCharge::Subshares(&[bytes::native_funding::IpcSubshare { layout_index: 0, bytes: capacity }])
                        && same_layouts(request.actual, &actual)
                }
                _ => false,
            };
            if !valid { return Err(FundingError::ScopeMismatch); }
            self.charge(request.actual)
        }
    }
    struct ReservedOwner { paid: std::mem::ManuallyDrop<Charge> }
    // SAFETY: the fixed caller prepays both actual controller layouts and this owner Box; consuming destruction frees the Box before its retained charge.
    unsafe impl crate::native_current::NativeCurrentStreamOwner for ReservedOwner {
        fn connection_epoch(&self) -> u64 { 7 } // finite component identity only
        fn destroy(self: Box<Self>) {
            #[inline(never)] #[allow(clippy::boxed_local)]
            fn unbox(value: Box<ReservedOwner>) -> ReservedOwner { *value }
            let mut owner = unbox(self);
            // SAFETY: consuming unbox already freed this unique owner Box; its initialized charge is taken exactly once, after physical owner destruction.
            drop(unsafe { std::mem::ManuallyDrop::take(&mut owner.paid) });
        }
    }
    fn submit_actual_source(sender: &mut crate::client::SendRequest<Bytes>, route: &Arc<Route>) -> crate::SendStream<Bytes> {
        let original = Arc::new(TransportOriginal::default());
        // SAFETY: this finite component original recognizes only its fixed actual source families and prepays their complete owners; it supplies no application Source/profile.
        let scope = unsafe { ScopeRef::from_prepaid_scope(original.clone()) };
        let layouts = crate::native_current::NativeCurrentStreamRequest::requested_layouts().unwrap();
        let actual = [RequestedLayout { role: bytes::native_funding::Role::Backing, layout: layouts[0] }, RequestedLayout { role: bytes::native_funding::Role::Backing, layout: layouts[1] }, RequestedLayout { role: bytes::native_funding::Role::Backing, layout: Layout::new::<ReservedOwner>() }];
        let paid = original.charge(&actual).unwrap();
        let erased: Arc<dyn NativeRawReadResolver> = route.clone();
        // SAFETY: the Weak aliases this same fixture's existing canonical route; the real reservation and original scope are independently supplied below.
        let required = unsafe { NativeRawResponseRequired::from_actual_raw_job_request(Arc::downgrade(&erased)) };
        // SAFETY: this independently paid fixed structural fixture scope belongs to the same actual connection; it never pays the separate A/B message originals.
        let base = unsafe { bytes::native_funding::ConnectionControlScopeRef::from_prepaid_scope(scope.clone()) };
        // SAFETY: the actual controller layouts and this concrete ReservedOwner Box were charged before construction; the affine same-connection API still checks source eligibility.
        let request = unsafe { crate::native_current::NativeCurrentStreamRequest::from_prepaid_owner(Box::new(ReservedOwner { paid: std::mem::ManuallyDrop::new(paid) })) }
            .attach_physical_scope(scope.clone()).attach_connection_control_base(base).attach_raw_response_required(required);
        let reservation = sender.reserve_native_current_stream(request).unwrap();
        let mut request = http::Request::builder().method("POST").uri("http://localhost/prisena.format_worker.v2.ControlLane/RunJobs").body(()).unwrap();
        *request.headers_mut() = http::HeaderMap::try_with_native_capacity(0,0,&scope).unwrap();
        let (_response, send) = sender.send_request_reserved(request, false, reservation).unwrap();
        let origin = sender.native_connection_origin();
        *route.origin.lock().unwrap() = Some(origin.clone());
        // This raw-body fixture independently admits the real fixed metadata
        // schema through the SAME actual reserved stream/issuer/physical scope.
        // It does not claim server/network or complete application acceptance.
        let mut payload = Vec::new();
        for (name,value) in std::iter::once((":status","200")).chain(NativeConnectionOrigin::raw_response_metadata_fields()) {
            payload.extend([0x10,name.len() as u8]); payload.extend(name.as_bytes()); payload.push(value.len() as u8); payload.extend(value.as_bytes());
        }
        let header = [0,0,payload.len() as u8,1,4,0,0,0,1];
        let role = match origin.before_client_frame(&header).unwrap() {
            crate::native_raw_response_metadata::ClientFramePlan::Metadata(role) => role,
            _ => panic!("actual reservation must issue its fixed metadata role"),
        };
        let mut wire = role.allocate_wire().unwrap(); wire.extend_from_slice(&header); wire.extend_from_slice(&payload);
        let headers = role.decode(wire, usize::MAX, &mut crate::hpack::Decoder::new(4096)).unwrap();
        assert_eq!(headers.pseudo().status, Some(http::StatusCode::OK));
        assert_eq!(headers.fields().len(), 2);
        assert!(headers.fields().has_only_native_scope(&scope));
        drop(headers);
        send
    }
    #[tokio::test]
    async fn actual_raw_marker_without_reserved_source_is_refused_before_staging_or_message_payment() {
        let a = Arc::new(Original::default()); let b = Arc::new(Original::default()); let route = route(&a,&b,false);
        let (mut sender, _connection) = crate::client::handshake(SinkIo).await.unwrap();
        let erased: Arc<dyn NativeRawReadResolver> = route.clone();
        let mut request = http::Request::builder().method("POST").uri("http://localhost/prisena.format_worker.v2.ControlLane/RunJobs").body(()).unwrap();
        // SAFETY: refusal-only fixture using its existing canonical route; this marker grants neither the deliberately absent reservation nor original payment.
        request.extensions_mut().insert(unsafe { NativeRawResponseRequired::from_actual_raw_job_request(Arc::downgrade(&erased)) });
        assert!(sender.send_request(request,false).is_err(), "a private marker does not replace actual reservation and its original scope");
        assert!(!route.adopted.load(Ordering::SeqCst));
        assert_eq!(a.calls.load(Ordering::SeqCst),0); assert_eq!(b.calls.load(Ordering::SeqCst),0);
    }
    async fn actual_source(route:&Arc<Route>,
    )->(crate::client::SendRequest<Bytes>,crate::client::Connection<SinkIo,Bytes>,crate::SendStream<Bytes>,NativeConnectionOrigin,
    ){
        let(mut sender,connection)=crate::client::handshake(SinkIo).await.unwrap();
        let send = submit_actual_source(&mut sender, route);
        let origin=sender.native_connection_origin();*route.origin.lock().unwrap()=Some(origin.clone());
        (sender,connection,send,origin)
    }
    fn framed(wire:Vec<u8>,step:usize,route:&Arc<Route>,origin:NativeConnectionOrigin,
    )->(FramedRead<ScriptIo>,Arc<AtomicUsize>){
        let reads=Arc::new(AtomicUsize::new(0));
        let io=ScriptIo{wire,position:0,step,pending:true,stage_required_at:0,adopted:route.adopted.clone(),reads:reads.clone(),
        };
        let inner=tokio_util::codec::length_delimited::Builder::new().big_endian().length_field_length(3).length_adjustment(9).num_skip(0).new_read(io);
        let mut reader=FramedRead::new(inner);reader.set_native_ping_origin(origin);(reader,reads)
    }
    fn route(a:&Arc<Original>,b:&Arc<Original>,allow_discard:bool)->Arc<Route>{Arc::new(Route{a:scope(a),b:scope(b),origin:Mutex::new(None),prepared:Mutex::new(Vec::new()),adopted:Arc::new(AtomicBool::new(false)),discard_bytes:AtomicUsize::new(0),finished:AtomicUsize::new(0),allow_discard,
        prepare_pending:AtomicBool::new(false),install_in_prepare:AtomicBool::new(false),input_closed:AtomicBool::new(false),recipient_live:AtomicBool::new(true),local_charge:Mutex::new(None),use_local:false,
        })}
    fn next(reader:&mut FramedRead<ScriptIo>,cx:&mut Context<'_>,
    )->Option<Result<frame::Data,io::Error>>{
        for _ in 0..100000{
            match reader.poll_native_frame(cx){Poll::Pending=>{}
                Poll::Ready(None)=>return None,Poll::Ready(Some(Ok(ReadFrame::Data(data))))=>return Some(Ok(data)),Poll::Ready(Some(Err(error)))=>return Some(Err(error)),_=>panic!("actual raw source path only"),
            }
        }
        panic!("actual IO lost its Pending/wake progress");
    }
    fn stop_at_body_pending(reader:&mut FramedRead<ScriptIo>,cx:&mut Context<'_>){
        for _ in 0..100000{
            match reader.poll_native_frame(cx){Poll::Ready(Some(Ok(ReadFrame::Data(data))))=>assert!(data.native_is_metadata()),Poll::Pending=>{if reader.native_frame.frame.is_some(){return;}}
                _=>panic!("expected actual paid body pending"),
            }
        }
        panic!("did not reach actual body pending");
    }
    #[tokio::test]
    async fn actual_source_pending_registers_driver_before_prepare_and_wakes_in_both_install_orders(){
        for during_prepare in [false,true]{
            let a=Arc::new(Original::default());let b=Arc::new(Original::default());let route=route(&a,&b,false);route.prepare_pending.store(true,Ordering::SeqCst);route.install_in_prepare.store(during_prepare,Ordering::SeqCst);
            let(_sender,_connection,_send,origin)=actual_source(&route).await;let expected=message(1,b"once-after-real-source-ready");let(mut reader,reads)=framed(data_frame(&expected,true,false),5,&route,origin.clone(),
            );
            let wake=Arc::new(WakeCount(AtomicUsize::new(0)));let waker=Waker::from(wake.clone());let mut cx=Context::from_waker(&waker);let before;
            loop{
                let count=wake.0.load(Ordering::SeqCst);
                match reader.poll_native_frame(&mut cx){Poll::Ready(Some(Ok(ReadFrame::Data(data))))=> {
                        assert!(data.native_is_metadata())
                    }
                    Poll::Pending=>{
                    if reader.native_frame.raw.as_ref().map_or(false, |raw|raw.stage.prefix_ready())&&reads.load(Ordering::SeqCst)==222{
                        before=count;break;
                    }
                }
                    _=>panic!("source wait cannot create body or EOF"),
                }
            }
            assert!(reader.native_frame.raw.as_ref().unwrap().stage.prefix_ready());assert_eq!(a.calls.load(Ordering::SeqCst),0);assert!(reader.native_frame.frame.is_none());
            if during_prepare{assert!(wake.0.load(Ordering::SeqCst)>before,"install between register and returning wait cannot lose wake");}
            else{route.prepare_pending.store(false,Ordering::SeqCst);origin.notify_raw_read_ready().unwrap();assert!(wake.0.load(Ordering::SeqCst)>before);}
            let mut visible=Vec::new();while let Some(data)=next(&mut reader,&mut cx){visible.extend_from_slice(data.unwrap().payload());}
            assert_eq!(visible,expected);assert_eq!(*route.prepared.lock().unwrap(),[1]);assert_eq!(a.calls.load(Ordering::SeqCst),1,"same message constructs exactly one backing after true source-ready");
        }
    }
    #[tokio::test]
    async fn actual_paid_response_pending_preserves_owed_delivery_after_admission_close_but_rechecks_recipient(){
        for recipient_lost in [false,true]{
            let a=Arc::new(Original::default());let b=Arc::new(Original::default());let route=route(&a,&b,false);let(_sender,_connection,_send,origin)=actual_source(&route).await;let expected=message(1,b"prepaid-terminal-after-close");let(mut reader,reads)=framed(data_frame(&expected,true,false),2,&route,origin);
            let waker=Waker::from(Arc::new(WakeCount(AtomicUsize::new(0))));let mut cx=Context::from_waker(&waker);stop_at_body_pending(&mut reader,&mut cx);let before=reads.load(Ordering::SeqCst);assert!(a.live.load(Ordering::SeqCst)>0);assert_eq!(a.calls.load(Ordering::SeqCst),1);
            route.input_closed.store(true,Ordering::SeqCst);route.recipient_live.store(!recipient_lost,Ordering::SeqCst);
            if recipient_lost{
                match reader.poll_native_frame(&mut cx){Poll::Ready(Some(Err(error)))=> {
                        assert_eq!(error.kind(),io::ErrorKind::PermissionDenied)
                    }
                    _=>panic!("lost recipient fence must stop before more body IO"),
                }
                assert_eq!(reads.load(Ordering::SeqCst),before);assert!(a.live.load(Ordering::SeqCst)>0,"pending backing debt is retained");
            }else{let mut visible=Vec::new();while let Some(data)=next(&mut reader,&mut cx){visible.extend_from_slice(data.unwrap().payload());}assert_eq!(visible,expected);assert_eq!(a.calls.load(Ordering::SeqCst),1);}
            drop(reader);assert_eq!(a.live.load(Ordering::SeqCst),0);
        }
    }
    struct StagePayment{principal:Arc<AtomicUsize>,amount:usize,fee_group:usize,stage_group:usize,
    }
    // SAFETY: finite original-paid stage oracle. Charge can return principal
    // only after BOTH actual StageBox and its own FeeOwner are System-freed.
    unsafe impl AllocationOwner for StagePayment{
        fn destroy(self:Box<Self>){
            #[inline(never)] #[allow(clippy::boxed_local)]
            fn unbox(owner:Box<StagePayment>)->StagePayment{*owner}
            let paid=unbox(self);system_probe::released(paid.stage_group,1);system_probe::released(paid.fee_group,1);paid.principal.fetch_sub(paid.amount,Ordering::SeqCst);
        }
    }
    fn local_route(a:&Arc<Original>,b:&Arc<Original>,principal:&Arc<AtomicUsize>,
    )->(Arc<Route>, *const u8){
        let mut value=route(a,b,false);Arc::get_mut(&mut value).unwrap().use_local=true;
        let amount=native_raw_read_stage_requested_layout().size()+NativeConnectionOrigin::raw_read_stage_fixed_ipc_bytes()+Layout::new::<StagePayment>().size();principal.fetch_add(amount,Ordering::SeqCst);let owner=Box::new(StagePayment{principal:principal.clone(),amount,fee_group:1,stage_group:2,
        });let pointer=(&*owner as *const StagePayment).cast();
        // SAFETY: exact finite source original was committed before the owner
        // constructor and before marker/stage/IO, not quantity-derived currency.
        *value.local_charge.lock().unwrap()=Some(unsafe{Charge::from_prepaid_owner(owner)});(value,pointer)
    }
    #[tokio::test]
    async fn actual_local_stage_charge_waits_for_system_epoch_box_and_children_not_storage_field_drop(){
        let a=Arc::new(Original::default());let b=Arc::new(Original::default());let principal=Arc::new(AtomicUsize::new(0));let(route,fee_pointer)=local_route(&a,&b,&principal);let(_sender,_connection,_send,origin)=actual_source(&route).await;
        system_probe::begin();assert_eq!(system_probe::register(),1);system_probe::bind(fee_pointer,Layout::new::<StagePayment>());assert_eq!(system_probe::register(),2);
let expected=message(1,b"separate-message-original");let(mut reader,_)=framed(data_frame(&expected,true,false),3,&route,origin);
        let waker=Waker::from(Arc::new(WakeCount(AtomicUsize::new(0))));let mut cx=Context::from_waker(&waker);let mut delivered=None;
        while let Some(data)=next(&mut reader,&mut cx){let data=data.unwrap();if !data.native_is_metadata(){delivered=Some(data.into_payload());}}
        assert!(principal.load(Ordering::SeqCst)>0);assert!(a.live.load(Ordering::SeqCst)>0);assert_eq!(system_probe::constructed(),2);drop(reader);
        assert_eq!(principal.load(Ordering::SeqCst),0,"actual stage System free and all owned children precede its exact local credit");assert!(a.live.load(Ordering::SeqCst)>0,"already delivered Byte alias retains its distinct original loan");drop(delivered);assert_eq!(a.live.load(Ordering::SeqCst),0);system_probe::stop();
    }
    #[tokio::test]
    async fn actual_local_stage_child_panic_keeps_whole_charge_after_real_epoch_box_free(){
        let a=Arc::new(Original::default());let b=Arc::new(Original::default());let principal=Arc::new(AtomicUsize::new(0));let(route,fee_pointer)=local_route(&a,&b,&principal);let(_sender,_connection,_send,origin)=actual_source(&route).await;
        system_probe::begin();assert_eq!(system_probe::register(),1);system_probe::bind(fee_pointer,Layout::new::<StagePayment>());assert_eq!(system_probe::register(),2);
let(mut reader,_)=framed(data_frame(&message(1,b"unfinished-child"),true,false),2,&route,origin,
        );
        let waker=Waker::from(Arc::new(WakeCount(AtomicUsize::new(0))));let mut cx=Context::from_waker(&waker);stop_at_body_pending(&mut reader,&mut cx);a.panic_destroy.store(true,Ordering::SeqCst);
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(||drop(reader))).is_err());system_probe::released(2,1);
        assert!(std::panic::catch_unwind(||system_probe::released(1,1)).is_err(),"actual fee owner remains physically held, not refunded by field Drop");assert!(principal.load(Ordering::SeqCst)>0);assert!(a.live.load(Ordering::SeqCst)>0);system_probe::stop();
    }
    struct ServerWire{wire:Vec<u8>,position:usize,pending:bool,reads:Arc<AtomicUsize>,
    }
    impl AsyncRead for ServerWire{
        fn poll_read(mut self:Pin<&mut Self>,cx:&mut Context<'_>,buffer:&mut ReadBuf<'_>,
        )->Poll<io::Result<()>>{
            if self.pending{self.pending=false;cx.waker().wake_by_ref();return Poll::Pending;}
            self.pending=true;let n=buffer.remaining().min(7).min(self.wire.len()-self.position);buffer.put_slice(&self.wire[self.position..self.position+n]);self.position+=n;self.reads.fetch_add(n,Ordering::SeqCst);Poll::Ready(Ok(()))
        }
    }
    impl AsyncWrite for ServerWire{
        fn poll_write(self:Pin<&mut Self>,_:&mut Context<'_>,value:&[u8],
        )->Poll<io::Result<usize>>{Poll::Ready(Ok(value.len()))}
        fn poll_flush(self:Pin<&mut Self>,_:&mut Context<'_>)->Poll<io::Result<()>>{Poll::Ready(Ok(()))}
        fn poll_shutdown(self:Pin<&mut Self>,_:&mut Context<'_>)->Poll<io::Result<()>>{Poll::Ready(Ok(()))}
    }
    #[derive(Default)]
    struct ServerRoute{captured:AtomicBool,raw_calls:AtomicUsize,
    }
    // SAFETY: finite actual server IO refusal fixture, no original or scope can
    // be returned. Inherited server origin must be observed before frame reads.
    unsafe impl crate::native_read::NativeCurrentReadResolver for ServerRoute{
        fn server_connection_origin(&self,lane:crate::native_read::NativeServerLane,_origin:NativeConnectionOrigin,
        )->Result<(),NativeCurrentReadError>{if lane!=crate::native_read::NativeServerLane::Control{return Err(NativeCurrentReadError);}self.captured.store(true,Ordering::SeqCst);Ok(())}
        fn before_frame(&self,_:&[u8;9])->Result<Option<ScopeRef>,NativeCurrentReadError>{Ok(None)}
        fn before_frame_on_server(&self,_:crate::native_read::NativeServerLane,_:&[u8;9],
        )->Result<Option<ScopeRef>,NativeCurrentReadError>{if !self.captured.load(Ordering::SeqCst){return Err(NativeCurrentReadError);}Ok(None)}
        fn raw_message_kind_on_server(&self,_:crate::native_read::NativeServerLane,_:u32,
        )->Result<Option<NativeRawPrefixKind>,NativeCurrentReadError>{self.raw_calls.fetch_add(1,Ordering::SeqCst);Ok(None)}
    }
    fn request_headers_wire(mode:&[u8],content:&[u8],method_post:bool)->Vec<u8>{
        fn string(out:&mut Vec<u8>,bytes:&[u8]){assert!(bytes.len()<127);out.push(bytes.len()as u8);out.extend_from_slice(bytes);}
        let mut hpack=vec![if method_post{0x83}else{0x82},0x86,0x01];string(&mut hpack,b"localhost");hpack.push(0x04);string(&mut hpack,b"/prisena.format_worker.v2.ControlLane/RunJobs");hpack.extend([0x0f,0x10]);string(&mut hpack,content);hpack.push(0x00);string(&mut hpack,b"x-prisena-job-channel-source-mode");string(&mut hpack,mode);
        let n=hpack.len();let mut frame=vec![(n>>16)as u8,(n>>8)as u8,n as u8,1,4,0,0,0,1];frame.extend(hpack);frame
    }
    #[tokio::test]
    async fn actual_server_invalid_private_profile_refuses_after_data_header_before_one_body_byte(){
        for(mode,content,post)in [(b"raw-v2".as_slice(),b"application/grpc".as_slice(),true),(b"raw-v1".as_slice(),b"text/plain".as_slice(),true),(b"raw-v1".as_slice(),b"application/grpc".as_slice(),false),
        ]{
            let mut wire=b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n".to_vec();wire.extend([0,0,0,4,0,0,0,0,0]);wire.extend(request_headers_wire(mode,content,post));let expected_reads=wire.len()+9;wire.extend(data_frame(b"must-stay-unread",false,false));
            let reads=Arc::new(AtomicUsize::new(0));let io=ServerWire{wire,position:0,pending:true,reads:reads.clone(),
            };let route=Arc::new(ServerRoute::default());let erased:Arc<dyn crate::native_read::NativeCurrentReadResolver>=route.clone();
            // SAFETY: exact finite actual inherited Control server IO; this
            // fixture never returns a Scope, sponsor or Source authority.
            let hook=unsafe{crate::native_read::NativeCurrentReadHook::from_existing_control_registry(erased)};
            let mut builder=crate::server::Builder::new();builder.native_current_read_hook(hook);let mut connection=builder.handshake::<_,Bytes>(io).await.unwrap();let mut accepted=Vec::new();
            loop{match connection.accept().await{Some(Ok(request))=>accepted.push(request),Some(Err(error))=>{assert_eq!(error.get_io().map(io::Error::kind),Some(io::ErrorKind::PermissionDenied));break;}
                    None=>panic!("invalid private framing cannot become ordinary EOF"),
                }}
            assert_eq!(reads.load(Ordering::SeqCst),expected_reads,"no ordinary body read-ahead for invalid private profile");assert_eq!(route.raw_calls.load(Ordering::SeqCst),0,"invalid framing cannot ask any source for a payer");assert_eq!(accepted.len(),1);
        }
    }
    #[tokio::test]
    async fn actual_generic_server_without_source_hook_ignores_private_labels_and_reads_ordinary_body(){
        let expected=b"ordinary-same-private-labels";let mut wire=b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n".to_vec();wire.extend([0,0,0,4,0,0,0,0,0]);wire.extend(request_headers_wire(b"raw-v2",b"text/plain",true));wire.extend(data_frame(expected,true,false));let total=wire.len();
        let reads=Arc::new(AtomicUsize::new(0));let io=ServerWire{wire,position:0,pending:true,reads:reads.clone(),
        };system_probe::begin();
        let mut connection=crate::server::Builder::new().handshake::<_,Bytes>(io).await.unwrap();let(request,_response)=connection.accept().await.unwrap().unwrap();let mut body=request.into_body();let mut visible=Vec::new();
        loop{
            let next=std::future::poll_fn(|cx|{
                if let Poll::Ready(data)=body.poll_data(cx){return Poll::Ready(data);}
                match connection.poll_accept(cx){Poll::Ready(Some(Err(error)))=> {
                        panic!("ordinary default server failed: {error}")
                    }
                    Poll::Ready(Some(Ok(_)))=>panic!("only one ordinary request"),_=>{}}
                body.poll_data(cx)
            }).await;
            match next{Some(Ok(bytes))=>{assert!(bytes.native_funding_scope().is_none());visible.extend_from_slice(&bytes);body.flow_control().release_capacity(bytes.len()).unwrap();}
                Some(Err(error))=>panic!("ordinary DATA failed: {error}"),None=>break,
            }
        }
        assert_eq!(visible,expected);assert_eq!(reads.load(Ordering::SeqCst),total);assert_eq!(system_probe::constructed(),0,"no native controller/owner allocation without a trusted source hook");drop(connection);drop(body);system_probe::stop();
    }
    #[tokio::test]
    async fn actual_ordinary_partial_header_then_raw_marker_finishes_old_frame_before_stage_adoption(){
        let a=Arc::new(Original::default());let b=Arc::new(Original::default());let route=route(&a,&b,false);
        let(mut sender,_connection)=crate::client::handshake(SinkIo).await.unwrap();let origin=sender.native_connection_origin();*route.origin.lock().unwrap()=Some(origin.clone());
        let ordinary_settings=[0,0,0,4,0,0,0,0,0];let expected=message(1,b"native-after-old-header");let mut wire=ordinary_settings.to_vec();wire.extend(data_frame(&expected,true,false));
        let(mut reader,reads)=framed(wire,3,&route,origin);reader.inner.get_mut().stage_required_at=9;
        let wake=Arc::new(WakeCount(AtomicUsize::new(0)));let waker=Waker::from(wake.clone());let mut cx=Context::from_waker(&waker);
        while reader.native_frame.header_read<3{assert!(reader.poll_native_frame(&mut cx).is_pending());}
        assert_eq!(reads.load(Ordering::SeqCst),3);assert!(reader.native_frame.epoch.is_none());assert!(!route.adopted.load(Ordering::SeqCst));
        let _send = submit_actual_source(&mut sender, &route);
        loop{match reader.poll_native_frame(&mut cx){Poll::Pending=>{}
                Poll::Ready(Some(Ok(ReadFrame::Bytes(bytes,scope))))=>{assert_eq!(&bytes[..],&ordinary_settings);assert!(scope.is_none());break;}
                _=>panic!("new marker must not break the already-started ordinary frame"),
            }}
        assert_eq!(reads.load(Ordering::SeqCst),9);assert!(reader.native_frame.epoch.is_none());assert!(!route.adopted.load(Ordering::SeqCst));
        let mut visible=Vec::new();while let Some(data)=next(&mut reader,&mut cx){visible.extend_from_slice(data.unwrap().payload());}
        assert_eq!(visible,expected);assert!(route.adopted.load(Ordering::SeqCst));assert!(wake.0.load(Ordering::SeqCst)>0);assert_eq!(a.live.load(Ordering::SeqCst),0);
    }
    #[tokio::test]
    async fn actual_framed_read_one_physical_data_a_b_ordinary_a_pending_retains_every_original_and_flow(){
        let a=Arc::new(Original::default());let b=Arc::new(Original::default());let route=route(&a,&b,false);
        let(_sender,_connection,_send,origin)=actual_source(&route).await;
        let messages=[message(1,b"first-A"),message(2,b"first-B"),message(3,b"registered-ordinary"),message(1,b"last-A"),
        ];
        let wirebody=messages.concat();let wirelen=wirebody.len();let (mut reader,reads)=framed(data_frame(&wirebody,true,false),3,&route,origin);
        let wake=Arc::new(WakeCount(AtomicUsize::new(0)));let waker=Waker::from(wake.clone());let mut cx=Context::from_waker(&waker);
        system_probe::begin();
        let mut visible=Vec::new();let mut flow=0;let mut content=0;let mut ends=0;let mut payloads=Vec::new();
        while let Some(data)=next(&mut reader,&mut cx){let data=data.unwrap();flow+=data.flow_controlled_len();content+=data.content_len();ends+=usize::from(data.is_end_stream());if !data.native_is_metadata(){visible.extend_from_slice(data.payload());payloads.push(data.into_payload());}}
        assert_eq!(visible,wirebody);assert_eq!(flow,wirelen);assert_eq!(content,wirelen);assert_eq!(ends,1);assert_eq!(reads.load(Ordering::SeqCst),9+wirelen);assert!(wake.0.load(Ordering::SeqCst)>10);
        assert_eq!(*route.prepared.lock().unwrap(),[1,2,3,1]);assert_eq!(payloads.len(),4);
        for(payload,tag)in payloads.iter().zip([1,2,3,1]){match(tag,payload.native_funding_scope()){(1,Some(scope))=>assert!(scope.is_same_scope(&route.a)),(2,Some(scope))=>assert!(scope.is_same_scope(&route.b)),(3,None)=>{}
                _=>panic!("one physical DATA cannot merge originals"),
            }}
        let late=payloads[0].clone();drop(payloads);assert!(a.live.load(Ordering::SeqCst)>0);assert_eq!(b.live.load(Ordering::SeqCst),0);drop(late);assert_eq!(a.live.load(Ordering::SeqCst),0);
        assert_eq!(system_probe::constructed(),1,"one actual selected source epoch Box");drop(reader);system_probe::released(0,1);system_probe::stop();
    }
    #[tokio::test]
    async fn raw_run_jobs_window_update_preserves_partial_native_message() {
        let original = Arc::new(Original::default());
        let other = Arc::new(Original::default());
        let route = route(&original, &other, false);
        let (_sender, _connection, _send, origin) = actual_source(&route).await;
        let native = message(1, b"retained native event");
        let ordinary = message(3, b"ordinary event after native work");
        let split = 31; // HTTP/2 control can interleave a fragmented gRPC message.
        let mut wire = data_frame(&native[..split], false, false);
        let update = frame::WindowUpdate::new(1.into(), 32_768);
        update.encode(&mut wire);
        wire.extend(data_frame(&native[split..], false, false));
        wire.extend(data_frame(&ordinary, false, false));
        let extent = wire.len();
        let (mut reader, reads) = framed(wire, 2, &route, origin);

        let mut saw_update = false;
        let mut visible = Vec::new();
        while let Some(frame) = std::future::poll_fn(|cx| Pin::new(&mut reader).poll_next(cx)).await {
            match frame.expect("flow control on live raw RunJobs must preserve the connection") {
                Frame::WindowUpdate(actual) => {
                    assert_eq!(actual, update);
                    assert!(!saw_update);
                    assert!(visible.is_empty());
                    assert_eq!(original.calls.load(Ordering::SeqCst), 0);
                    saw_update = true;
                }
                Frame::Data(data) if !data.native_is_metadata() => {
                    assert!(saw_update);
                    let payload = data.into_payload();
                    if visible.is_empty() {
                        assert!(payload.has_only_native_scope(&route.a));
                    } else {
                        assert!(!payload.is_native_funded());
                    }
                    visible.extend_from_slice(&payload);
                }
                Frame::Data(_) => {}
                _ => panic!("unexpected frame"),
            }
        }
        assert!(saw_update);
        assert_eq!(visible, [native, ordinary].concat());
        assert_eq!(reads.load(Ordering::SeqCst), extent);
        assert_eq!(*route.prepared.lock().unwrap(), [1, 3]);
        assert_eq!(original.live.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn raw_run_jobs_window_update_keeps_frame_validation() {
        for (length, increment, reason, body_read) in [
            (4, 0, Reason::PROTOCOL_ERROR, 4),
            (3, 1, Reason::PROTOCOL_ERROR, 0),
            (16_385, 1, Reason::FRAME_SIZE_ERROR, 0),
        ] {
            let original = Arc::new(Original::default());
            let other = Arc::new(Original::default());
            let route = route(&original, &other, false);
            let (_sender, _connection, _send, origin) = actual_source(&route).await;
            let mut wire = Vec::new();
            frame::WindowUpdate::new(1.into(), increment).encode(&mut wire);
            wire[..3].copy_from_slice(&u32::to_be_bytes(length)[1..]);
            let (mut reader, reads) = framed(wire, 1, &route, origin);
            reader.set_max_frame_size(DEFAULT_MAX_FRAME_SIZE as usize);
            let received = std::future::poll_fn(|cx| Pin::new(&mut reader).poll_next(cx)).await;
            assert_eq!(
                crate::Error::from(received.unwrap().unwrap_err()).reason(),
                Some(reason)
            );
            assert_eq!(reads.load(Ordering::SeqCst), frame::HEADER_LEN + body_read);
            assert_eq!(original.calls.load(Ordering::SeqCst), 0);
        }
    }

    #[tokio::test]
    async fn actual_framed_read_prefix_crosses_frames_and_full_64k_body_remains_message_scoped(){
        let a=Arc::new(Original::default());let b=Arc::new(Original::default());let route=route(&a,&b,false);
        let(_sender,_connection,_send,origin)=actual_source(&route).await;
        let expected=message(1,&vec![0xa1;65536]);let mut wire=Vec::new();let mut cuts=vec![2,17,194];cuts.extend(std::iter::repeat_n(8192,8));let mut at=0;
        for n in cuts{if at==expected.len(){break;}let end=(at+n).min(expected.len());wire.extend(data_frame(&expected[at..end],end==expected.len(),false));at=end;}
        assert_eq!(at,expected.len());let(mut reader,_)=framed(wire,11,&route,origin);
        let waker=Waker::from(Arc::new(WakeCount(AtomicUsize::new(0))));let mut cx=Context::from_waker(&waker);let mut visible=Vec::new();let mut flow=0;let mut ends=0;
        while let Some(data)=next(&mut reader,&mut cx){let data=data.unwrap();flow+=data.flow_controlled_len();ends+=usize::from(data.is_end_stream());visible.extend_from_slice(data.payload());if !data.native_is_metadata(){assert!(data.payload().native_funding_scope().map_or(false, |scope|scope.is_same_scope(&route.a)));}}
        assert_eq!(visible,expected);assert_eq!(flow,expected.len());assert_eq!(ends,1);assert_eq!(*route.prepared.lock().unwrap(),[1]);drop(reader);assert_eq!(a.live.load(Ordering::SeqCst),0);
    }
    #[tokio::test]
    async fn actual_framed_read_quota_refuses_before_body_io_and_never_falls_back_ordinary(){
        let a=Arc::new(Original::default());a.refuse.store(true,Ordering::SeqCst);let b=Arc::new(Original::default());let route=route(&a,&b,false);
        let(_sender,_connection,_send,origin)=actual_source(&route).await;let(mut reader,reads)=framed(data_frame(&message(1,b"unread-real-body"),true,false),7,&route,origin,
        );
        let waker=Waker::from(Arc::new(WakeCount(AtomicUsize::new(0))));let mut cx=Context::from_waker(&waker);
        loop{match next(&mut reader,&mut cx){Some(Ok(data))=>assert!(data.native_is_metadata()),Some(Err(error))=>{assert_eq!(error.kind(),io::ErrorKind::PermissionDenied);break;}
                None=>panic!("quota cannot become successful EOF"),
            }}
        assert_eq!(reads.load(Ordering::SeqCst),9+213);assert_eq!(a.calls.load(Ordering::SeqCst),1);assert_eq!(a.live.load(Ordering::SeqCst),0);assert!(reader.native_frame.frame.is_none());
    }
    #[tokio::test]
    async fn actual_known_discard_validates_real_body_releases_prefix_once_and_next_message_is_intact(){
        let a=Arc::new(Original::default());let b=Arc::new(Original::default());let route=route(&a,&b,true);
        let(_sender,_connection,_send,origin)=actual_source(&route).await;let dropped=message(4,&[0xd4;31]);let kept=message(2,b"after-ended-original");let wirebody=[dropped.clone(),kept.clone()].concat();let(mut reader,_)=framed(data_frame(&wirebody,true,false),2,&route,origin);
        let waker=Waker::from(Arc::new(WakeCount(AtomicUsize::new(0))));let mut cx=Context::from_waker(&waker);let mut visible=Vec::new();let mut flow=0;let mut released=0;
        while let Some(data)=next(&mut reader,&mut cx){let data=data.unwrap();flow+=data.flow_controlled_len();released+=data.auto_release_len();visible.extend_from_slice(data.payload());}
        assert_eq!(visible,kept);assert_eq!(flow,wirebody.len());assert_eq!(released,dropped.len());assert_eq!(route.discard_bytes.load(Ordering::SeqCst),31);assert_eq!(route.finished.load(Ordering::SeqCst),1);assert_eq!(*route.prepared.lock().unwrap(),[4,2]);assert_eq!(a.calls.load(Ordering::SeqCst),0);assert_eq!(b.live.load(Ordering::SeqCst),0);
    }
}

/// Actual fixed native receiver source bounds. The selected server factory
/// separately verifies the default receive-frame configuration before use.
pub(crate) fn native_read_source_capacities(
    header_list_bytes: usize,
) -> Result<[usize; 3], bytes::native_funding::Error> {
    let frame = DEFAULT_MAX_FRAME_SIZE as usize;
    let wire = frame
        .checked_add(frame::HEADER_LEN)
        .ok_or(bytes::native_funding::Error::Capacity)?;
    let partial = calc_max_continuation_frames(header_list_bytes, frame)
        .checked_add(2)
        .and_then(|n| n.checked_mul(frame))
        .ok_or(bytes::native_funding::Error::Capacity)?;
    Ok([wire, partial, frame])
}
#[cfg(test)]
mod native_read_source_bounds_tests {
    #[test]
    fn actual_default_frame_and_existing_continuation_limit_define_source_capacities() {
        assert_eq!(
            super::native_read_source_capacities(65536).unwrap(),
            [16393, 114688, 16384]
        );
        assert!(super::native_read_source_capacities(usize::MAX).is_err());
    }
}
