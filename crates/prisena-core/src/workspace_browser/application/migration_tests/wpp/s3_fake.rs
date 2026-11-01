//! A loopback ListObjectsV2 service whose pages are generated on demand, so a
//! million-key prefix costs nothing until a page is requested. Keep-alive
//! HTTP/1.1, delimiter `/`, `continuation-token` and `start-after`. The root
//! holds one CommonPrefix `dir/` followed by `item-NNNNNNN.parquet`; `dir/`
//! holds the same number of keys. Every request is logged with a wall-clock
//! timestamp so a parent can attribute requests to a child's steps.
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[derive(Clone, Debug)]
pub(super) struct Request {
    pub at_unix_us: u64,
    pub prefix: String,
    pub max_keys: usize,
    pub continuation: bool,
    pub start_after: bool,
    pub returned: usize,
    pub body_bytes: usize,
}

pub(super) struct FakeBucket {
    pub endpoint: String,
    log: Arc<Mutex<Vec<Request>>>,
    task: tokio::task::JoinHandle<()>,
}

const OBJECT: &str = "<LastModified>2026-10-31T00:00:00.000Z</LastModified><ETag>&quot;0123456789abcdef0123456789abcdef&quot;</ETag><Size>8</Size><StorageClass>STANDARD</StorageClass></Contents>";

/// Index of the first entry after `key` in the root listing (`dir/`, items).
fn root_after(key: &str, keys: usize) -> usize {
    if key < "dir/" {
        0
    } else if key.starts_with("dir/") {
        1
    } else if let Some(n) = number(key.strip_prefix("item-")) {
        (n + 2).min(keys + 1)
    } else if key < "item-" {
        1
    } else {
        keys + 1
    }
}

fn dir_after(key: &str, keys: usize) -> usize {
    if let Some(n) = number(key.strip_prefix("dir/item-")) {
        (n + 1).min(keys)
    } else if key < "dir/item-" {
        0
    } else {
        keys
    }
}

fn number(rest: Option<&str>) -> Option<usize> {
    rest?.split('.').next()?.parse().ok()
}

pub(super) fn page(
    keys: usize,
    prefix: &str,
    start: usize,
    max_keys: usize,
    encoding: bool,
) -> (String, usize) {
    let (total, root) = match prefix {
        "" => (keys + 1, true),
        "dir/" => (keys, false),
        _ => (0, false),
    };
    let start = start.min(total);
    let end = start.saturating_add(max_keys).min(total);
    let mut contents = String::with_capacity((end - start) * 220);
    let mut prefixes = String::new();
    for index in start..end {
        if root && index == 0 {
            prefixes.push_str("<CommonPrefixes><Prefix>dir/</Prefix></CommonPrefixes>");
            continue;
        }
        let item = if root { index - 1 } else { index };
        contents.push_str(&format!(
            "<Contents><Key>{prefix}item-{item:07}.parquet</Key>{OBJECT}"
        ));
    }
    let truncated = end < total;
    let mut body = String::with_capacity(contents.len() + prefixes.len() + 256);
    body.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ListBucketResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">");
    if encoding {
        body.push_str("<EncodingType>url</EncodingType>");
    }
    body.push_str(&format!("<IsTruncated>{truncated}</IsTruncated>"));
    if truncated {
        body.push_str(&format!(
            "<NextContinuationToken>p{end}</NextContinuationToken>"
        ));
    }
    body.push_str(&contents);
    body.push_str(&prefixes);
    body.push_str("</ListBucketResult>");
    (body, end - start)
}

impl FakeBucket {
    pub async fn new(keys: usize) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let shared = log.clone();
        let task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let log = shared.clone();
                tokio::spawn(async move {
                    let (read, mut write) = stream.into_split();
                    let mut reader = BufReader::new(read);
                    loop {
                        let mut target = None;
                        loop {
                            let mut line = String::new();
                            match reader.read_line(&mut line).await {
                                Ok(0) | Err(_) => return,
                                Ok(_) => {}
                            }
                            if target.is_none() {
                                target = line.split_whitespace().nth(1).map(str::to_owned);
                            }
                            if line == "\r\n" {
                                break;
                            }
                        }
                        let Some(target) = target else { return };
                        let url: url::Url = format!("http://fixture{target}").parse().unwrap();
                        let query: std::collections::HashMap<String, String> =
                            url.query_pairs().into_owned().collect();
                        let prefix = query.get("prefix").cloned().unwrap_or_default();
                        let max_keys = query
                            .get("max-keys")
                            .and_then(|v| v.parse::<usize>().ok())
                            .unwrap_or(1000)
                            .min(1000);
                        let token = query.get("continuation-token");
                        let after = query.get("start-after");
                        let start = if let Some(token) = token {
                            token[1..].parse().unwrap()
                        } else if let Some(after) = after {
                            if prefix.is_empty() {
                                root_after(after, keys)
                            } else {
                                dir_after(after, keys)
                            }
                        } else {
                            0
                        };
                        let encoding = query.get("encoding-type").is_some_and(|v| v == "url");
                        let (body, returned) = page(keys, &prefix, start, max_keys, encoding);
                        log.lock().unwrap().push(Request {
                            at_unix_us: super::unix_us(),
                            prefix,
                            max_keys,
                            continuation: token.is_some(),
                            start_after: after.is_some(),
                            returned,
                            body_bytes: body.len(),
                        });
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/xml\r\nContent-Length: {}\r\n\r\n",
                            body.len()
                        );
                        if write.write_all(head.as_bytes()).await.is_err()
                            || write.write_all(body.as_bytes()).await.is_err()
                        {
                            return;
                        }
                    }
                });
            }
        });
        Self {
            endpoint,
            log,
            task,
        }
    }

    pub fn requests(&self) -> Vec<Request> {
        self.log.lock().unwrap().clone()
    }

    /// Requests whose response was produced within [from, to] (µs since epoch).
    pub fn between(&self, from: u64, to: u64) -> Vec<Request> {
        self.requests()
            .into_iter()
            .filter(|r| r.at_unix_us >= from && r.at_unix_us <= to)
            .collect()
    }
}

impl Drop for FakeBucket {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[test]
fn wpp_fake_bucket_pages_follow_tokens_and_start_after() {
    let (body, returned) = page(3, "", 0, 2, true);
    assert_eq!(returned, 2);
    assert!(body.contains("<Prefix>dir/</Prefix>") && body.contains("item-0000000.parquet"));
    assert!(body.contains("<NextContinuationToken>p2</NextContinuationToken>"));
    assert_eq!(root_after("dir/", 3), 1);
    assert_eq!(root_after("item-0000000.parquet", 3), 2);
    assert_eq!(root_after("item-0000002.parquet", 3), 4);
    assert_eq!(dir_after("dir/item-0000001.parquet", 3), 2);
    let (body, returned) = page(3, "dir/", 2, 50, false);
    assert_eq!(returned, 1);
    assert!(body.contains("<IsTruncated>false</IsTruncated>"));
    assert!(!body.contains("EncodingType"));
}
