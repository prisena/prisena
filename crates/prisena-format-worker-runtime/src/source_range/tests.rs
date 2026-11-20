use super::*;
use prisena_format_plugin_contract::range_channel::{FailureCode, LimitAxis};
use std::future::Future;
use std::pin::Pin;
use std::task::Poll;
use tokio::io::DuplexStream;
use tokio::task::JoinHandle;

const DEADLINE_NS: u64 = 123_456;
const TIMEOUT: Duration = Duration::from_secs(5);

async fn within<F: Future>(future: F) -> F::Output {
    tokio::time::timeout(TIMEOUT, future)
        .await
        .expect("Range Channel stalled")
}

async fn pending<F: Future>(mut future: Pin<&mut F>) {
    std::future::poll_fn(|cx| {
        assert!(future.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
}

fn pair(length: u64) -> (RangeChannel, DuplexStream) {
    let (local, peer) = tokio::io::duplex(16 * 1024);
    let channel = RangeChannel::spawn(
        local,
        length,
        DEADLINE_NS,
        Instant::now() + TIMEOUT,
        CancellationToken::new(),
    );
    (channel, peer)
}

fn read(client: &RangeClient, offset: u64, length: usize) -> JoinHandle<RangeResult<Vec<u8>>> {
    let client = client.clone();
    tokio::spawn(async move { client.read_range(offset, length).await })
}

async fn request(peer: &mut DuplexStream) -> Request {
    let mut header = [0; HEADER_BYTES];
    within(peer.read_exact(&mut header)).await.unwrap();
    Header::decode(&header)
        .unwrap()
        .validate_read(u64::MAX, DEADLINE_NS, 0)
        .unwrap()
}

async fn answer(peer: &mut DuplexStream, request: Request, kind: Kind, bytes: &[u8]) {
    let header = Header { kind, request }.encode().unwrap();
    within(peer.write_all(&header)).await.unwrap();
    within(peer.write_all(bytes)).await.unwrap();
}

#[tokio::test]
async fn data_and_typed_failures_match_out_of_order() {
    let (channel, mut peer) = pair(20);
    let client = channel.client();
    let left = read(&client, 0, 2);
    let right = read(&client, 10, 3);
    let first = request(&mut peer).await;
    let second = request(&mut peer).await;
    assert_eq!(first.id, 1);
    assert_eq!(second.id, 2);

    for frame in [second, first] {
        if frame.offset == 0 {
            answer(&mut peer, frame, Kind::Data, b"ok").await;
        } else {
            answer(
                &mut peer,
                frame,
                Kind::Failed(Failure {
                    code: FailureCode::Limit,
                    axis: Some(LimitAxis::ProcessQueue),
                }),
                &[],
            )
            .await;
        }
    }
    assert_eq!(within(left).await.unwrap().unwrap(), b"ok");
    assert_eq!(
        within(right).await.unwrap(),
        Err(RangeReadError::Failed(Failure {
            code: FailureCode::Limit,
            axis: Some(LimitAxis::ProcessQueue),
        }))
    );
    within(client.drain()).await.unwrap();
}

#[tokio::test]
async fn more_callers_wait_in_order_and_an_abandoned_read_keeps_its_slot() {
    let (channel, mut peer) = pair(20);
    let client = channel.client();
    let mut active = Vec::new();
    for offset in 0..MAX_UNANSWERED_READS as u64 {
        active.push(read(&client, offset, 1));
    }
    let mut requests = Vec::new();
    for _ in 0..MAX_UNANSWERED_READS {
        requests.push(request(&mut peer).await);
    }
    active[requests[0].offset as usize].abort();
    let abandoned = active.swap_remove(requests[0].offset as usize);
    assert!(within(abandoned).await.unwrap_err().is_cancelled());

    let mut ninth = Box::pin({
        let client = client.clone();
        async move { client.read_range(8, 1).await }
    });
    pending(ninth.as_mut()).await;
    let mut tenth = Box::pin({
        let client = client.clone();
        async move { client.read_range(9, 1).await }
    });
    pending(tenth.as_mut()).await;
    let ninth = tokio::spawn(ninth);
    let tenth = tokio::spawn(tenth);
    let mut byte = [0];
    pending(Box::pin(peer.read(&mut byte)).as_mut()).await;

    answer(&mut peer, requests[0], Kind::Data, b"a").await;
    let first_waiter = request(&mut peer).await;
    assert_eq!((first_waiter.id, first_waiter.offset), (9, 8));
    answer(&mut peer, requests[1], Kind::Data, b"b").await;
    let second_waiter = request(&mut peer).await;
    assert_eq!((second_waiter.id, second_waiter.offset), (10, 9));
    answer(&mut peer, first_waiter, Kind::Data, b"c").await;
    answer(&mut peer, second_waiter, Kind::Data, b"d").await;
    assert_eq!(within(ninth).await.unwrap().unwrap(), b"c");
    assert_eq!(within(tenth).await.unwrap().unwrap(), b"d");
    for frame in requests.into_iter().skip(2) {
        answer(&mut peer, frame, Kind::Data, b"e").await;
    }
    for done in active {
        within(done).await.unwrap().unwrap();
    }
}

#[tokio::test]
async fn drain_waits_for_abandoned_data_and_keeps_the_endpoint_until_release() {
    let (channel, mut peer) = pair(4);
    let client = channel.client();
    let read = read(&client, 0, 4);
    let frame = request(&mut peer).await;
    read.abort();
    assert!(within(read).await.unwrap_err().is_cancelled());

    let mut drain = Box::pin(client.drain());
    pending(drain.as_mut()).await;
    answer(&mut peer, frame, Kind::Data, b"done").await;
    within(drain).await.unwrap();
    let mut byte = [0];
    pending(Box::pin(peer.read(&mut byte)).as_mut()).await;
    drop(channel);
    assert_eq!(within(peer.read(&mut byte)).await.unwrap(), 0);
}

#[tokio::test]
async fn invalid_replies_fail_before_the_body_is_needed() {
    for change in [
        |mut fields: Request| {
            fields.id += 3;
            fields
        },
        |mut fields: Request| {
            fields.offset += 1;
            fields
        },
        |mut fields: Request| {
            fields.length += 1;
            fields
        },
        |mut fields: Request| {
            fields.deadline_ns += 1;
            fields
        },
    ] {
        let (channel, mut peer) = pair(100);
        let client = channel.client();
        let read = read(&client, 0, 4);
        let fields = request(&mut peer).await;
        answer(&mut peer, change(fields), Kind::Data, &[]).await;
        assert_eq!(within(read).await.unwrap(), Err(RangeReadError::Protocol));
    }
}

#[tokio::test]
async fn a_bad_reply_holds_the_abandoned_slot_until_the_driver_records_failure() {
    let state = State::default();
    let slots = Arc::new(Semaphore::new(1));
    let (reply, receiver) = oneshot::channel();
    drop(receiver);
    let request = Request {
        id: 1,
        offset: 0,
        length: 4,
        deadline_ns: DEADLINE_NS,
    };
    state.insert(Pending {
        request,
        reply,
        _slot: slots.clone().acquire_owned().await.unwrap(),
    });
    let header = Header {
        kind: Kind::Data,
        request: Request {
            offset: 1,
            ..request
        },
    }
    .encode()
    .unwrap();
    assert_eq!(
        read_response(&mut header.as_slice(), &state).await,
        Err(RangeReadError::Protocol)
    );
    assert_eq!(slots.available_permits(), 0);
    state.record_terminal(RangeReadError::Protocol);
    state.finish_close();
    assert_eq!(slots.available_permits(), 1);
    assert_eq!(state.terminal.get(), Some(&RangeReadError::Protocol));
}

#[tokio::test]
async fn repeated_response_id_closes_the_channel() {
    let (channel, mut peer) = pair(8);
    let client = channel.client();
    let first = read(&client, 0, 4);
    let fields = request(&mut peer).await;
    answer(&mut peer, fields, Kind::Data, b"data").await;
    assert_eq!(within(first).await.unwrap().unwrap(), b"data");

    let second = read(&client, 4, 4);
    assert_eq!(request(&mut peer).await.id, fields.id + 1);
    answer(&mut peer, fields, Kind::Data, &[]).await;
    assert_eq!(within(second).await.unwrap(), Err(RangeReadError::Protocol));
}

#[tokio::test]
async fn closed_peer_and_cancellation_are_distinct_even_during_socket_io() {
    let (channel, mut peer) = pair(2);
    let client = channel.client();
    let waiting = read(&client, 0, 2);
    request(&mut peer).await;
    drop(peer);
    assert_eq!(within(waiting).await.unwrap(), Err(RangeReadError::Closed));

    let (local, mut peer) = tokio::io::duplex(1);
    let cancel = CancellationToken::new();
    let channel = RangeChannel::spawn(
        local,
        2,
        DEADLINE_NS,
        Instant::now() + TIMEOUT,
        cancel.clone(),
    );
    let client = channel.client();
    let waiting = read(&client, 0, 2);
    let mut byte = [0];
    assert_eq!(within(peer.read(&mut byte)).await.unwrap(), 1);
    cancel.cancel();
    assert_eq!(
        within(waiting).await.unwrap(),
        Err(RangeReadError::Canceled)
    );
    assert_eq!(within(client.drain()).await, Err(RangeReadError::Canceled));
    let mut remaining = Vec::new();
    within(peer.read_to_end(&mut remaining)).await.unwrap();
    assert!(remaining.len() < HEADER_BYTES);
}

#[tokio::test]
async fn deadline_ends_the_read_with_its_own_result() {
    let (local, mut peer) = tokio::io::duplex(1024);
    let channel = RangeChannel::spawn(
        local,
        2,
        DEADLINE_NS,
        Instant::now() + Duration::from_millis(250),
        CancellationToken::new(),
    );
    let waiting = read(&channel.client(), 0, 2);
    request(&mut peer).await;
    assert_eq!(
        within(waiting).await.unwrap(),
        Err(RangeReadError::Deadline)
    );
}

#[tokio::test]
async fn empty_read_sends_nothing_and_larger_reads_split_at_eight_mib() {
    let needed = MAX_RANGE_BYTES as usize + 2;
    let (channel, mut peer) = pair(needed as u64);
    let client = channel.client();
    assert!(client.read_range(0, 0).await.unwrap().is_empty());
    let mut byte = [0];
    pending(Box::pin(peer.read(&mut byte)).as_mut()).await;
    assert_eq!(
        client.read_range(u64::MAX, 1).await,
        Err(RangeReadError::InvalidRange)
    );
    let reading = read(&client, 0, needed);
    let first = request(&mut peer).await;
    assert_eq!(
        (first.id, first.offset, first.length),
        (1, 0, MAX_RANGE_BYTES)
    );
    let first_body = vec![7; MAX_RANGE_BYTES as usize];
    answer(&mut peer, first, Kind::Data, &first_body).await;
    let second = request(&mut peer).await;
    assert_eq!(
        (second.id, second.offset, second.length),
        (2, u64::from(MAX_RANGE_BYTES), 2)
    );
    answer(&mut peer, second, Kind::Data, b"ok").await;
    let result = within(reading).await.unwrap().unwrap();
    assert_eq!(&result[..first_body.len()], first_body);
    assert_eq!(&result[first_body.len()..], b"ok");
}
