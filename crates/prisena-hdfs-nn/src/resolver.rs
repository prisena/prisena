use std::{
    net::{SocketAddr, ToSocketAddrs},
    sync::{Arc, Mutex, OnceLock, mpsc},
    time::Duration,
};

use prisena_hdfs_contract::Endpoint;
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore, oneshot},
    time,
};

use crate::{Failure, Operation, Result};

const DNS_THREADS: usize = 2;
const DNS_TIMEOUT: Duration = Duration::from_secs(5);
pub(crate) const MAX_DNS_ADDRESSES: usize = 8;

struct Lookup {
    endpoint: Endpoint,
    complete: oneshot::Sender<Vec<SocketAddr>>,
    _slot: OwnedSemaphorePermit,
}

struct DnsPool {
    queue: mpsc::SyncSender<Lookup>,
    slots: Arc<Semaphore>,
}

impl DnsPool {
    fn start() -> std::io::Result<Self> {
        let (queue, inbox) = mpsc::sync_channel::<Lookup>(DNS_THREADS);
        let inbox = Arc::new(Mutex::new(inbox));
        for index in 0..DNS_THREADS {
            let inbox = Arc::clone(&inbox);
            std::thread::Builder::new()
                .name(format!("prisena-hdfs-dns-{index}"))
                .spawn(move || {
                    loop {
                        let job = match inbox.lock() {
                            Ok(receiver) => receiver.recv(),
                            Err(_) => return,
                        };
                        let Ok(Lookup {
                            endpoint,
                            complete,
                            _slot: slot,
                        }) = job
                        else {
                            return;
                        };
                        let mut addresses = Vec::new();
                        if let Ok(result) = (endpoint.host(), endpoint.port()).to_socket_addrs() {
                            for address in result.take(MAX_DNS_ADDRESSES) {
                                if !addresses.contains(&address) {
                                    addresses.push(address);
                                }
                            }
                        }
                        // The DNS slot stays owned through the real getaddrinfo exit,
                        // including when the receiver timed out or was canceled.
                        drop(slot);
                        let _ = complete.send(addresses);
                    }
                })?;
        }
        Ok(Self {
            queue,
            slots: Arc::new(Semaphore::new(DNS_THREADS)),
        })
    }
}

pub(crate) async fn resolve(operation: &Operation, endpoint: &Endpoint) -> Result<Vec<SocketAddr>> {
    static DNS_POOL: OnceLock<Option<DnsPool>> = OnceLock::new();
    operation.checkpoint()?;
    let pool = DNS_POOL
        .get_or_init(|| DnsPool::start().ok())
        .as_ref()
        .ok_or(Failure::Connect)?;
    let slot = Arc::clone(&pool.slots)
        .try_acquire_owned()
        .map_err(|_| Failure::Connect)?;
    let (complete, received) = oneshot::channel();
    pool.queue
        .try_send(Lookup {
            endpoint: endpoint.clone(),
            complete,
            _slot: slot,
        })
        .map_err(|_| Failure::Connect)?;
    let addresses = operation
        .wait(time::timeout(DNS_TIMEOUT, received))
        .await?
        .map_err(|_| Failure::Connect)?
        .map_err(|_| Failure::Connect)?;
    if addresses.is_empty() {
        Err(Failure::Connect)
    } else {
        Ok(addresses)
    }
}
