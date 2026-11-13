//! Preserve the existing ordinary server middleware inside the concrete raw
//! router. No extra service erasure, clone Box, task, queue or IO is created.
use std::time::Duration;
/// SAME existing RecoverError<GrpcTimeout<S>>, in the original server order.
/// Neither this alias nor its generic S qualifies a native Source/profile.
pub type OrdinaryGrpcMiddleware<S> =
    crate::service::RecoverError<super::super::service::GrpcTimeout<S>>;
/// Apply the original ordinary gRPC timeout and recovery before delegating to
/// the generated Control/Bulk service. Native coherent routes stay separate.
pub fn ordinary_grpc_service<S>(
    service: S,
    timeout: Option<Duration>,
) -> OrdinaryGrpcMiddleware<S> {
    crate::service::RecoverError::new(super::super::service::GrpcTimeout::new(service, timeout))
}
