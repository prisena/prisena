//! One private S3 transport bootstrap shared by the selected format adapters.
//! Format-owned bindings still enforce object scope, revisions, and read budgets.

use std::fmt;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use http::HeaderMap;
use http::header::{ACCEPT_ENCODING, HeaderValue};
use object_store::aws::{AmazonS3Builder, AwsCredential, AwsCredentialProvider};
use object_store::client::{HttpClient, HttpConnector};
use object_store::{ClientOptions, ObjectStore, RetryConfig, StaticCredentialProvider};
use prisena_format_plugin_contract::grpc_wire::{
    RemoteAddressing, RemoteTransportSecurity, remote_endpoint, remote_region_binding,
};
use prisena_format_worker_runtime::{AdapterCredential, AdapterFailure};
use prisena_model::RemoteReadBudgetPolicy;
use url::Url;

pub fn is_strong_etag(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 1_024
        && !value.starts_with("W/")
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

#[derive(Clone)]
struct FixedHttpConnector {
    client: HttpClient,
}

impl fmt::Debug for FixedHttpConnector {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FixedHttpConnector([REDACTED])")
    }
}

impl HttpConnector for FixedHttpConnector {
    fn connect(&self, _options: &ClientOptions) -> object_store::Result<HttpClient> {
        Ok(self.client.clone())
    }
}

/// The system's TLS trust roots, loaded once.
static TRUST_ROOTS: OnceLock<Vec<reqwest::Certificate>> = OnceLock::new();

/// Load the system's TLS trust roots now. A confined Worker cannot reach
/// the trust store (ADR-0167), so the process loads them before it is
/// confined and every client trusts exactly these.
pub fn preload_trust_roots() {
    trust_roots();
}

fn trust_roots() -> &'static [reqwest::Certificate] {
    TRUST_ROOTS.get_or_init(|| {
        rustls_native_certs::load_native_certs()
            .certs
            .iter()
            .filter_map(|certificate| reqwest::Certificate::from_der(certificate.as_ref()).ok())
            .collect()
    })
}

pub fn build_store(
    wire: &prisena_format_plugin_contract::grpc_wire::RemoteSourceAuthority,
    credential: AdapterCredential,
    policy: &RemoteReadBudgetPolicy,
) -> Result<Arc<dyn ObjectStore>, AdapterFailure> {
    let transport = RemoteTransportSecurity::try_from(wire.transport)
        .ok()
        .filter(|value| *value != RemoteTransportSecurity::Unspecified)
        .ok_or_else(|| AdapterFailure::new("invalidSource", "transport"))?;
    let addressing = RemoteAddressing::try_from(wire.addressing)
        .ok()
        .filter(|value| *value != RemoteAddressing::Unspecified)
        .ok_or_else(|| AdapterFailure::new("invalidSource", "addressing"))?;
    let allow_http = transport == RemoteTransportSecurity::HttpCleartext;
    let mut headers = HeaderMap::new();
    headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    let reqwest_client = trust_roots()
        .iter()
        .cloned()
        .fold(
            reqwest::Client::builder().tls_built_in_root_certs(false),
            reqwest::ClientBuilder::add_root_certificate,
        )
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .connect_timeout(Duration::from_millis(policy.connect_timeout_millis))
        .timeout(Duration::from_millis(policy.range_attempt_timeout_millis))
        .pool_idle_timeout(Duration::from_secs(90))
        .pool_max_idle_per_host(policy.transport.client_active_attempts as usize)
        .http1_only()
        .https_only(!allow_http)
        .no_gzip()
        .no_brotli()
        .no_zstd()
        .no_deflate()
        .default_headers(headers.clone())
        .build()
        .map_err(|_| AdapterFailure::new("endpointUnavailable", "source"))?;
    let client_options = ClientOptions::new()
        .with_allow_http(allow_http)
        .with_allow_invalid_certificates(false)
        .with_connect_timeout(Duration::from_millis(policy.connect_timeout_millis))
        .with_timeout(Duration::from_millis(policy.range_attempt_timeout_millis))
        .with_pool_idle_timeout(Duration::from_secs(90))
        .with_pool_max_idle_per_host(policy.transport.client_active_attempts as usize)
        .with_http1_only()
        .with_default_headers(headers);
    let bucket = wire
        .bucket
        .as_deref()
        .ok_or_else(|| AdapterFailure::new("invalidSource", "bucket"))?;
    let (region, endpoint) = endpoint_configuration(wire, bucket, addressing, transport)?;
    let (credentials, sign_requests) = credential_provider(credential)?;
    let mut builder = AmazonS3Builder::new()
        .with_bucket_name(bucket)
        .with_region(region)
        .with_allow_http(allow_http)
        .with_virtual_hosted_style_request(addressing == RemoteAddressing::VirtualHostedStyle)
        .with_client_options(client_options)
        .with_http_connector(FixedHttpConnector {
            client: HttpClient::new(reqwest_client),
        })
        .with_retry(RetryConfig {
            max_retries: 0,
            retry_timeout: Duration::from_millis(policy.retry_window_millis),
            ..RetryConfig::default()
        })
        .with_credentials(credentials);
    if let Some(endpoint) = endpoint {
        builder = builder.with_endpoint(endpoint);
    }
    if !sign_requests {
        builder = builder.with_skip_signature(true);
    }
    builder
        .build()
        .map(|store| Arc::new(store) as Arc<dyn ObjectStore>)
        .map_err(|_| AdapterFailure::new("endpointUnavailable", "source"))
}

fn credential_provider(
    credential: AdapterCredential,
) -> Result<(AwsCredentialProvider, bool), AdapterFailure> {
    match credential {
        AdapterCredential::Anonymous { .. } => Ok((
            Arc::new(StaticCredentialProvider::new(AwsCredential {
                key_id: "anonymous".to_owned(),
                secret_key: "anonymous".to_owned(),
                token: None,
            })),
            false,
        )),
        AdapterCredential::AwsStatic {
            access_key_id,
            secret_access_key,
            session_token,
            ..
        } => {
            let key_id = String::from_utf8(access_key_id.to_vec())
                .map_err(|_| AdapterFailure::new("invalidCredential", "credential"))?;
            let secret_key = String::from_utf8(secret_access_key.to_vec())
                .map_err(|_| AdapterFailure::new("invalidCredential", "credential"))?;
            let token = if session_token.is_empty() {
                None
            } else {
                Some(
                    String::from_utf8(session_token.to_vec())
                        .map_err(|_| AdapterFailure::new("invalidCredential", "credential"))?,
                )
            };
            Ok((
                Arc::new(StaticCredentialProvider::new(AwsCredential {
                    key_id,
                    secret_key,
                    token,
                })),
                true,
            ))
        }
    }
}

fn endpoint_configuration(
    wire: &prisena_format_plugin_contract::grpc_wire::RemoteSourceAuthority,
    bucket: &str,
    addressing: RemoteAddressing,
    transport: RemoteTransportSecurity,
) -> Result<(String, Option<String>), AdapterFailure> {
    let endpoint = wire
        .endpoint
        .as_ref()
        .and_then(|endpoint| endpoint.kind.as_ref())
        .ok_or_else(|| AdapterFailure::new("invalidSource", "endpoint"))?;
    match endpoint {
        remote_endpoint::Kind::AwsRegional(endpoint) => {
            let default_region = endpoint
                .region
                .as_deref()
                .ok_or_else(|| AdapterFailure::new("invalidSource", "region"))?;
            let region = match wire
                .region_binding
                .as_ref()
                .and_then(|binding| binding.kind.as_ref())
            {
                Some(remote_region_binding::Kind::Fixed(fixed)) => fixed
                    .region
                    .clone()
                    .ok_or_else(|| AdapterFailure::new("invalidSource", "region"))?,
                Some(remote_region_binding::Kind::ConnectionDefault(_)) => {
                    default_region.to_owned()
                }
                None => return Err(AdapterFailure::new("invalidSource", "region")),
            };
            Ok((region, None))
        }
        remote_endpoint::Kind::Custom(endpoint) => {
            let base_url = endpoint
                .base_url
                .as_deref()
                .ok_or_else(|| AdapterFailure::new("invalidSource", "endpoint"))?;
            let signing_region = endpoint
                .signing_region
                .clone()
                .ok_or_else(|| AdapterFailure::new("invalidSource", "region"))?;
            let mut url = Url::parse(base_url)
                .map_err(|_| AdapterFailure::new("invalidSource", "endpoint"))?;
            let expected_scheme = if transport == RemoteTransportSecurity::HttpCleartext {
                "http"
            } else {
                "https"
            };
            if url.scheme() != expected_scheme
                || !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
            {
                return Err(AdapterFailure::new("invalidSource", "endpoint"));
            }
            if addressing == RemoteAddressing::VirtualHostedStyle {
                let host = url
                    .host_str()
                    .ok_or_else(|| AdapterFailure::new("invalidSource", "endpoint"))?;
                if host.parse::<std::net::IpAddr>().is_ok() {
                    return Err(AdapterFailure::new("invalidSource", "endpoint"));
                }
                url.set_host(Some(&format!("{bucket}.{host}")))
                    .map_err(|_| AdapterFailure::new("invalidSource", "endpoint"))?;
            }
            Ok((
                signing_region,
                Some(url.to_string().trim_end_matches('/').to_owned()),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_format_plugin_contract::grpc_wire::{
        AwsRegionalEndpoint, ConnectionDefaultRegion, CustomEndpoint, FixedRegion, RemoteEndpoint,
        RemoteRegionBinding, RemoteSourceAuthority,
    };

    #[test]
    fn etag_must_be_a_bounded_strong_header_value() {
        assert!(is_strong_etag("\"revision\""));
        for value in ["", "W/\"revision\"", " revision", "revision ", "rev\nision"] {
            assert!(!is_strong_etag(value));
        }
        assert!(!is_strong_etag(&"x".repeat(1_025)));
    }

    #[test]
    fn endpoint_binding_preserves_fixed_region_and_virtual_host_rules() {
        let regional = RemoteSourceAuthority {
            endpoint: Some(RemoteEndpoint {
                kind: Some(remote_endpoint::Kind::AwsRegional(AwsRegionalEndpoint {
                    region: Some("us-east-1".into()),
                })),
            }),
            region_binding: Some(RemoteRegionBinding {
                kind: Some(remote_region_binding::Kind::Fixed(FixedRegion {
                    region: Some("eu-west-1".into()),
                })),
            }),
            ..Default::default()
        };
        assert_eq!(
            endpoint_configuration(
                &regional,
                "bucket",
                RemoteAddressing::PathStyle,
                RemoteTransportSecurity::HttpsSystemTrust,
            )
            .unwrap(),
            ("eu-west-1".into(), None),
        );
        let connection_default = RemoteSourceAuthority {
            region_binding: Some(RemoteRegionBinding {
                kind: Some(remote_region_binding::Kind::ConnectionDefault(
                    ConnectionDefaultRegion {},
                )),
            }),
            ..regional
        };
        assert_eq!(
            endpoint_configuration(
                &connection_default,
                "bucket",
                RemoteAddressing::PathStyle,
                RemoteTransportSecurity::HttpsSystemTrust,
            )
            .unwrap(),
            ("us-east-1".into(), None),
        );

        let custom = RemoteSourceAuthority {
            endpoint: Some(RemoteEndpoint {
                kind: Some(remote_endpoint::Kind::Custom(CustomEndpoint {
                    base_url: Some("https://s3.example.test/base/".into()),
                    signing_region: Some("custom-1".into()),
                    default_bucket_region: None,
                })),
            }),
            ..Default::default()
        };
        assert_eq!(
            endpoint_configuration(
                &custom,
                "bucket",
                RemoteAddressing::VirtualHostedStyle,
                RemoteTransportSecurity::HttpsSystemTrust,
            )
            .unwrap(),
            (
                "custom-1".into(),
                Some("https://bucket.s3.example.test/base".into()),
            ),
        );
        let insecure = RemoteSourceAuthority {
            endpoint: Some(RemoteEndpoint {
                kind: Some(remote_endpoint::Kind::Custom(CustomEndpoint {
                    base_url: Some("http://s3.example.test".into()),
                    signing_region: Some("custom-1".into()),
                    default_bucket_region: None,
                })),
            }),
            ..Default::default()
        };
        assert!(
            endpoint_configuration(
                &insecure,
                "bucket",
                RemoteAddressing::PathStyle,
                RemoteTransportSecurity::HttpsSystemTrust,
            )
            .is_err()
        );
    }
}
