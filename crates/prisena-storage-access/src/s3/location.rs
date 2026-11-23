//! Literal S3 addresses and revision evidence used by the Host.

use crate::{LimitAxis, StorageFailure};

const MAX_BUCKET_BYTES: usize = 255;
pub(super) const MAX_REGION_BYTES: usize = 128;
pub(super) const MAX_KEY_BYTES: usize = 1_024;
/// A saved prefix can use the full key length before its delimiter is appended.
pub const MAX_PREFIX_BYTES: usize = MAX_KEY_BYTES + 1;
const MAX_VALIDATOR_BYTES: usize = 1_024;

/// A bucket and region with either a delimiter-terminated directory prefix
/// or the exact bytes of an object key. A zero-length prefix lists the bucket.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct S3Location {
    bucket: Box<str>,
    region: Box<str>,
    key: Box<[u8]>,
    is_prefix: bool,
}

impl S3Location {
    pub fn new_prefix(bucket: &str, region: &str, prefix: &[u8]) -> Result<Self, StorageFailure> {
        if !prefix.is_empty() && !prefix.ends_with(b"/") {
            return Err(StorageFailure::NotDirectory);
        }
        Self::new(bucket, region, prefix, true)
    }

    pub fn new_object(bucket: &str, region: &str, key: &[u8]) -> Result<Self, StorageFailure> {
        if key.is_empty() {
            return Err(StorageFailure::NotFile);
        }
        Self::new(bucket, region, key, false)
    }

    fn new(
        bucket: &str,
        region: &str,
        key: &[u8],
        is_prefix: bool,
    ) -> Result<Self, StorageFailure> {
        let max_key_bytes = if is_prefix {
            MAX_PREFIX_BYTES
        } else {
            MAX_KEY_BYTES
        };
        if bucket.len() > MAX_BUCKET_BYTES
            || region.len() > MAX_REGION_BYTES
            || key.len() > max_key_bytes
        {
            return Err(StorageFailure::Limit(LimitAxis::ProtocolInput));
        }
        if !valid_bucket(bucket) || !valid_region(region) {
            return Err(StorageFailure::PermissionDenied);
        }
        Ok(Self {
            bucket: bucket.into(),
            region: region.into(),
            key: key.into(),
            is_prefix,
        })
    }

    pub fn bucket(&self) -> &str {
        &self.bucket
    }

    pub fn region(&self) -> &str {
        &self.region
    }

    pub fn prefix(&self) -> Option<&[u8]> {
        self.is_prefix.then_some(&self.key)
    }

    pub fn object_key(&self) -> Option<&[u8]> {
        (!self.is_prefix).then_some(&self.key)
    }

    pub fn object_uri(&self) -> Option<String> {
        self.object_key().map(|key| {
            format!(
                "s3://{}/{}",
                self.bucket,
                super::encoding::uri_encode(key, false)
            )
        })
    }
}

fn valid_bucket(bucket: &str) -> bool {
    !matches!(bucket, "" | "." | "..") && valid_region(bucket)
}

pub(super) fn valid_region(region: &str) -> bool {
    !region.is_empty()
        && region
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

/// The exact identity and validators observed by an S3 HEAD request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct S3ObjectWitness {
    location: S3Location,
    etag: Box<str>,
    version: Option<Box<str>>,
    length: u64,
    modified_seconds: i64,
}

impl S3ObjectWitness {
    pub fn new(
        location: S3Location,
        etag: &str,
        version: Option<&str>,
        length: u64,
        modified_seconds: i64,
    ) -> Result<Self, StorageFailure> {
        if location.object_key().is_none() {
            return Err(StorageFailure::NotFile);
        }
        let Some(opaque_tag) = etag.strip_prefix('"').and_then(|tag| tag.strip_suffix('"')) else {
            return Err(StorageFailure::Protocol);
        };
        if etag.len() > MAX_VALIDATOR_BYTES
            || !opaque_tag
                .bytes()
                .all(|byte| matches!(byte, b'!' | b'#'..=b'~'))
            || modified_seconds == 0
        {
            return Err(StorageFailure::Protocol);
        }
        let version = version.filter(|value| !matches!(*value, "" | "null"));
        if version.is_some_and(|id| {
            id.len() > MAX_VALIDATOR_BYTES || !id.bytes().all(|byte| byte.is_ascii_graphic())
        }) {
            return Err(StorageFailure::Protocol);
        }
        Ok(Self {
            location,
            etag: etag.into(),
            version: version.map(Into::into),
            length,
            modified_seconds,
        })
    }

    pub fn location(&self) -> &S3Location {
        &self.location
    }

    pub fn etag(&self) -> &str {
        &self.etag
    }

    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    pub fn file_len(&self) -> u64 {
        self.length
    }

    pub fn modified_seconds(&self) -> i64 {
        self.modified_seconds
    }

    pub(crate) fn canonical_bytes(&self) -> Vec<u8> {
        let fields = [
            self.location.bucket.as_bytes(),
            self.location.region.as_bytes(),
            &self.location.key,
            self.etag.as_bytes(),
            self.version().unwrap_or_default().as_bytes(),
        ];
        let mut bytes = Vec::new();
        bytes.push(3);
        bytes.extend_from_slice(&self.length.to_be_bytes());
        bytes.extend_from_slice(&self.modified_seconds.to_be_bytes());
        for value in fields {
            bytes.extend_from_slice(&(value.len() as u32).to_be_bytes());
            bytes.extend_from_slice(value);
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RemoteLocator, RevisionWitness};

    #[test]
    fn a_saved_maximum_prefix_can_append_its_delimiter() {
        let mut prefix = vec![b'a'; MAX_KEY_BYTES];
        prefix.push(b'/');
        let location = S3Location::new_prefix("bucket", "us-east-1", &prefix).unwrap();
        assert_eq!(location.prefix(), Some(prefix.as_slice()));
        assert!(S3Location::new_object("bucket", "us-east-1", &prefix).is_err());
    }

    #[test]
    fn literal_s3_location_keeps_type_and_original_key_bytes() {
        let key = b"/repeated//./literal%2F/\xff/";
        let prefix = S3Location::new_prefix("Fixed_Bucket", "us-east-1", key).unwrap();
        let object = S3Location::new_object("Fixed_Bucket", "us-east-1", key).unwrap();
        assert_eq!(prefix.prefix(), Some(key.as_slice()));
        assert_eq!(object.object_key(), Some(key.as_slice()));
        assert_ne!(prefix, object);
        let remote = RemoteLocator::from(object.clone());
        assert!(remote.as_path().is_none());
        assert_eq!(remote.as_s3(), Some(&object));
        assert!(
            RemoteLocator::relative("file".into())
                .unwrap()
                .as_s3()
                .is_none()
        );
        assert_eq!(
            S3Location::new_object("bucket", "us-east-1", &[b'a'; MAX_KEY_BYTES + 1]),
            Err(StorageFailure::Limit(LimitAxis::ProtocolInput)),
        );
        assert_eq!(
            S3Location::new_prefix("bucket", "us-east-1", b"prefix"),
            Err(StorageFailure::NotDirectory),
        );
    }

    #[test]
    fn witness_encoding_binds_location_and_every_guard() {
        let make = |bucket, region, key, etag, version, length, modified| {
            let location = S3Location::new_object(bucket, region, key).unwrap();
            RevisionWitness::S3(
                S3ObjectWitness::new(location, etag, version, length, modified).unwrap(),
            )
        };
        let original = make("buck", "r1", b"k/\xff", "\"tag\"", None, 32, 17);
        for changed in [
            make("buck2", "r1", b"k/\xff", "\"tag\"", None, 32, 17),
            make("buck", "r2", b"k/\xff", "\"tag\"", None, 32, 17),
            make("buck", "r1", b"k/%FF", "\"tag\"", None, 32, 17),
            make("buck", "r1", b"k/\xff", "\"new\"", None, 32, 17),
            make("buck", "r1", b"k/\xff", "\"tag\"", Some("a+=/"), 32, 17),
            make("buck", "r1", b"k/\xff", "\"tag\"", None, 33, 17),
            make("buck", "r1", b"k/\xff", "\"tag\"", None, 32, 18),
        ] {
            assert_ne!(original.canonical_bytes(), changed.canonical_bytes());
        }
        assert_eq!(
            original,
            make("buck", "r1", b"k/\xff", "\"tag\"", Some("null"), 32, 17)
        );
        assert_eq!(original.file_len(), 32);
        assert_eq!(original.modified_unix_time(), (17, 0));
    }

    #[test]
    fn invalid_revision_validators_do_not_bind_objects() {
        let location = S3Location::new_object("bucket", "us-east-1", b"k").unwrap();
        for invalid in ["", "*", "W/\"tag\"", "\"a\", \"b\"", "\"a b\""] {
            assert_eq!(
                S3ObjectWitness::new(location.clone(), invalid, None, 1, 1),
                Err(StorageFailure::Protocol)
            );
        }
        assert_eq!(
            S3ObjectWitness::new(location.clone(), "\"ok\"", Some("bad\nversion"), 1, 1),
            Err(StorageFailure::Protocol)
        );
        assert_eq!(
            S3ObjectWitness::new(location, "\"ok\"", None, 1, 0),
            Err(StorageFailure::Protocol)
        );
    }
}
