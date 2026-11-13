//! Actual current-owned PING/PONG data. Persistent control nodes hold only its
//! affine pointer; selector bytes never become structural-base payload.
use bytes::native_funding::{AllocationRequest, Charge, Error, IpcCharge, IpcSubshare, RequestedLayout, Role, ScopeRef};
use std::{alloc::Layout, fmt, mem::ManuallyDrop};
/// One original-current-owned actual PING/PONG payload and its scope. This does
/// not select a current, grant credit, acknowledge admission or qualify Source.
pub struct NativePing {
    inner: Option<Box<PingCell>>,
}
struct PingCell {
    selector: [u8;8], ack: bool,
    fee: ManuallyDrop<Charge>, scope: ManuallyDrop<ScopeRef>,
}
pub(crate) fn requested_layouts() -> [RequestedLayout;1] { [RequestedLayout { role: Role::Backing, layout: Layout::new::<PingCell>() }] }
pub(crate) fn matches(actual: &[RequestedLayout]) -> bool {
    let expected = requested_layouts(); actual.len()==expected.len() && actual.iter().zip(expected).all(|(a,b)|a.role==b.role&&a.layout==b.layout)
}
impl NativePing {
    /// Construct only AFTER actual source lookup bound the unique genuine
    /// original/fulltuple/origin/lane/phase/deadline. Exact Cell +IPC8 is paid
    /// BEFORE Box or payload copy; scope/hash/zero never invents that binding.
    pub fn try_new(selector: &[u8;8], acknowledgement: bool, scope: &ScopeRef) -> Result<Self,Error> {
        if *selector==[0;8] {return Err(Error::InvalidRequest);}
        let actual=requested_layouts();let shares=[IpcSubshare{layout_index:0,bytes:8}];
        // SAFETY: this exact pinned PING/PONG constructor names its own source;
        // verified Scope/original/actualLayout/IPC remain independent checks.
        let fee=scope.reserve_source_request(unsafe{bytes::native_funding::SourceAllocationRequest::from_source(bytes::native_funding::SourceOperation::H2PingPayload,AllocationRequest{actual:&actual,ipc:IpcCharge::Subshares(&shares)})})?;
        Ok(Self{inner:Some(Box::new(PingCell{selector:*selector,ack:acknowledgement,fee:ManuallyDrop::new(fee),scope:ManuallyDrop::new(scope.clone())}))})
    }
    /// Borrow SAME bytes; no unscoped raw-payload ownership escape exists.
    pub fn selector(&self)->&[u8;8]{&self.inner.as_ref().expect("owned native PingCell").selector}
    /// Whether this SAME current-owned object is an ACK response.
    pub fn is_ack(&self)->bool{self.inner.as_ref().expect("owned native PingCell").ack}
    /// Convert an inbound request to its SAME-owned ACK without allocating,
    /// copying selector bytes, selecting a new current or returning original fee.
    pub fn into_ack(mut self)->Result<Self,Self>{
        if self.is_ack(){return Err(self);}
        self.inner.as_mut().expect("owned native PingCell").ack=true;Ok(self)
    }
    /// Borrow the same original source link for writer payment/ACK validation.
    pub fn physical_scope(&self)->&ScopeRef{&self.inner.as_ref().expect("owned native PingCell").scope}
}
impl Drop for NativePing {
    fn drop(&mut self){
        #[allow(clippy::boxed_local)]
        #[inline(never)]
        fn unbox(value:Box<PingCell>)->PingCell{*value}
        if let Some(inner)=self.inner.take(){let cell=unbox(inner);
            // Actual complete current IPC8 Cell Box physically freed before its
            // original fee's consuming Box and final canonical scope reference.
            drop(ManuallyDrop::into_inner(cell.fee));drop(ManuallyDrop::into_inner(cell.scope));}
    }
}
impl fmt::Debug for NativePing{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{f.debug_struct("NativePing").field("ack",&self.is_ack()).finish_non_exhaustive()}}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_current::stream_box_probe as probe;
    use bytes::native_funding::{AllocationOwner, AllocationScope};
    use std::sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}};
    #[derive(Default)]
    struct Original { live: AtomicUsize, calls: AtomicUsize, refuse: AtomicBool }
    struct Paid(Arc<Original>, usize);
    // SAFETY: finite exact-source fixture, never application currency/profile;
    // real System Cell deallocation precedes original credit and owner Box free.
    unsafe impl AllocationOwner for Paid {
        fn destroy(self:Box<Self>){
            #[allow(clippy::boxed_local)]
            #[inline(never)]
            fn unbox(owner:Box<Paid>)->Paid{*owner}
            let paid=unbox(self);assert!(probe::FREED.load(Ordering::SeqCst),"actual current Ping/Pong Box must free before credit");
            paid.0.live.fetch_sub(paid.1,Ordering::SeqCst);
        }
    }
    // SAFETY: isolated source-layout bank; strictactualprivateCell+IPC8 checks,
    // no account/base/Source/retirement token is minted by this fixture.
    unsafe impl AllocationScope for Original {
        // Finite source-only fixture: dispatch by the explicit pinned source
        // operation BEFORE its independently checked layouts/IPC. This grants
        // no application original, source/profile or generic payer authority.
        fn reserve_source_request(self:Arc<Self>,source:bytes::native_funding::SourceAllocationRequest<'_>)->Result<bytes::native_funding::Charge,bytes::native_funding::Error>{
            if !matches!(source.operation(),bytes::native_funding::SourceOperation::H2PingPayload){return Err(bytes::native_funding::Error::InvalidRequest);}
            self.reserve_request(source.request())
        }

        fn reserve(&self,_:&[RequestedLayout])->Result<Charge,Error>{Err(Error::ScopeMismatch)}
        fn reserve_request(self:Arc<Self>,request:AllocationRequest<'_>)->Result<Charge,Error>{
            self.calls.fetch_add(1,Ordering::SeqCst);
            if self.refuse.load(Ordering::SeqCst){return Err(Error::Refused);}
            if !matches(request.actual)||request.total_ipc_bytes()?!=8{return Err(Error::InvalidRequest);}
            let amount=request.actual[0].layout.size();self.live.fetch_add(amount,Ordering::SeqCst);
            probe::PAYMENTS.fetch_add(1,Ordering::SeqCst);
            // SAFETY: exact component original debit committed before Cell.
            Ok(unsafe{Charge::from_prepaid_owner(Box::new(Paid(self,amount)))})
        }
    }
    #[test]
    fn actual_current_ping_box_full8ipc_beforecopy_same_box_scope_for_ack_then_system_free_before_credit(){
        let _serial=probe::SERIAL.lock().unwrap();let original=Arc::new(Original::default());
        // SAFETY: finite same-source fixture, no application issuer/profile.
        let scope=unsafe{ScopeRef::from_prepaid_scope(original.clone())};probe::begin(requested_layouts()[0].layout);
        let ping=NativePing::try_new(&[1,2,3,4,5,6,7,8],false,&scope).unwrap();
        assert_eq!(probe::BEFORE_PAYMENT.load(Ordering::SeqCst),0);assert_eq!(probe::ALLOCS.load(Ordering::SeqCst),1);
        assert_eq!(ping.selector(),&[1,2,3,4,5,6,7,8]);assert!(!ping.is_ack());
        let ack=ping.into_ack().unwrap();assert!(ack.is_ack());assert!(ack.physical_scope().is_same_scope(&scope));
        assert_eq!(probe::ALLOCS.load(Ordering::SeqCst),1,"ACK retains same actual Box, no payload/current copy");
        assert_eq!(original.calls.load(Ordering::SeqCst),1);assert!(!probe::FREED.load(Ordering::SeqCst));
        let ack=ack.into_ack().unwrap_err();assert!(original.live.load(Ordering::SeqCst)>0,"replayed ACK conversion returns SAME owner");
        drop(ack);assert!(probe::FREED.load(Ordering::SeqCst));assert_eq!(original.live.load(Ordering::SeqCst),0);probe::end();
    }
    #[test]
    fn actual_ping_zero_and_refused_original_never_construct_cell_or_choose_fallback(){
        let _serial=probe::SERIAL.lock().unwrap();let original=Arc::new(Original::default());
        // SAFETY: finite source-layout test only, no Source/native permission.
        let scope=unsafe{ScopeRef::from_prepaid_scope(original.clone())};probe::begin(requested_layouts()[0].layout);
        assert!(matches!(NativePing::try_new(&[0;8],false,&scope),Err(Error::InvalidRequest)));
        assert_eq!(original.calls.load(Ordering::SeqCst),0);assert_eq!(probe::ALLOCS.load(Ordering::SeqCst),0);
        original.refuse.store(true,Ordering::SeqCst);
        assert!(matches!(NativePing::try_new(&[1;8],false,&scope),Err(Error::Refused)));
        assert_eq!(original.live.load(Ordering::SeqCst),0);assert_eq!(probe::ALLOCS.load(Ordering::SeqCst),0);probe::end();
    }
}

/// Temporary current-paid Host ACK staging on the same receiver. The actual
/// pending source scope is known before this Box or its eight-byte storage.
#[derive(Debug)]
pub(crate) struct NativePingStage(Option<Box<StageCell>>);
#[derive(Debug)]
struct StageCell {
    storage: crate::native_read::NativePingSelectorStorage,
    fee: ManuallyDrop<Charge>,
    scope: ManuallyDrop<ScopeRef>,
}
pub(crate) fn stage_requested_layouts()->[RequestedLayout;1]{
    [RequestedLayout{role:Role::Backing,layout:Layout::new::<StageCell>()}]
}
pub(crate) fn matches_stage(actual:&[RequestedLayout])->bool{
    let expected=stage_requested_layouts();actual.len()==1&&actual[0].role==expected[0].role&&actual[0].layout==expected[0].layout
}
impl NativePingStage {
    pub(crate) fn try_new(scope:&ScopeRef)->Result<Self,Error>{
        let actual=stage_requested_layouts();let ipc=[IpcSubshare{layout_index:0,bytes:8}];
        // SAFETY: this exact pinned PING/PONG constructor names its own source;
        // verified Scope/original/actualLayout/IPC remain independent checks.
        let fee=scope.reserve_source_request(unsafe{bytes::native_funding::SourceAllocationRequest::from_source(bytes::native_funding::SourceOperation::H2PingAckStage,AllocationRequest{actual:&actual,ipc:IpcCharge::Subshares(&ipc)})})?;
        Ok(Self(Some(Box::new(StageCell{storage:crate::native_read::NativePingSelectorStorage::new(),fee:ManuallyDrop::new(fee),scope:ManuallyDrop::new(scope.clone())}))))
    }
    pub(crate) fn storage(&self)->&crate::native_read::NativePingSelectorStorage{&self.0.as_ref().expect("actual ACK stage").storage}
    pub(crate) fn storage_mut(&mut self)->&mut crate::native_read::NativePingSelectorStorage{&mut self.0.as_mut().expect("actual ACK stage").storage}
    pub(crate) fn physical_scope(&self)->&ScopeRef{&self.0.as_ref().expect("actual ACK stage").scope}
}
impl Drop for NativePingStage{
    fn drop(&mut self){
        #[inline(never)]
        #[allow(clippy::boxed_local)]
        fn unbox(value:Box<StageCell>)->StageCell{*value}
        if let Some(cell)=self.0.take(){let cell=unbox(cell);drop(ManuallyDrop::into_inner(cell.fee));drop(ManuallyDrop::into_inner(cell.scope));}
    }
}
impl PartialEq for NativePing{
    fn eq(&self,other:&Self)->bool{self.selector()==other.selector()&&self.is_ack()==other.is_ack()&&self.physical_scope().is_same_scope(other.physical_scope())}
}
impl Eq for NativePing{}
