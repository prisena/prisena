//! Source profiles: declared `SourceTraits` plus the fake server's behavior.
//!
//! The five classes of the WP1 card. Each profile declares contract facts
//! and configures how its fake behaves; the harness self-check proves the
//! behavior honors the declaration. Every declared capability is marked
//! `application: NotQualified`: a fake never qualifies a real source.

use std::time::Duration;

use crate::workspace_browser::contract::{
    BindingRevision, Capability, CapabilityEpoch, ChangeHints, CompletenessBasis, CompletionRule,
    CompletionSignal, CrossOperationContinuation, CrossOperationIdentity, EndpointKind,
    EnumerationMode, NameLookup, NamespaceContainment, NativeScope, NaturalMetadata,
    PageConsistency, Positioning, ProbeKind, ProbeSupport, SourceTraits,
};
use crate::workspace_browser::wire::{
    BrowserComparator, BrowserLeaseAcquisition, BrowserQualification, BrowserQualificationState,
    BrowserTimePrecision,
};

/// Completion profile ids the SFTP/FTP fakes name in `QualifiedSource`.
pub(crate) const SIM_SFTP_COMPLETION_PROFILE: u64 =
    crate::workspace_browser::contract::completion_profiles::SFTP_V3;
pub(crate) const SIM_FTP_COMPLETION_PROFILE: u64 =
    crate::workspace_browser::contract::completion_profiles::FTPS_MLSD;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SimSourceClass {
    /// S3 general bucket: native token + StartAfter, UTF-8 unsigned order.
    OrderedToken,
    /// HDFS: signed order, startAfter inside one Slice, batch-consistent.
    OrderedRange,
    /// SFTP v3: connection handle, read-ahead, out-of-order replies.
    UnorderedHandle,
    /// FTP MLSD or Local readdir: forward-only stream; disconnect rescans.
    NonResumableStream,
    /// Server-reported completeness with truncation notices or silent skips.
    ServerReported,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SimMechanics {
    Token,
    Range,
    Handle,
    Stream,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StreamFlavor {
    /// Local readdir: observation-owned stream, no server timeout, FSEvents.
    Local,
    /// FTPS MLSD: data close_notify plus 226, no continuation.
    Ftps,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ServerReportedFlavor {
    /// Pure-FTPd `-L`: stops at `limit` and says `226 Output truncated…`.
    PureFtpdTruncation { limit: usize },
    /// A peer limit nobody discloses: ends with an ordinary 226.
    SilentTruncation { limit: usize },
    /// ProFTPD `HideFiles ^\.`: dot names skipped, ordinary 226.
    ProFtpdHiddenSkip,
    /// OpenSSH sftp-server: lstat failures skipped, then EOF.
    OpenSshUnstatableSkip,
}

/// How a forward stream's data/control channels end (FTP; Local is always Clean).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StreamEnd {
    /// Data EOF (after close_notify for FTPS) and a 226/250 completion.
    Clean,
    /// Data EOF followed by 426/451: a failure, never completion (B06).
    ControlFailure,
    /// TCP FIN without close_notify or no completion reply: not evidence.
    TransportCut,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct ServerQuirks {
    /// Stop emitting after this many entries; `true` discloses it in the end reply.
    pub truncate_after: Option<(usize, bool)>,
    /// Silently skip entries whose per-entry attributes fail.
    pub skip_unstatable: bool,
    /// Silently skip names starting with `.`.
    pub hide_dot_names: bool,
}

/// Arrival order of concurrent replies (SFTP read-ahead).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReplyOrder {
    Dispatch,
    Reversed,
    /// An EOF reply overtakes every earlier NAME reply (B06).
    EofFirst,
    Seeded(u64),
}

/// What an ordinary legal end may claim before omissions degrade it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum EndBasis {
    ServerReported,
    #[allow(
        dead_code,
        reason = "Unknown-completeness fixture profile for Driver harnesses"
    )]
    Unknown,
    /// A test-only qualified profile; real qualification needs a cohort.
    Qualified(String),
}

#[derive(Clone, Debug)]
pub(crate) struct SimSourceProfile {
    pub class: SimSourceClass,
    pub mechanics: SimMechanics,
    pub flavor: Option<StreamFlavor>,
    pub traits: SourceTraits,
    /// Server page/batch/READDIR/chunk size.
    pub page_entries: usize,
    /// Concurrent READDIR requests (Handle only).
    pub read_ahead: usize,
    pub reply_order: ReplyOrder,
    /// Round-trip time charged at every reply.
    pub latency: Duration,
    /// Requested per-attempt deadline.
    pub attempt_timeout: Duration,
    /// Extra attempts after a transient (EndpointUnavailable/Throttled) failure.
    pub retries: u32,
    pub retry_backoff: Duration,
    pub quirks: ServerQuirks,
    pub stream_end: StreamEnd,
    pub end_basis: EndBasis,
    /// Some: each preparation acquires a Generation with this lifetime.
    pub credential_lifetime: Option<Duration>,
    /// Some: pre-Slice reservation permits (HDFS NN channels).
    pub nn_channels: Option<u32>,
    /// Whether the source may wait indefinitely for the next demand.
    pub backpressure_tolerant: bool,
    pub cleanup_latency: Duration,
    pub time_precision: BrowserTimePrecision,
    pub acquisition: BrowserLeaseAcquisition,
}

fn simulated() -> BrowserQualification {
    BrowserQualification {
        reason: None,
        client: BrowserQualificationState::Supported,
        server: BrowserQualificationState::Supported,
        configuration: BrowserQualificationState::Supported,
        application: BrowserQualificationState::NotQualified,
    }
}

pub(crate) fn declared<T>(value: T) -> Capability<T> {
    Capability {
        value: Some(value),
        qualification: simulated(),
    }
}

pub(crate) fn sim_binding(name: &str) -> BindingRevision {
    BindingRevision {
        connection: format!("sim-{name}"),
        revision: "1".into(),
        binding: format!("sim-{name}-binding"),
        endpoint: format!("{name}.sim.invalid"),
        trust_epoch: 1,
    }
}

struct TraitSpec {
    endpoint: EndpointKind,
    binding: Option<BindingRevision>,
    enumeration: EnumerationMode,
    comparator: BrowserComparator,
    continuation: CrossOperationContinuation,
    positioning: Positioning,
    consistency: PageConsistency,
    completion: CompletionSignal,
    probe: ProbeSupport,
    identity: CrossOperationIdentity,
    lookup: NameLookup,
    hints: ChangeHints,
    containment: NamespaceContainment,
    metadata: NaturalMetadata,
    completion_rule: CompletionRule,
}

fn traits(spec: TraitSpec) -> SourceTraits {
    SourceTraits {
        epoch: CapabilityEpoch(1),
        endpoint: spec.endpoint,
        binding: spec.binding,
        enumeration: declared(spec.enumeration),
        comparator: declared(spec.comparator),
        continuation: declared(spec.continuation),
        positioning: declared(spec.positioning),
        consistency: declared(spec.consistency),
        completion: declared(spec.completion),
        probe: declared(spec.probe),
        identity: declared(spec.identity),
        lookup: declared(spec.lookup),
        hints: declared(spec.hints),
        containment: declared(spec.containment),
        metadata: declared(spec.metadata),
        completion_rule: spec.completion_rule,
    }
}

impl SimSourceProfile {
    fn base(class: SimSourceClass, mechanics: SimMechanics, traits: SourceTraits) -> Self {
        Self {
            class,
            mechanics,
            flavor: None,
            traits,
            page_entries: 64,
            read_ahead: 1,
            reply_order: ReplyOrder::Dispatch,
            latency: Duration::from_millis(10),
            attempt_timeout: Duration::from_secs(15),
            retries: 2,
            retry_backoff: Duration::from_millis(100),
            quirks: ServerQuirks::default(),
            stream_end: StreamEnd::Clean,
            end_basis: EndBasis::ServerReported,
            credential_lifetime: None,
            nn_channels: None,
            backpressure_tolerant: true,
            cleanup_latency: Duration::from_millis(5),
            time_precision: BrowserTimePrecision::Milliseconds,
            acquisition: BrowserLeaseAcquisition::NoCredential,
        }
    }

    /// S3 general bucket (`SimNamespace::object_store` with `Utf8Unsigned`).
    pub(crate) fn ordered_token() -> Self {
        let mut profile = Self::base(
            SimSourceClass::OrderedToken,
            SimMechanics::Token,
            traits(TraitSpec {
                endpoint: EndpointKind::S3GeneralBucket,
                binding: Some(sim_binding("s3")),
                enumeration: EnumerationMode::NativeToken,
                comparator: BrowserComparator::Utf8UnsignedBytes,
                continuation: CrossOperationContinuation::ValidatedToken,
                positioning: Positioning::StartAfter,
                consistency: PageConsistency::PerKey,
                completion: CompletionSignal::IsTruncatedFalse,
                probe: ProbeSupport::Name(ProbeKind::ExactName),
                identity: CrossOperationIdentity::None,
                lookup: NameLookup::ByteExact,
                hints: ChangeHints::None,
                containment: NamespaceContainment::ServerEnforcedNamespace,
                metadata: NaturalMetadata {
                    size: true,
                    modified: true,
                    etag: true,
                    native_identity: false,
                },
                completion_rule: CompletionRule::S3DispatchedBeforeExpiry,
            }),
        );
        profile.credential_lifetime = Some(Duration::from_secs(900));
        profile.time_precision = BrowserTimePrecision::Seconds;
        profile.acquisition = BrowserLeaseAcquisition::FreshPerOperation;
        profile
    }

    /// HDFS (`NativeOrder::JavaSigned`): passes `validate_hdfs_capabilities`.
    pub(crate) fn ordered_range() -> Self {
        // `declared` marks every axis application-NotQualified, which the
        // HDFS RangeRelisting probe requires (`validate_hdfs_capabilities`).
        let traits = traits(TraitSpec {
            endpoint: EndpointKind::Hdfs,
            binding: Some(sim_binding("hdfs")),
            enumeration: EnumerationMode::NameStartAfter,
            comparator: BrowserComparator::JavaSignedBytes,
            continuation: CrossOperationContinuation::RestartOnly,
            positioning: Positioning::ForwardOnly,
            consistency: PageConsistency::NamespaceConsistentRange,
            completion: CompletionSignal::RemainingEntriesZero,
            probe: ProbeSupport::RangeRelisting,
            identity: CrossOperationIdentity::HdfsFileId,
            lookup: NameLookup::ByteExact,
            hints: ChangeHints::None,
            containment: NamespaceContainment::Unknown,
            metadata: NaturalMetadata {
                size: true,
                modified: true,
                etag: false,
                native_identity: true,
            },
            completion_rule: CompletionRule::HdfsGenerationClamped,
        });
        let mut profile = Self::base(SimSourceClass::OrderedRange, SimMechanics::Range, traits);
        profile.page_entries = 1_000; // Hadoop's default ls limit; ≤ 4,096 statuses
        profile.credential_lifetime = Some(Duration::from_secs(600));
        profile.nn_channels = Some(4);
        profile.acquisition = BrowserLeaseAcquisition::FreshPerOperation;
        profile
    }

    /// SFTP v3 against an OpenSSH-like server (`NativeOrder::Hashed`).
    pub(crate) fn unordered_handle() -> Self {
        let mut profile = Self::base(
            SimSourceClass::UnorderedHandle,
            SimMechanics::Handle,
            traits(TraitSpec {
                endpoint: EndpointKind::Sftp,
                binding: Some(sim_binding("sftp")),
                enumeration: EnumerationMode::ConnectionHandle,
                comparator: BrowserComparator::NoGlobalOrder,
                continuation: CrossOperationContinuation::RestartOnly,
                positioning: Positioning::ForwardOnly,
                consistency: PageConsistency::TraversalObservation,
                completion: CompletionSignal::EofAndAllPriorReplies,
                probe: ProbeSupport::Name(ProbeKind::PathResolvable),
                identity: CrossOperationIdentity::None,
                lookup: NameLookup::Unknown,
                hints: ChangeHints::None,
                containment: NamespaceContainment::PathPrecheckOnly,
                metadata: NaturalMetadata {
                    size: true,
                    modified: true,
                    etag: false,
                    native_identity: false,
                },
                completion_rule: CompletionRule::QualifiedSource {
                    clamp_to_generation: false,
                    profile: SIM_SFTP_COMPLETION_PROFILE,
                },
            }),
        );
        profile.page_entries = 100;
        profile.read_ahead = 4;
        profile.backpressure_tolerant = false;
        profile.time_precision = BrowserTimePrecision::Seconds;
        profile.acquisition = BrowserLeaseAcquisition::NoCredential;
        profile
    }

    /// Local readdir or FTPS MLSD (`NativeOrder::Hashed`).
    pub(crate) fn non_resumable_stream(flavor: StreamFlavor) -> Self {
        let local = flavor == StreamFlavor::Local;
        let mut profile = Self::base(
            SimSourceClass::NonResumableStream,
            SimMechanics::Stream,
            traits(TraitSpec {
                endpoint: if local {
                    EndpointKind::LocalVolume
                } else {
                    EndpointKind::Ftps
                },
                binding: (!local).then(|| sim_binding("ftps")),
                enumeration: EnumerationMode::NonResumableStream,
                comparator: BrowserComparator::NoGlobalOrder,
                continuation: if local {
                    CrossOperationContinuation::ObservationOwnedStream
                } else {
                    CrossOperationContinuation::RestartOnly
                },
                positioning: Positioning::ForwardOnly,
                consistency: PageConsistency::TraversalObservation,
                completion: if local {
                    CompletionSignal::DirectoryStreamEnd
                } else {
                    CompletionSignal::AuthenticatedTlsCloseAndControlCompletion
                },
                probe: ProbeSupport::Name(if local {
                    ProbeKind::ExactName
                } else {
                    ProbeKind::Ambiguous
                }),
                identity: if local {
                    CrossOperationIdentity::DevInoBirthtime
                } else {
                    CrossOperationIdentity::None
                },
                // Local reports its volume's lookup per directory.
                lookup: if local {
                    NameLookup::ByteExact
                } else {
                    NameLookup::Unknown
                },
                hints: if local {
                    ChangeHints::FseventsInvalidation
                } else {
                    ChangeHints::None
                },
                containment: if local {
                    NamespaceContainment::DescriptorRelativeNoFollow
                } else {
                    NamespaceContainment::PathPrecheckOnly
                },
                metadata: NaturalMetadata {
                    size: true,
                    modified: true,
                    etag: false,
                    native_identity: local,
                },
                completion_rule: if local {
                    CompletionRule::LocalOperationDeadline
                } else {
                    CompletionRule::QualifiedSource {
                        clamp_to_generation: false,
                        profile: SIM_FTP_COMPLETION_PROFILE,
                    }
                },
            }),
        );
        profile.flavor = Some(flavor);
        profile.page_entries = 128;
        profile.backpressure_tolerant = local;
        profile.latency = if local {
            Duration::from_millis(1)
        } else {
            Duration::from_millis(10)
        };
        profile.time_precision = if local {
            BrowserTimePrecision::Nanoseconds
        } else {
            BrowserTimePrecision::Seconds
        };
        profile
    }

    /// ServerReported peers: FTP truncation/hiding or SFTP silent lstat skips.
    pub(crate) fn server_reported(flavor: ServerReportedFlavor) -> Self {
        let mut profile = match flavor {
            ServerReportedFlavor::OpenSshUnstatableSkip => Self::unordered_handle(),
            _ => Self::non_resumable_stream(StreamFlavor::Ftps),
        };
        profile.class = SimSourceClass::ServerReported;
        profile.quirks = match flavor {
            ServerReportedFlavor::PureFtpdTruncation { limit } => ServerQuirks {
                truncate_after: Some((limit, true)),
                ..ServerQuirks::default()
            },
            ServerReportedFlavor::SilentTruncation { limit } => ServerQuirks {
                truncate_after: Some((limit, false)),
                ..ServerQuirks::default()
            },
            ServerReportedFlavor::ProFtpdHiddenSkip => ServerQuirks {
                hide_dot_names: true,
                skip_unstatable: true,
                ..ServerQuirks::default()
            },
            ServerReportedFlavor::OpenSshUnstatableSkip => ServerQuirks {
                skip_unstatable: true,
                ..ServerQuirks::default()
            },
        };
        profile
    }

    /// The basis an ordinary legal end may report over `scope`, before
    /// omissions degrade it (`CompletenessBasis::after_end`).
    pub(crate) fn end_basis(&self, scope: &NativeScope) -> CompletenessBasis {
        match &self.end_basis {
            EndBasis::ServerReported => CompletenessBasis::ServerReported,
            EndBasis::Unknown => CompletenessBasis::Unknown,
            EndBasis::Qualified(profile) => CompletenessBasis::Qualified {
                profile: profile.clone(),
                scope: scope.clone(),
            },
        }
    }

    pub(crate) fn comparator(&self) -> BrowserComparator {
        self.traits
            .comparator
            .value
            .unwrap_or(BrowserComparator::NoGlobalOrder)
    }

    pub(crate) fn probe_kind(&self) -> Option<ProbeKind> {
        match self.traits.probe.value {
            Some(ProbeSupport::Name(kind)) => Some(kind),
            _ => None,
        }
    }

    pub(crate) fn is_local(&self) -> bool {
        self.flavor == Some(StreamFlavor::Local)
    }
}
