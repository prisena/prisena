//! Bounded stock Hadoop NameNode RPC and shared HDFS transport limits.

mod client;
mod metadata;
mod operation;
mod proto;
mod resolver;
#[cfg(feature = "kerberos")]
pub mod sasl;

pub use client::NameNodeClient;
pub use metadata::{
    BlockToken, DataNodeAddress, DirectoryListing, Entry, EntryKind, LocatedBlock, LocatedFile,
    ServerDefaults,
};
#[cfg(feature = "kerberos")]
pub use metadata::{DataEncryptionKey, DataEncryptionKeyView};
#[cfg(feature = "kerberos")]
pub use operation::VerifiedSourceAllowance;
pub use operation::{
    ByteReservation, Cancellation, Operation, OperationLimits, OperationScope, OperationUsage,
    ProtocolBudget, ProtocolBytes,
};

/// The NameNode protection selected after Kerberos mutual authentication.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[repr(u8)]
pub enum NameNodeProtection {
    Authentication = 1,
    Integrity = 2,
    Privacy = 4,
}

/// DataNode protection established on the stock block-transfer connection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DataNodeProtection {
    Plaintext,
    Authentication,
    Integrity,
    TripleDesPrivacy,
    AesCtrPrivacy,
    MixedPrivacy,
}

impl DataNodeProtection {
    fn privacy(self) -> bool {
        matches!(
            self,
            Self::TripleDesPrivacy | Self::AesCtrPrivacy | Self::MixedPrivacy
        )
    }

    fn integrity(self) -> bool {
        matches!(self, Self::Integrity | Self::TripleDesPrivacy)
    }

    pub fn satisfies(self, minimum: prisena_hdfs_contract::MinimumProtectionV2) -> bool {
        use prisena_hdfs_contract::MinimumProtectionV2;
        match minimum {
            MinimumProtectionV2::FollowCluster => true,
            MinimumProtectionV2::IntegrityRequired => self.integrity(),
            MinimumProtectionV2::PrivacyRequired => self.privacy(),
        }
    }

    #[cfg(feature = "kerberos")]
    pub fn common_protection(self, other: Self) -> Self {
        if self == other {
            self
        } else if self == Self::Plaintext || other == Self::Plaintext {
            Self::Plaintext
        } else if self.privacy() && other.privacy() {
            Self::MixedPrivacy
        } else if self.integrity() && other.integrity() {
            Self::Integrity
        } else {
            Self::Authentication
        }
    }
}

/// Public authentication facts from a complete NameNode RPC.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NameNodeObservation {
    Simple,
    Kerberos(KerberosNameNodeFacts),
}

/// The mutually authenticated service, its ticket and the verified protection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KerberosNameNodeFacts {
    pub service_principal: String,
    pub ticket_encryption_type: u16,
    pub protection: NameNodeProtection,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LimitReason {
    LogicalRequests,
    PhysicalAttempts,
    SourceBytes,
    WireBytes,
    DirectoryEntries,
    ProtocolInput,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnsupportedSource {
    ErasureCoded,
    EncryptionZone,
    Symlink,
    UnderConstruction,
}

impl UnsupportedSource {
    pub fn subject(self) -> &'static str {
        match self {
            Self::ErasureCoded => "erasure-coded",
            Self::EncryptionZone => "encryption-zone",
            Self::Symlink => "symlink",
            Self::UnderConstruction => "under-construction",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    InvalidRequest,
    UnsupportedConfiguration,
    Canceled,
    Deadline,
    Connect,
    Io,
    Eof,
    Standby,
    AuthenticationMethod,
    KerberosAuthenticationMethod,
    CredentialUnavailable,
    CredentialExpired,
    PermissionDenied,
    NotFound,
    NotDirectory,
    NotFile,
    UnsupportedSource(UnsupportedSource),
    ProtectionInsufficient,
    KerberosProtectionInsufficient(NameNodeProtection),
    UnsupportedDataProtection,
    AccessToken,
    DataEncryptionKeyExpired,
    DataEncryptionKeyRefused,
    ReplicaUnavailable,
    Remote,
    Protocol,
    Checksum,
    Limit(LimitReason),
    Allocation,
}

impl Failure {
    /// A failed endpoint can be retried against an already frozen alternative.
    pub fn is_transport_failure(self) -> bool {
        matches!(self, Self::Connect | Self::Io | Self::Eof)
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRequest => formatter.write_str("invalid HDFS request"),
            Self::UnsupportedConfiguration => formatter.write_str(
                "HDFS requires configured NameNodes and an admitted authentication method",
            ),
            Self::Canceled => formatter.write_str("HDFS operation canceled"),
            Self::Deadline => formatter.write_str("HDFS deadline exceeded"),
            Self::Connect => formatter.write_str("HDFS endpoint unavailable"),
            Self::Io => formatter.write_str("HDFS transport I/O failed"),
            Self::Eof => formatter.write_str("HDFS connection ended before the complete response"),
            Self::Standby => formatter.write_str("HDFS NameNode is in Standby"),
            Self::AuthenticationMethod => {
                formatter.write_str("NameNode requires Kerberos for this connection")
            }
            Self::KerberosAuthenticationMethod => formatter
                .write_str("NameNode does not offer the configured Kerberos authentication"),
            Self::PermissionDenied => formatter.write_str("HDFS permission denied"),
            Self::CredentialUnavailable => formatter.write_str(
                "HDFS NameNode connection cannot be renewed while the Storage Session drains",
            ),
            Self::CredentialExpired => {
                formatter.write_str("HDFS NameNode Kerberos credentials expired")
            }
            Self::NotFound => formatter.write_str("HDFS entry not found"),
            Self::NotDirectory => formatter.write_str("HDFS entry is no longer a directory"),
            Self::NotFile => formatter.write_str("HDFS entry is not a regular file"),
            Self::UnsupportedSource(family) => {
                write!(formatter, "unsupported HDFS source ({})", family.subject())
            }
            Self::ProtectionInsufficient => {
                formatter.write_str("HDFS transport is below the required protection")
            }
            Self::KerberosProtectionInsufficient(protection) => {
                write!(
                    formatter,
                    "HDFS NameNode offered {protection:?} below the required protection"
                )
            }
            Self::UnsupportedDataProtection => {
                formatter.write_str("HDFS DataNode transfer requires encryption")
            }
            Self::AccessToken => formatter.write_str("HDFS block token refused"),
            Self::DataEncryptionKeyExpired => formatter.write_str("HDFS data-transfer key expired"),
            Self::DataEncryptionKeyRefused => formatter.write_str("HDFS data-transfer key refused"),
            Self::ReplicaUnavailable => {
                formatter.write_str("HDFS DataNode replica could not serve the block")
            }
            Self::Remote => formatter.write_str("HDFS server refused the operation"),
            Self::Protocol => formatter.write_str("invalid HDFS protocol response"),
            Self::Checksum => formatter.write_str("HDFS block checksum mismatch"),
            Self::Limit(axis) => write!(formatter, "HDFS operation exceeded {axis:?}"),
            Self::Allocation => formatter.write_str("unable to allocate bounded HDFS response"),
        }
    }
}

impl std::error::Error for Failure {}
pub type Result<T> = std::result::Result<T, Failure>;
