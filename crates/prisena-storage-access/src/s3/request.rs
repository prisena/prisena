//! Endpoint addressing and SigV4 signing restored from `71f2d41a1`.

use std::net::Ipv4Addr;
use std::time::Duration;

use hmac::{Hmac, KeyInit, Mac};
use reqwest::header::{self, HeaderMap, HeaderValue};
use reqwest::{Client, Method, Request, Url};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::StorageFailure;

use super::encoding::uri_encode;
use super::location::{MAX_REGION_BYTES, valid_region};
use super::{S3Addressing, S3Endpoint, S3Location, S3StaticCredential, S3Transport};

const MAX_ORIGIN_BYTES: usize = 2_048;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const EMPTY_PAYLOAD_SHA256: &str =
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

pub(super) enum Endpoint {
    AwsRegional,
    Custom { origin: Url, signing_region: String },
}

impl Endpoint {
    pub(super) fn new(
        endpoint: S3Endpoint,
        transport: S3Transport,
    ) -> Result<Self, StorageFailure> {
        match endpoint {
            S3Endpoint::AwsRegional => Ok(Self::AwsRegional),
            S3Endpoint::Custom {
                base_url,
                signing_region,
            } => {
                let root_path = base_url.split_once("://").is_some_and(|(_, authority)| {
                    authority
                        .find('/')
                        .is_none_or(|start| &authority[start..] == "/")
                });
                if !root_path
                    || base_url.len() > MAX_ORIGIN_BYTES
                    || base_url.trim() != base_url
                    || base_url.chars().any(char::is_control)
                    || signing_region.len() > MAX_REGION_BYTES
                    || !valid_region(&signing_region)
                {
                    return Err(StorageFailure::PermissionDenied);
                }
                let origin = Url::parse(&base_url).map_err(|_| StorageFailure::PermissionDenied)?;
                if origin.scheme() != transport.scheme()
                    || origin.host().is_none()
                    || !origin.username().is_empty()
                    || origin.password().is_some()
                    || origin.path() != "/"
                    || origin.query().is_some()
                    || origin.fragment().is_some()
                {
                    return Err(StorageFailure::PermissionDenied);
                }
                Ok(Self::Custom {
                    origin,
                    signing_region,
                })
            }
        }
    }

    pub(super) fn url(
        &self,
        location: &S3Location,
        addressing: S3Addressing,
        transport: S3Transport,
    ) -> Result<Url, StorageFailure> {
        let mut url = match self {
            Self::AwsRegional => Url::parse(&format!(
                "{}://s3.{}.amazonaws.com/",
                transport.scheme(),
                location.region(),
            ))
            .map_err(|_| StorageFailure::PermissionDenied)?,
            Self::Custom { origin, .. } => origin.clone(),
        };
        let bucket = location.bucket();
        let host = url.host_str().ok_or(StorageFailure::PermissionDenied)?;
        let aws = matches!(self, Self::AwsRegional)
            || host.ends_with(".amazonaws.com")
            || host.ends_with(".amazonaws.com.cn");
        if aws && bucket.ends_with("--x-s3") {
            return Err(StorageFailure::Protocol);
        }

        let mut path = match addressing {
            S3Addressing::PathStyle => format!("/{bucket}/"),
            S3Addressing::VirtualHostedStyle => {
                if !valid_dns_bucket(bucket) {
                    return Err(StorageFailure::PermissionDenied);
                }
                let virtual_host = format!("{bucket}.{host}");
                url.set_host(Some(&virtual_host))
                    .map_err(|_| StorageFailure::PermissionDenied)?;
                "/".into()
            }
        };
        if let Some(key) = location.object_key() {
            path.push_str(&uri_encode(key, false));
        }
        url.set_path(&path);
        // URL parsing normalizes some inputs, including dot-only segments.
        // Sending a request after such a change would address another key.
        if url.path() != path {
            return Err(StorageFailure::PermissionDenied);
        }
        Ok(url)
    }

    pub(super) fn signing_region<'a>(&'a self, location: &'a S3Location) -> &'a str {
        match self {
            Self::AwsRegional => location.region(),
            Self::Custom { signing_region, .. } => signing_region,
        }
    }
}

fn valid_dns_bucket(bucket: &str) -> bool {
    (3..=63).contains(&bucket.len())
        && bucket.parse::<Ipv4Addr>().is_err()
        && bucket
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
        && bucket.split('.').all(|label| {
            label
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
                && label
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
        })
}

pub(super) fn set_query(url: &mut Url, pairs: &[(&str, &[u8])]) -> Result<(), StorageFailure> {
    let mut pairs: Vec<_> = pairs
        .iter()
        .map(|(key, value)| (uri_encode(key.as_bytes(), true), uri_encode(value, true)))
        .collect();
    pairs.sort_unstable();
    let query = pairs
        .into_iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&");
    url.set_query(Some(&query));
    if url.query() != Some(query.as_str()) {
        return Err(StorageFailure::Protocol);
    }
    Ok(())
}

pub(super) fn client(transport: S3Transport) -> Result<Client, StorageFailure> {
    let https = transport == S3Transport::HttpsSystemTrust;
    Client::builder()
        .use_rustls_tls()
        .https_only(https)
        .tls_built_in_root_certs(https)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .connect_timeout(CONNECT_TIMEOUT)
        .http1_only()
        .pool_max_idle_per_host(1)
        .pool_idle_timeout(Duration::from_secs(5))
        .build()
        .map_err(|_| StorageFailure::EndpointUnavailable)
}

/// This request's URL path and query have already been encoded exactly once.
pub(super) fn sign(
    request: &mut Request,
    credential: &S3StaticCredential,
    region: &str,
    amz_date: &str,
) -> Result<(), StorageFailure> {
    let date = amz_date.get(..8).ok_or(StorageFailure::Internal)?;
    let headers = request.headers_mut();
    headers.insert("x-amz-date", value(amz_date, false)?);
    headers.insert(
        "x-amz-content-sha256",
        HeaderValue::from_static(EMPTY_PAYLOAD_SHA256),
    );
    if let Some(token) = &credential.session_token {
        headers.insert("x-amz-security-token", value(token, true)?);
    }
    let mut canonical = Sha256::new();
    for field in [
        request.method().as_str(),
        request.url().path(),
        request.url().query().unwrap_or_default(),
    ] {
        canonical.update(field);
        canonical.update(b"\n");
    }
    let signed = append_canonical_headers(&mut canonical, request.headers())?;
    canonical.update(b"\n");
    canonical.update(signed.as_bytes());
    canonical.update(b"\n");
    canonical.update(EMPTY_PAYLOAD_SHA256);
    let scope = format!("{date}/{region}/s3/aws4_request");
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        hex::encode(canonical.finalize())
    );

    let mut seed = Zeroizing::new(Vec::with_capacity(4 + credential.secret_access_key.len()));
    seed.extend_from_slice(b"AWS4");
    seed.extend_from_slice(credential.secret_access_key.as_bytes());
    let k_date = hmac_sha256(&seed, date.as_bytes());
    let k_region = hmac_sha256(&k_date[..], region.as_bytes());
    let k_service = hmac_sha256(&k_region[..], b"s3");
    let k_signing = hmac_sha256(&k_service[..], b"aws4_request");
    let signature = hex::encode(&hmac_sha256(&k_signing[..], string_to_sign.as_bytes())[..]);
    let authorization = Zeroizing::new(format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed}, Signature={signature}",
        credential.access_key_id.as_str(),
    ));
    request
        .headers_mut()
        .insert(header::AUTHORIZATION, value(&authorization, true)?);
    Ok(())
}

fn append_canonical_headers(
    canonical: &mut Sha256,
    headers: &HeaderMap,
) -> Result<String, StorageFailure> {
    let mut names = headers
        .keys()
        .map(|name| name.as_str())
        .filter(|name| matches!(*name, "host" | "range" | "if-match") || name.starts_with("x-amz-"))
        .collect::<Vec<_>>();
    names.sort_unstable();
    for name in &names {
        let field = headers[*name]
            .to_str()
            .map_err(|_| StorageFailure::Protocol)?;
        canonical.update(name);
        canonical.update(b":");
        canonical.update(field.trim());
        canonical.update(b"\n");
    }
    Ok(names.join(";"))
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    Zeroizing::new(mac.finalize().into_bytes().into())
}

pub(super) fn value(value: &str, sensitive: bool) -> Result<HeaderValue, StorageFailure> {
    let mut value = HeaderValue::from_str(value).map_err(|_| StorageFailure::Protocol)?;
    value.set_sensitive(sensitive);
    Ok(value)
}

pub(super) fn new_request(
    method: Method,
    url: Url,
    timeout: Duration,
) -> Result<Request, StorageFailure> {
    let host = url.host_str().ok_or(StorageFailure::Protocol)?;
    let host = url
        .port()
        .map_or_else(|| host.to_owned(), |port| format!("{host}:{port}"));
    let mut request = Request::new(method, url);
    *request.timeout_mut() = Some(timeout);
    request
        .headers_mut()
        .insert(header::HOST, value(&host, false)?);
    request
        .headers_mut()
        .insert(header::ACCEPT, HeaderValue::from_static("*/*"));
    Ok(request)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sigv4_matches_the_published_s3_range_example() {
        let credential = S3StaticCredential::new(
            "example-binding".into(),
            Zeroizing::new("AKIAIOSFODNN7EXAMPLE".into()),
            Zeroizing::new("wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into()),
            None,
        )
        .unwrap();
        let url = "https://examplebucket.s3.amazonaws.com/test.txt"
            .parse()
            .unwrap();
        let mut request = new_request(Method::GET, url, CONNECT_TIMEOUT).unwrap();
        request
            .headers_mut()
            .insert(header::RANGE, HeaderValue::from_static("bytes=0-9"));
        sign(&mut request, &credential, "us-east-1", "20130524T000000Z").unwrap();
        assert!(request.headers()[header::AUTHORIZATION].is_sensitive());
        assert_eq!(
            request.headers()[header::AUTHORIZATION].to_str().unwrap(),
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41",
        );
    }

    #[test]
    fn addressing_keeps_literal_paths_and_refuses_a_normalized_path() {
        let transport = S3Transport::HttpsSystemTrust;
        let location =
            S3Location::new_object("examplebucket", "us-west-2", b"/x//%41+ \xff").unwrap();
        let aws = Endpoint::new(S3Endpoint::AwsRegional, transport).unwrap();
        let url = aws
            .url(&location, S3Addressing::PathStyle, transport)
            .unwrap();
        assert_eq!(
            url.as_str(),
            "https://s3.us-west-2.amazonaws.com/examplebucket//x//%2541%2B%20%FF"
        );
        let mut url = aws
            .url(&location, S3Addressing::VirtualHostedStyle, transport)
            .unwrap();
        set_query(
            &mut url,
            &[("prefix", b"x/\xff +"), ("continuation-token", b"a/=+%")],
        )
        .unwrap();
        assert_eq!(
            url.as_str(),
            "https://examplebucket.s3.us-west-2.amazonaws.com//x//%2541%2B%20%FF?continuation-token=a%2F%3D%2B%25&prefix=x%2F%FF%20%2B"
        );
        for key in [b"x/./next".as_slice(), b"x/../next"] {
            let location = S3Location::new_object("examplebucket", "us-west-2", key).unwrap();
            assert_eq!(
                aws.url(&location, S3Addressing::PathStyle, transport),
                Err(StorageFailure::PermissionDenied)
            );
        }
    }
}
