//! Source-private actual existing transport affinity, not a generation minter.
//! This proves only local object identity. Actual inherited IO, validated lane
//! binding, full epoch and trusted peer PID must be joined by the real caller.
use std::{fmt,sync::Arc};
pub(crate) trait SourceOrigin: Send + Sync + 'static {}
/// Clone of the ACTUAL existing h2 Streams inner Arc, not a new carrier Arc.
/// No pointer/Weak/raw Arc or arbitrary-number constructor is exposed.
#[derive(Clone)]
pub struct NativeConnectionOrigin { source:Arc<dyn SourceOrigin> }
impl NativeConnectionOrigin {
    pub(crate) fn from_existing<T:SourceOrigin>(source:Arc<T>)->Self {Self{source}}
    /// Same actual source object, even if wire epochs/IDs happen to be equal.
    /// This alone grants no base debit, Ready, Source/profile or native authority.
    pub fn is_same_connection(&self,other:&Self)->bool {Arc::ptr_eq(&self.source,&other.source)}
}
impl fmt::Debug for NativeConnectionOrigin {
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result {f.debug_struct("NativeConnectionOrigin").finish_non_exhaustive()}
}
