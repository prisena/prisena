//! The S3 transport inside a remote-reading Worker's confinement (ADR-0167):
//! name resolution, TLS trust and an anonymous request to a public AWS
//! bucket, from a process confined as a Worker is. It needs the internet, so
//! it is ignored by default:
//!
//! ```sh
//! cargo test -p prisena-plugin-sdk --features remote --test confined_remote -- --ignored
//! ```
#![cfg(feature = "remote")]

use object_store::ObjectStoreExt as _;
use object_store::path::Path;
use prisena_format_plugin_contract::grpc_wire::{
    AwsRegionalEndpoint, FixedRegion, RemoteAddressing, RemoteEndpoint, RemoteRegionBinding,
    RemoteSourceAuthority, RemoteTransportSecurity, remote_endpoint, remote_region_binding,
};
use prisena_format_worker_runtime::{AdapterCredential, Confinement, confine_process};
use prisena_model::RemoteReadBudgetPolicy;
use prisena_plugin_sdk::remote_store::build_store;

#[tokio::test]
#[ignore = "reaches a public S3 bucket over the internet"]
async fn the_s3_transport_reaches_a_public_bucket_from_a_confined_process() {
    // As a Worker does: load the trust roots, then enter the profile.
    prisena_plugin_sdk::prepare_confined_process();
    confine_process(Confinement {
        network: true,
        scratch: None,
    })
    .unwrap();
    let wire = RemoteSourceAuthority {
        bucket: Some("noaa-ghcn-pds".into()),
        transport: RemoteTransportSecurity::HttpsSystemTrust as i32,
        addressing: RemoteAddressing::VirtualHostedStyle as i32,
        endpoint: Some(RemoteEndpoint {
            kind: Some(remote_endpoint::Kind::AwsRegional(AwsRegionalEndpoint {
                region: Some("us-east-1".into()),
            })),
        }),
        region_binding: Some(RemoteRegionBinding {
            kind: Some(remote_region_binding::Kind::Fixed(FixedRegion {
                region: Some("us-east-1".into()),
            })),
        }),
        ..Default::default()
    };
    let store = build_store(
        &wire,
        AdapterCredential::Anonymous {
            generation: "anonymous".into(),
            expires_unix_seconds: None,
        },
        &RemoteReadBudgetPolicy::default(),
    )
    .unwrap();
    // Any S3 answer proves resolution, the TLS handshake against the system
    // trust store and the request; a transport failure does not.
    match store.head(&Path::from("prisena-confinement-probe")).await {
        Ok(_)
        | Err(object_store::Error::NotFound { .. })
        | Err(object_store::Error::PermissionDenied { .. })
        | Err(object_store::Error::Unauthenticated { .. }) => {}
        Err(error) => {
            let mut chain = error.to_string();
            let mut source = std::error::Error::source(&error);
            while let Some(cause) = source {
                chain.push_str(&format!(" <- {cause}"));
                source = cause.source();
            }
            panic!("the confined transport failed: {chain}");
        }
    }
}
