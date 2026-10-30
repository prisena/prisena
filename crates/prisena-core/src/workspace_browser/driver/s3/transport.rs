use super::*;

pub(crate) trait BodySink: Send {
    fn accept(&mut self, bytes: &[u8]) -> Result<(), BrowserFailure>;
}

pub(crate) trait HttpBody: Send {
    /// Poll one transport chunk without constructing a second owned body.
    fn read(
        &mut self,
        sink: &mut impl BodySink,
    ) -> impl std::future::Future<Output = Result<bool, BrowserFailure>> + Send;
}

pub(crate) struct HttpResponse<B> {
    pub status: u16,
    pub length: Option<u64>,
    pub retry_after: Option<Duration>,
    pub body: B,
}

pub(crate) trait HttpTransport: Send + Sync + 'static {
    type Body: HttpBody;
    fn execute(
        &self,
        client: &S3DiscoveryClient,
        request: reqwest::Request,
    ) -> impl std::future::Future<Output = Result<HttpResponse<Self::Body>, BrowserFailure>> + Send;
}

pub(crate) struct NativeHttp;

impl HttpTransport for NativeHttp {
    type Body = reqwest::Response;

    async fn execute(
        &self,
        client: &S3DiscoveryClient,
        request: reqwest::Request,
    ) -> Result<HttpResponse<Self::Body>, BrowserFailure> {
        let body = client
            .execute_browser_attempt(request)
            .await
            .map_err(|_| failure(BrowserErrorCode::EndpointUnavailable))?;
        Ok(HttpResponse {
            status: body.status().as_u16(),
            length: body.content_length(),
            retry_after: body
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|header| retry_after(header.as_bytes())),
            body,
        })
    }
}

fn retry_after(value: &[u8]) -> Option<Duration> {
    // Check before text/date parsing. No service-controlled header is copied.
    if value.len() > MAX_BROWSER_REFERENCE_BYTES {
        return None;
    }
    let text = std::str::from_utf8(value).ok()?.trim();
    if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
        // Saturation preserves the cap for an otherwise valid huge delay.
        let seconds = text.bytes().fold(0_u64, |n, b| {
            n.saturating_mul(10).saturating_add(u64::from(b - b'0'))
        });
        return Some(Duration::from_secs(seconds));
    }
    let date = chrono::DateTime::parse_from_rfc2822(text).ok()?;
    Some(
        (date.with_timezone(&chrono::Utc) - chrono::Utc::now())
            .to_std()
            .unwrap_or_default(),
    )
}

impl HttpBody for reqwest::Response {
    async fn read(&mut self, sink: &mut impl BodySink) -> Result<bool, BrowserFailure> {
        match self
            .chunk()
            .await
            .map_err(|_| failure(BrowserErrorCode::EndpointUnavailable))?
        {
            Some(bytes) => {
                sink.accept(&bytes)?;
                Ok(true)
            }
            None => Ok(false),
        }
    }
}

pub(super) struct AttemptBody<'a> {
    pub parser: Option<xml::ListParser>,
    pub bytes: u64,
    pub late_bytes: u64,
    pub maximum: u64,
    pub stopped: &'a S3Stop,
    pub client: &'a S3DiscoveryClient,
}

impl BodySink for AttemptBody<'_> {
    fn accept(&mut self, bytes: &[u8]) -> Result<(), BrowserFailure> {
        self.bytes = self.bytes.saturating_add(bytes.len() as u64);
        if self.stopped.is_stopped() || !self.client.admit_completion() {
            self.late_bytes = self.late_bytes.saturating_add(bytes.len() as u64);
        }
        if self.bytes > self.maximum {
            return Err(limited(BrowserLimitReason::ProtocolInput));
        }
        if let Some(parser) = &mut self.parser {
            parser.feed(bytes)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wp9_retry_after_parses_bounded_delay_seconds_and_http_dates() {
        assert_eq!(retry_after(b"12"), Some(Duration::from_secs(12)));
        assert_eq!(
            retry_after(b"999999999999999999999999999999999"),
            Some(Duration::from_secs(u64::MAX))
        );
        assert_eq!(
            retry_after(b"Sun, 06 Nov 1994 08:49:37 GMT"),
            Some(Duration::ZERO)
        );
        let future = (chrono::Utc::now() + chrono::Duration::seconds(30))
            .format("%a, %d %b %Y %H:%M:%S GMT")
            .to_string();
        let delay = retry_after(future.as_bytes()).unwrap();
        assert!(delay <= Duration::from_secs(30) && delay > Duration::from_secs(28));
        assert_eq!(retry_after(&[b'1'; 129]), None);
        for invalid in [b"-1".as_slice(), b"infinite", b"", &[0xff]] {
            assert_eq!(retry_after(invalid), None);
        }
    }
}
