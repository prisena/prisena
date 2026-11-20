//! A bounded borrowed decoder for an admitted GetLocatedFileInfo reply.

#![forbid(unsafe_code)]

mod wire;

pub use wire::{
    BlockAccessView, BlockContentView, BlockShapeSlot, BlockTokenView, ClosedFileShape,
    FileContentView, LocatedFileShape, MAX_NN_LOGICAL_BYTES, ReplicaView, ShapeError,
    ShapeErrorKind, ShapeScratchRequirements, WireCheckedResponse, WireError, WireErrorKind,
    WireStats, closed_shape_scratch, observe_closed_file, preflight_located_file_body,
};
