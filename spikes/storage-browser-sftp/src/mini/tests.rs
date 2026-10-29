//! Deterministic engine tests against a scripted in-memory SFTP server.
//! These are design-correctness evidence for the codec's ordering, settling
//! and attribution rules; container runs provide the protocol evidence.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::{BufMut, Bytes, BytesMut};
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::wire::{self, Limits};
use super::{Engine, EngineError, ListOptions, Pipe, PipeEvent};

struct MemPipe {
    tx: mpsc::UnboundedSender<Bytes>,
    rx: mpsc::UnboundedReceiver<Bytes>,
}

impl Pipe for MemPipe {
    async fn send(&mut self, frame: Bytes) -> Result<(), String> {
        self.tx.send(frame).map_err(|_| "server gone".to_string())
    }
    async fn recv(&mut self) -> PipeEvent {
        match self.rx.recv().await {
            Some(b) => PipeEvent::Data(b),
            None => PipeEvent::Closed,
        }
    }
}

#[derive(Debug, Clone)]
struct Req {
    kind: u8,
    id: u32,
    arg: Vec<u8>,
}

fn parse(frame: &[u8]) -> Req {
    let kind = frame[4];
    if kind == wire::FXP_INIT {
        return Req {
            kind,
            id: 0,
            arg: vec![],
        };
    }
    let id = u32::from_be_bytes(frame[5..9].try_into().unwrap());
    let arg = if frame.len() >= 13 {
        let n = u32::from_be_bytes(frame[9..13].try_into().unwrap()) as usize;
        frame[13..13 + n].to_vec()
    } else {
        vec![]
    };
    Req { kind, id, arg }
}

fn reply(kind: u8, id: Option<u32>, body: impl FnOnce(&mut BytesMut)) -> Bytes {
    let mut b = BytesMut::new();
    b.put_u32(0);
    b.put_u8(kind);
    if let Some(id) = id {
        b.put_u32(id);
    }
    body(&mut b);
    let len = (b.len() - 4) as u32;
    b[0..4].copy_from_slice(&len.to_be_bytes());
    b.freeze()
}

fn status(id: u32, code: u32) -> Bytes {
    reply(wire::FXP_STATUS, Some(id), |b| {
        b.put_u32(code);
        b.put_u32(0);
        b.put_u32(0);
    })
}

fn handle(id: u32, h: &[u8]) -> Bytes {
    reply(wire::FXP_HANDLE, Some(id), |b| {
        b.put_u32(h.len() as u32);
        b.put_slice(h);
    })
}

fn names(id: u32, ns: &[&[u8]]) -> Bytes {
    reply(wire::FXP_NAME, Some(id), |b| {
        b.put_u32(ns.len() as u32);
        for n in ns {
            b.put_u32(n.len() as u32);
            b.put_slice(n);
            b.put_u32(0);
            b.put_u32(wire::ATTR_SIZE);
            b.put_u64(1);
        }
    })
}

type Log = Arc<Mutex<Vec<(u8, u32, Vec<u8>)>>>;

/// Spawn a server whose behaviour after INIT/VERSION is `script`.
fn serve(
    mut script: impl FnMut(&Req, &mut Vec<Req>) -> Vec<Bytes> + Send + 'static,
) -> (MemPipe, Log) {
    let (ctx, mut srx) = mpsc::unbounded_channel::<Bytes>();
    let (stx, crx) = mpsc::unbounded_channel::<Bytes>();
    let log: Log = Default::default();
    let log2 = log.clone();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Some(frame) = srx.recv().await {
            let r = parse(&frame);
            log2.lock().unwrap().push((r.kind, r.id, r.arg.clone()));
            let out = if r.kind == wire::FXP_INIT {
                vec![reply(wire::FXP_VERSION, None, |b| b.put_u32(3))]
            } else {
                script(&r, &mut held)
            };
            for o in out {
                if stx.send(o).is_err() {
                    return;
                }
            }
        }
    });
    (MemPipe { tx: ctx, rx: crx }, log)
}

fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

fn opts(readahead: u32) -> ListOptions {
    ListOptions {
        readahead,
        deadline: deadline(),
        stop_after_entries: None,
    }
}

#[tokio::test]
async fn eof_overtaking_an_earlier_readdir_is_not_completion() {
    // READDIR #1 is held; READDIR #2 is answered EOF first, then #1 gets names.
    let mut readdirs = 0;
    let (pipe, log) = serve(move |r, held| match r.kind {
        wire::FXP_OPENDIR => vec![handle(r.id, b"\x00\x00\x00\x07")],
        wire::FXP_READDIR => {
            readdirs += 1;
            match readdirs {
                1 => {
                    held.push(r.clone());
                    vec![]
                }
                2 => {
                    let first = held.pop().unwrap();
                    vec![
                        status(r.id, wire::FX_EOF),
                        names(first.id, &[b"a", b"b", b"c"]),
                    ]
                }
                _ => vec![status(r.id, wire::FX_EOF)],
            }
        }
        wire::FXP_CLOSE => vec![status(r.id, wire::FX_OK)],
        _ => vec![status(r.id, wire::FX_FAILURE)],
    });
    let mut e = Engine::start(pipe, Limits::default(), deadline())
        .await
        .unwrap();
    let mut got = Vec::new();
    let rep = e
        .list_dir(b"/d", opts(2), |n, _| got.push(n.to_vec()))
        .await
        .unwrap();
    assert_eq!(got, vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]);
    assert_eq!(rep.eof_arrived_before_earlier_reply, 1);
    assert_eq!(rep.eof_seq, Some(1));
    assert_eq!(rep.completeness_basis(), "ServerReported");
    // CLOSE is the last request and follows both READDIR replies.
    let kinds: Vec<u8> = log.lock().unwrap().iter().map(|x| x.0).collect();
    assert_eq!(*kinds.last().unwrap(), wire::FXP_CLOSE);
    assert_eq!(e.open_handles(), 0);
    assert_eq!(e.outstanding(), 0);
}

#[tokio::test]
async fn cancel_collects_every_reply_before_close() {
    let mut batch = 0u32;
    let (pipe, log) = serve(move |r, _| match r.kind {
        wire::FXP_OPENDIR => vec![handle(r.id, b"H")],
        wire::FXP_READDIR => {
            batch += 1;
            if batch <= 50 {
                vec![names(r.id, &[b"x", b"y"])]
            } else {
                vec![status(r.id, wire::FX_EOF)]
            }
        }
        wire::FXP_CLOSE => vec![status(r.id, wire::FX_OK)],
        _ => vec![status(r.id, wire::FX_FAILURE)],
    });
    let mut e = Engine::start(pipe, Limits::default(), deadline())
        .await
        .unwrap();
    let mut o = opts(8);
    o.stop_after_entries = Some(3);
    let rep = e.list_dir(b"/d", o, |_, _| {}).await.unwrap();
    assert_eq!(rep.cancelled, Some("stopAfterEntries"));
    assert!(
        rep.drained_after_cancel > 0,
        "read-ahead replies were collected"
    );
    assert_eq!(rep.completeness_basis(), "Partial");
    let log = log.lock().unwrap();
    let close_at = log.iter().position(|x| x.0 == wire::FXP_CLOSE).unwrap();
    assert!(log[close_at + 1..].iter().all(|x| x.0 != wire::FXP_READDIR));
    let readdirs = log.iter().filter(|x| x.0 == wire::FXP_READDIR).count() as u64;
    assert_eq!(readdirs, rep.readdir_requests);
    assert_eq!(e.outstanding(), 0);
}

#[tokio::test]
async fn retired_incarnation_never_reaches_a_reused_handle() {
    let (pipe, log) = serve(|r, _| match r.kind {
        // The server hands out identical handle bytes for both directories.
        wire::FXP_OPENDIR => vec![handle(r.id, b"\x00\x00\x00\x00")],
        wire::FXP_CLOSE => vec![status(r.id, wire::FX_OK)],
        wire::FXP_READ => vec![status(r.id, wire::FX_EOF)],
        _ => vec![status(r.id, wire::FX_FAILURE)],
    });
    let mut e = Engine::start(pipe, Limits::default(), deadline())
        .await
        .unwrap();
    let a = e.opendir(b"/a", deadline()).await.unwrap().unwrap();
    e.close(a, deadline()).await.unwrap();
    let _b = e.opendir(b"/b", deadline()).await.unwrap().unwrap();
    let before = log.lock().unwrap().len();
    let err = e.send_read(a, 0, 16).await.unwrap_err();
    assert!(matches!(err, EngineError::UnknownHandle), "{err:?}");
    assert_eq!(
        log.lock().unwrap().len(),
        before,
        "nothing was sent for the stale handle"
    );
}

#[tokio::test]
async fn close_is_refused_until_replies_are_collected() {
    let (pipe, _log) = serve(|r, _| match r.kind {
        wire::FXP_OPENDIR => vec![handle(r.id, b"F")],
        wire::FXP_READ => vec![status(r.id, wire::FX_EOF)],
        wire::FXP_CLOSE => vec![status(r.id, wire::FX_OK)],
        _ => vec![status(r.id, wire::FX_FAILURE)],
    });
    let mut e = Engine::start(pipe, Limits::default(), deadline())
        .await
        .unwrap();
    let h = e.opendir(b"/f", deadline()).await.unwrap().unwrap();
    let _id = e.send_read(h, 0, 8).await.unwrap();
    assert!(matches!(
        e.close(h, deadline()).await,
        Err(EngineError::HandleNotSettled { inflight: 1 })
    ));
    let statuses = e.close_all_handles(deadline()).await.unwrap();
    assert_eq!(statuses.len(), 1);
    assert_eq!(e.open_handles(), 0);
}

#[tokio::test]
async fn oversize_and_unknown_replies_poison_the_channel() {
    let (pipe, _) = serve(|r, _| {
        let mut b = BytesMut::new();
        b.put_u32(0x2000_0000); // declares 512 MiB
        b.put_u8(wire::FXP_NAME);
        b.put_u32(r.id);
        vec![b.freeze()]
    });
    let mut e = Engine::start(pipe, Limits::default(), deadline())
        .await
        .unwrap();
    let err = e.lstat(b"/x", deadline()).await.unwrap_err();
    assert!(
        matches!(
            err,
            EngineError::PacketTooLarge {
                declared: 0x2000_0000,
                ..
            }
        ),
        "{err:?}"
    );
    assert!(matches!(
        e.lstat(b"/y", deadline()).await,
        Err(EngineError::Poisoned(_))
    ));

    let (pipe, _) = serve(|r, _| vec![status(r.id.wrapping_add(77), wire::FX_OK)]);
    let mut e = Engine::start(pipe, Limits::default(), deadline())
        .await
        .unwrap();
    assert!(matches!(
        e.lstat(b"/x", deadline()).await,
        Err(EngineError::UnknownReplyId(_))
    ));
    assert!(e.is_poisoned().is_some());
}

#[tokio::test]
async fn dropped_listing_future_settles_afterwards() {
    // The server answers the first READDIR, holds later ones, and releases
    // them (as EOF) only when the next unrelated request arrives.
    let mut n = 0;
    let (pipe, _) = serve(move |r, held| match r.kind {
        wire::FXP_OPENDIR => vec![handle(r.id, b"D")],
        wire::FXP_READDIR => {
            n += 1;
            if n == 1 {
                vec![names(r.id, &[b"one"])]
            } else {
                held.push(r.clone());
                vec![]
            }
        }
        wire::FXP_LSTAT => {
            let mut out: Vec<Bytes> = held.drain(..).map(|q| status(q.id, wire::FX_EOF)).collect();
            out.push(status(r.id, wire::FX_NO_SUCH_FILE));
            out
        }
        wire::FXP_CLOSE => vec![status(r.id, wire::FX_OK)],
        _ => vec![status(r.id, wire::FX_FAILURE)],
    });
    let mut e = Engine::start(pipe, Limits::default(), deadline())
        .await
        .unwrap();
    let listing = e.list_dir(b"/d", opts(2), |_, _| {});
    let r = tokio::time::timeout(Duration::from_millis(200), listing).await;
    assert!(
        r.is_err(),
        "listing future was dropped while READDIR was outstanding"
    );
    assert_eq!(e.open_handles(), 1);
    assert_eq!(e.outstanding(), 2);
    // The channel stays usable: replies to the abandoned READDIRs are
    // attributed by id and parked, then settle collects them and closes.
    let probe = e.lstat(b"/nope", deadline()).await.unwrap();
    assert_eq!(probe.unwrap_err().code, wire::FX_NO_SUCH_FILE);
    let statuses = e.close_all_handles(deadline()).await.unwrap();
    assert_eq!(statuses.len(), 1);
    assert_eq!(e.open_handles(), 0);
    assert_eq!(e.outstanding(), 0);
}
