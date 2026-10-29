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
            body,
        })
    }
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
