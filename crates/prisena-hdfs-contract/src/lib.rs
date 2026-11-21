//! Non-secret HDFS configuration. These values grant no source or network authority.

mod principal;
pub use principal::Principal;
mod endpoint;
pub use endpoint::{Endpoint, HostKind};
mod path;
pub use path::{HdfsAbsolutePath, HdfsMountedRootV1};
mod connection;
mod connection_v2;
pub use connection::{
    DataNodeMapping, DataNodeMappingInput, EndpointInput, HdfsConnectionConfigV1,
    HdfsProtectionPresetV1, HdfsReaderConfig, HdfsServiceConfig, ServiceBinding,
    ServiceBindingInput,
};
pub use connection_v2::{
    DataNodeAddressModeV2, DataNodeMappingInputV2, DataNodeMappingV2, HdfsAuthenticationInputV2,
    HdfsAuthenticationV2, HdfsConnectionConfigV2, MAX_KDC_ENDPOINTS, MinimumProtectionV2,
    NameNodeInputV2, NameNodeV2,
};

/// A non-secret user-input validation failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValidationError {
    InvalidPrincipal,
    InvalidEndpoint,
    InvalidPath,
    InvalidRealm,
    KdcEndpointCount,
    DataNodeMappingCount,
    PrincipalRealmMismatch,
    InvalidServicePrincipal,
    DuplicateAdvertisedEndpoint,
    ConflictingServiceBinding,
    InvalidSimpleUser,
    NameNodeCount,
    DuplicateNameNodeEndpoint,
    UnexpectedServicePrincipal,
    DataNodeAllowlistCount,
    DuplicateAllowedDataNodeEndpoint,
    DataNodeMappingLimit,
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidPrincipal => "HDFS principal requires a canonical fully qualified name, 1 to 8 nonempty components, an ASCII realm and at most 1024 UTF-8 bytes",
            Self::InvalidEndpoint => "HDFS endpoint requires a valid ASCII DNS/IP host of at most 255 bytes and a nonzero port, without URI syntax or wildcards",
            Self::InvalidPath => "HDFS path must be literal and absolute, within 4096 UTF-8 bytes, 128 components and 255 bytes per component, without empty, dot, reserved or control components",
            Self::InvalidRealm => "HDFS realm must contain 1 to 255 non-control ASCII bytes",
            Self::KdcEndpointCount => "HDFS requires 1 to 8 explicit KDC endpoints",
            Self::DataNodeMappingCount => "HDFS requires 1 to 64 explicit DataNode mappings",
            Self::PrincipalRealmMismatch => "HDFS principal does not belong to the explicit realm",
            Self::InvalidServicePrincipal => {
                "HDFS service principal requires two components and an explicit instance without _HOST"
            }
            Self::DuplicateAdvertisedEndpoint => {
                "HDFS DataNode advertised endpoints must be unique"
            }
            Self::ConflictingServiceBinding => {
                "HDFS DataNode connect endpoint has contradictory service principals"
            }
            Self::InvalidSimpleUser => "HDFS SIMPLE user name must contain 1 to 255 UTF-8 bytes without control characters",
            Self::NameNodeCount => "HDFS requires 1 to 8 explicit NameNode endpoints",
            Self::DuplicateNameNodeEndpoint => "HDFS NameNode endpoints must be unique",
            Self::UnexpectedServicePrincipal => "HDFS SIMPLE NameNodes do not take a service principal",
            Self::DataNodeAllowlistCount => "An HDFS DataNode allowlist requires 1 to 64 endpoints",
            Self::DuplicateAllowedDataNodeEndpoint => "HDFS DataNode allowlist endpoints must be unique",
            Self::DataNodeMappingLimit => "HDFS permits at most 64 DataNode mappings",
        })
    }
}

impl std::error::Error for ValidationError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_principal_preserves_explicit_identity_and_display() {
        let principal = Principal::new(r"research\/east/user\@lab\\desk@EXAMPLE.COM").unwrap();
        assert_eq!(
            principal.as_str(),
            r"research\/east/user\@lab\\desk@EXAMPLE.COM"
        );
        assert_eq!(
            principal.components().collect::<Vec<_>>(),
            ["research/east", "user@lab\\desk"]
        );
        assert_eq!(principal.realm(), "EXAMPLE.COM");
    }

    #[test]
    fn principal_admission_bounds_identity_before_ownership() {
        for invalid in [
            "user@",
            "user",
            "/user@REALM",
            "user//@REALM",
            "user@R/EALM",
            "user@R@EALM",
            r"u\ser@REALM",
            "u\nser@REALM",
            "user@R\u{0085}EALM",
            "user@例",
        ] {
            assert!(Principal::new(invalid).is_err(), "{invalid:?}");
        }
        assert!(Principal::new(&format!("{}@R", "a".repeat(1023))).is_err());
        assert!(Principal::new(&format!("u@{}", "R".repeat(256))).is_err());
        assert!(Principal::new("a/b/c/d/e/f/g/h/i@REALM").is_err());
        assert!(Principal::new("a/b/c/d/e/f/g/h@REALM").is_ok());
        assert!(Principal::new(&format!("{}@R", "a".repeat(1022))).is_ok());
        assert!(Principal::new(&format!("u@{}", "R".repeat(255))).is_ok());
        assert!(Principal::new("用户 name@REALM").is_ok());
    }

    #[test]
    fn structured_principal_has_one_reversible_canonical_spelling() {
        let principal = Principal::from_parts(&["用户 name", "host/@\\lab"], "R/E@A\\LM").unwrap();
        assert_eq!(principal.as_str(), r"用户 name/host\/\@\\lab@R\/E\@A\\LM");
        assert_eq!(Principal::new(principal.as_str()).unwrap(), principal);
        assert_eq!(principal.realm(), "R/E@A\\LM");
        assert!(Principal::from_parts(&[], "REALM").is_err());
        assert!(Principal::from_parts(&["a", ""], "REALM").is_err());
        assert!(Principal::from_parts(&["a"], "").is_err());
        assert!(Principal::from_parts(&[&"/".repeat(512)], "R").is_err());
    }

    #[test]
    fn explicit_endpoints_compare_dns_and_ip_identity_without_losing_spelling() {
        let dns = Endpoint::new("DN-1.Example", 19966).unwrap();
        assert_eq!(dns.host(), "DN-1.Example");
        assert_eq!(dns.port(), 19966);
        assert_eq!(dns.host_kind(), HostKind::Dns);
        assert_eq!(dns, Endpoint::new("dn-1.example", 19966).unwrap());
        assert_ne!(dns, Endpoint::new("dn-1.example", 19968).unwrap());
        let ipv4 = Endpoint::new("127.0.0.1", 19100).unwrap();
        assert_eq!(ipv4.host_kind(), HostKind::Ipv4);
        assert_eq!(ipv4.ip_addr().unwrap().to_string(), "127.0.0.1");
        assert_eq!(
            Endpoint::new("2001:0DB8::1", 19100).unwrap(),
            Endpoint::new("2001:db8:0:0:0:0:0:1", 19100).unwrap()
        );
        assert!(
            Endpoint::new("2001:db8::1", 19100)
                .unwrap()
                .ip_addr()
                .is_some()
        );
    }

    #[test]
    fn endpoint_admission_rejects_urls_ambiguous_numbers_and_unbounded_names() {
        for invalid in [
            "",
            "user@host",
            "hdfs://host",
            "host/path",
            "host?x",
            "host#x",
            "*.example",
            "[::1]",
            "fe80::1%en0",
            "host\n",
            "例.example",
            "a..b",
            ".host",
            "-host",
            "host-",
            "127.1",
            "127.0.0.01",
            "2130706433",
            "0x7f000001",
            "0x7f.0.0.1",
        ] {
            assert!(Endpoint::new(invalid, 1).is_err(), "{invalid:?}");
        }
        assert!(Endpoint::new("host", 0).is_err());
        assert!(Endpoint::new(&"h".repeat(256), 1).is_err());
        assert!(Endpoint::new(&format!("{}.example", "h".repeat(64)), 1).is_err());
        let maximum = format!(
            "{}.{}.{}.{}",
            "a".repeat(63),
            "b".repeat(63),
            "c".repeat(63),
            "d".repeat(63)
        );
        assert_eq!(maximum.len(), 255);
        assert!(Endpoint::new(&maximum, 65535).is_err());
        assert!(Endpoint::new("host.example", 65535).is_ok());
        assert!(Endpoint::new("123a.example.", 1).is_ok());
    }

    #[test]
    fn mounted_paths_resolve_literal_components_and_compare_component_containment() {
        let mount = HdfsMountedRootV1::new("/warehouse/data").unwrap();
        let child = mount
            .resolve_components(&["2026", "%2e%2e", "例.parquet"])
            .unwrap();
        assert_eq!(child.as_str(), "/warehouse/data/2026/%2e%2e/例.parquet");
        assert_eq!(child.depth(), 5);
        assert!(mount.absolute_path().contains(&child));
        assert!(
            !mount
                .absolute_path()
                .contains(&HdfsAbsolutePath::new("/warehouse/database/file").unwrap())
        );
        assert!(HdfsAbsolutePath::new("/").unwrap().contains(&child));
        assert_eq!(
            mount.resolve_components(&[]).unwrap(),
            *mount.absolute_path()
        );
        assert_eq!(
            HdfsAbsolutePath::new("/")
                .unwrap()
                .child("literal%2f")
                .unwrap()
                .as_str(),
            "/literal%2f"
        );
    }

    #[test]
    fn literal_paths_refuse_traversal_reserved_components_and_independent_limits() {
        for invalid in [
            "",
            "relative",
            "hdfs://nn/path",
            "//a",
            "/a//b",
            "/a/",
            "/.",
            "/a/../b",
            "/a/.snapshot/b",
            "/.reserved/raw",
            "/a\0b",
            "/a\u{0085}b",
        ] {
            assert!(HdfsAbsolutePath::new(invalid).is_err(), "{invalid:?}");
        }
        assert!(HdfsAbsolutePath::new(&format!("/{}", "a".repeat(256))).is_err());
        assert!(HdfsAbsolutePath::new(&format!("/{}", vec!["a"; 129].join("/"))).is_err());
        assert!(HdfsAbsolutePath::new(&format!("/{}", vec!["a"; 128].join("/"))).is_ok());
        let exact = format!("/{}", vec!["a".repeat(255); 16].join("/"));
        assert_eq!(exact.len(), 4096);
        assert!(HdfsAbsolutePath::new(&exact).is_ok());
        assert!(HdfsAbsolutePath::new(&format!("{exact}/a")).is_err());
        let root = HdfsMountedRootV1::new("/data").unwrap();
        for invalid_child in [
            "",
            ".",
            "..",
            "a/b",
            "/outside",
            ".snapshot",
            ".reserved",
            "a\n",
        ] {
            assert!(root.resolve_components(&[invalid_child]).is_err());
        }
        assert!(root.resolve_components(&vec!["a"; 128]).is_err());
        assert!(HdfsAbsolutePath::new(&exact).unwrap().child("x").is_err());
        assert_eq!(
            root.resolve_components(&["%2f", "%2E%2E", "a\\b"])
                .unwrap()
                .as_str(),
            "/data/%2f/%2E%2E/a\\b"
        );
    }

    #[test]
    fn connection_freezes_explicit_realm_services_and_read_only_protection() {
        let config = HdfsConnectionConfigV1::new(
            "EXAMPLE.COM",
            "用户 name@EXAMPLE.COM",
            &[EndpointInput {
                host: "127.0.0.1",
                port: 88,
            }],
            ServiceBindingInput {
                endpoint: EndpointInput {
                    host: "NN.Example",
                    port: 19100,
                },
                principal: "nn/localhost@EXAMPLE.COM",
            },
            &[DataNodeMappingInput {
                advertised: EndpointInput {
                    host: "dn.example",
                    port: 19966,
                },
                connect: EndpointInput {
                    host: "127.0.0.1",
                    port: 19968,
                },
                principal: "dn/localhost@EXAMPLE.COM",
            }],
        )
        .unwrap();
        assert_eq!(config.realm(), "EXAMPLE.COM");
        assert_eq!(
            config.client_principal().components().collect::<Vec<_>>(),
            ["用户 name"]
        );
        assert_eq!(config.kdc_endpoints()[0].port(), 88);
        assert_eq!(config.namenode().endpoint().host(), "NN.Example");
        assert_eq!(
            config
                .namenode()
                .principal()
                .components()
                .collect::<Vec<_>>(),
            ["nn", "localhost"]
        );
        let mapping = &config.datanode_mappings()[0];
        assert_eq!(mapping.advertised_endpoint().port(), 19966);
        assert_eq!(mapping.service().endpoint().port(), 19968);
        assert_eq!(
            mapping.service().principal().as_str(),
            "dn/localhost@EXAMPLE.COM"
        );
        assert_eq!(
            config.protection(),
            HdfsProtectionPresetV1::Aes256Sha2GssapiPrivacy
        );
    }

    #[test]
    fn connection_requires_bounded_same_realm_explicit_services() {
        let endpoint = EndpointInput {
            host: "localhost",
            port: 88,
        };
        let dn = DataNodeMappingInput {
            advertised: EndpointInput {
                host: "dn",
                port: 1,
            },
            connect: EndpointInput {
                host: "dn",
                port: 2,
            },
            principal: "dn/instance@REALM",
        };
        let make = |realm: &str,
                    client: &str,
                    kdcs: &[EndpointInput<'_>],
                    service: &str,
                    dns: &[DataNodeMappingInput<'_>]| {
            HdfsConnectionConfigV1::new(
                realm,
                client,
                kdcs,
                ServiceBindingInput {
                    endpoint,
                    principal: service,
                },
                dns,
            )
        };
        assert!(make("", "u@REALM", &[endpoint], "nn/instance@REALM", &[dn]).is_err());
        assert!(make("例", "u@REALM", &[endpoint], "nn/instance@REALM", &[dn]).is_err());
        assert!(
            make(
                &"R".repeat(256),
                "u@REALM",
                &[endpoint],
                "nn/instance@REALM",
                &[dn]
            )
            .is_err()
        );
        assert!(make("REALM", "u@OTHER", &[endpoint], "nn/instance@REALM", &[dn]).is_err());
        assert!(make("REALM", "u@REALM", &[], "nn/instance@REALM", &[dn]).is_err());
        assert!(
            make(
                "REALM",
                "u@REALM",
                &[endpoint; 9],
                "nn/instance@REALM",
                &[dn]
            )
            .is_err()
        );
        assert!(
            make(
                "REALM",
                "u@REALM",
                &[endpoint; 8],
                "nn/instance@REALM",
                &[dn]
            )
            .is_ok()
        );
        for service in [
            "nn@REALM",
            "nn/instance/extra@REALM",
            "nn/instance@OTHER",
            "nn/_HOST@REALM",
        ] {
            assert!(make("REALM", "u@REALM", &[endpoint], service, &[dn]).is_err());
        }
        assert!(make("REALM", "u@REALM", &[endpoint], "nn/instance@REALM", &[]).is_err());
        assert!(
            make(
                "REALM",
                "u@REALM",
                &[endpoint],
                "nn/instance@REALM",
                &[dn; 65]
            )
            .is_err()
        );
        assert!(
            make(
                "REALM",
                "u@REALM",
                &[endpoint],
                "nn/instance@REALM",
                &[DataNodeMappingInput {
                    principal: "dn/instance@OTHER",
                    ..dn
                }]
            )
            .is_err()
        );
        assert!(
            make(
                "REALM",
                "u@REALM",
                &[endpoint],
                "nn/instance@REALM",
                &[DataNodeMappingInput {
                    principal: "dn/_HOST@REALM",
                    ..dn
                }]
            )
            .is_err()
        );
        let escaped_dn = DataNodeMappingInput {
            principal: r"dn/instance@R\/E\@A\\LM",
            ..dn
        };
        assert!(
            make(
                "R/E@A\\LM",
                r"u@R\/E\@A\\LM",
                &[endpoint],
                r"nn/instance@R\/E\@A\\LM",
                &[escaped_dn]
            )
            .is_ok()
        );
    }

    #[test]
    fn datanode_mappings_are_exact_and_shared_services_must_be_consistent() {
        let endpoint = EndpointInput {
            host: "localhost",
            port: 88,
        };
        let dn = DataNodeMappingInput {
            advertised: EndpointInput {
                host: "DN.Example",
                port: 19966,
            },
            connect: EndpointInput {
                host: "127.0.0.1",
                port: 19968,
            },
            principal: "dn/instance@REALM",
        };
        let second = DataNodeMappingInput {
            advertised: EndpointInput {
                host: "second.example",
                port: 19966,
            },
            ..dn
        };
        let make = |dns: &[DataNodeMappingInput<'_>]| {
            HdfsConnectionConfigV1::new(
                "REALM",
                "u@REALM",
                &[endpoint],
                ServiceBindingInput {
                    endpoint,
                    principal: "nn/instance@REALM",
                },
                dns,
            )
        };
        let config = make(&[dn, second]).unwrap();
        assert_eq!(
            config
                .mapping_for(&Endpoint::new("dn.example", 19966).unwrap())
                .unwrap()
                .service()
                .endpoint()
                .port(),
            19968
        );
        assert!(
            config
                .mapping_for(&Endpoint::new("other.example", 19966).unwrap())
                .is_none()
        );
        assert_eq!(
            make(&[dn, dn]),
            Err(ValidationError::DuplicateAdvertisedEndpoint)
        );
        assert_eq!(
            make(&[
                dn,
                DataNodeMappingInput {
                    advertised: EndpointInput {
                        host: "dn.example",
                        port: 19966
                    },
                    ..second
                }
            ]),
            Err(ValidationError::DuplicateAdvertisedEndpoint)
        );
        assert_eq!(
            make(&[
                dn,
                DataNodeMappingInput {
                    principal: "dn/other@REALM",
                    ..second
                }
            ]),
            Err(ValidationError::ConflictingServiceBinding)
        );
        assert!(
            make(&[
                dn,
                DataNodeMappingInput {
                    connect: EndpointInput {
                        host: "127.0.0.2",
                        port: 19968
                    },
                    ..second
                }
            ])
            .is_ok()
        );
        let all = (1..=64)
            .map(|port| DataNodeMappingInput {
                advertised: EndpointInput {
                    host: "dn.example",
                    port,
                },
                ..dn
            })
            .collect::<Vec<_>>();
        assert_eq!(make(&all).unwrap().datanode_mappings().len(), 64);
    }

    #[test]
    fn explicit_service_names_do_not_inherit_instance_template_restrictions() {
        let endpoint = EndpointInput {
            host: "localhost",
            port: 1,
        };
        let config = HdfsConnectionConfigV1::new(
            "REALM",
            "_HOST@REALM",
            &[endpoint],
            ServiceBindingInput {
                endpoint,
                principal: "_HOST/explicit@REALM",
            },
            &[DataNodeMappingInput {
                advertised: endpoint,
                connect: endpoint,
                principal: "_HOST/explicit@REALM",
            }],
        )
        .unwrap();
        assert_eq!(config.client_principal().as_str(), "_HOST@REALM");
        assert_eq!(
            config
                .namenode()
                .principal()
                .components()
                .collect::<Vec<_>>(),
            ["_HOST", "explicit"]
        );
    }

    #[test]
    fn dns_names_obey_the_encoded_name_limit_including_the_root_label() {
        let maximum = format!(
            "{}.{}.{}.{}",
            "a".repeat(63),
            "b".repeat(63),
            "c".repeat(63),
            "d".repeat(61)
        );
        assert_eq!(maximum.len(), 253);
        assert!(Endpoint::new(&maximum, 1).is_ok());
        assert!(Endpoint::new(&format!("{maximum}."), 1).is_ok());
        assert!(Endpoint::new(&format!("{maximum}d"), 1).is_err());
        assert!(Endpoint::new(&format!("{maximum}d."), 1).is_err());
    }
}
