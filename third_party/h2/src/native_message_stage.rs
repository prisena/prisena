//! Fixed pre-selector storage for the same existing raw Job stream. Syntax
//! and source quantities are not authority. Ordinary allocation and routing
//! are separate; callers prepay this complete controller before native use.
use bytes::native_funding::ScopeRef;
use std::alloc::Layout;

/// Selected at the actual two source call sites, never from a peer class bit.
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum NativeRawPrefixKind {
    /// Fixed source request framing: grpc5 and PRJREQ01 prefix256.
    Request,
    /// Fixed source response framing: grpc5 and PRJRAW01 prefix208.
    Response,
}
impl NativeRawPrefixKind {
    /// Existing private fixed request/response prefix extent.
    pub const fn prefix_bytes(self)->usize { match self { Self::Request=>256,Self::Response=>208 } }
}
/// No allocation-backed diagnostic on malformed or unqualified input.
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct NativeRawStageError;
/// A source resolver must independently validate the actual channel, full
/// original and one-use prefix. None/unknown is never ordinary fallback.
#[derive(Debug)]
pub enum NativeRawPrefixScope {
    /// Actual known record waits for its committed descriptor or the prior
    /// message's validation; no ordinary class, scope, body or money is issued.
    SourcePending,
    /// Independently registered ordinary request/event, with actual source proof.
    RegisteredOrdinary,
    /// SAME genuine original scope, retained across partial framing and EOF.
    Bound(ScopeRef),
    /// Known ended original. The prior fixed stage may boundedly drain it;
    /// no new backing, ACK, source account or renewed deadline may be created.
    Discard,
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(crate) enum Phase { Framing, Prefix, Body, Discard }
/// Complete fixed header/prefix and actual read position storage. This type
/// contains no Vec, map, queue, runtime hook or original back-reference. The
/// physical enclosing owner/constructor Work are paid independently by source.
#[derive(Debug)]
pub struct NativeRawMessageStage {
    kind:NativeRawPrefixKind,
    grpc:[u8;5], grpc_used:usize,
    prefix:[u8;256], prefix_used:usize,
    declared:usize, body_remaining:usize,
    phase:Phase,
    scope:Option<ScopeRef>,
    emit_prefix:bool,
}
impl NativeRawMessageStage {
    /// Source-only empty value. Caller pays the actual enclosing allocation
    /// before constructing it; this constructor gives no grant or loan.
    pub(crate) const fn new(kind:NativeRawPrefixKind)->Self {
        Self { kind,grpc:[0;5],grpc_used:0,prefix:[0;256],prefix_used:0,
            declared:0,body_remaining:0,phase:Phase::Framing,scope:None,emit_prefix:false }
    }
    /// Exact nongeneric complete controller Layout, not encoded-body pricing.
    pub fn requested_layout()->Layout { Layout::new::<Self>() }
    /// Fixed bytes retained before source selection. The actual frame9 stage
    /// is a separate original-paid source storage obligation.
    pub const fn fixed_ipc_bytes(kind:NativeRawPrefixKind)->usize { 5+kind.prefix_bytes() }
    pub(crate) fn phase(&self)->Phase{self.phase}
    pub(crate) fn kind(&self)->NativeRawPrefixKind{self.kind}
    pub(crate) fn is_empty(&self)->bool { self.phase==Phase::Framing&&self.grpc_used==0 }
    pub(crate) fn prefix_ready(&self)->bool { self.phase==Phase::Prefix&&self.prefix_used==self.kind.prefix_bytes() }
    pub(crate) fn framing_suffix(&mut self)->Result<&mut[u8],NativeRawStageError> {
        if self.phase!=Phase::Framing{return Err(NativeRawStageError);} Ok(&mut self.grpc[self.grpc_used..])
    }
    pub(crate) fn advance_framing(&mut self,n:usize)->Result<(),NativeRawStageError> {
        if self.phase!=Phase::Framing{return Err(NativeRawStageError);}
        let next=self.grpc_used.checked_add(n).filter(|n|*n<=5).ok_or(NativeRawStageError)?;
        self.grpc_used=next;
        if next==5 {
            if self.grpc[0]!=0 {return Err(NativeRawStageError);}
            let total=u32::from_be_bytes(self.grpc[1..5].try_into().map_err(|_|NativeRawStageError)?)as usize;
            let body=total.checked_sub(self.kind.prefix_bytes()).ok_or(NativeRawStageError)?;
            if body==0||body>65536{return Err(NativeRawStageError);}
            self.declared=total;self.body_remaining=body;self.phase=Phase::Prefix;
        }
        Ok(())
    }
    pub(crate) fn prefix_suffix(&mut self)->Result<&mut[u8],NativeRawStageError> {
        if self.phase!=Phase::Prefix{return Err(NativeRawStageError);}
        Ok(&mut self.prefix[self.prefix_used..self.kind.prefix_bytes()])
    }
    pub(crate) fn advance_prefix(&mut self,n:usize)->Result<(),NativeRawStageError> {
        if self.phase!=Phase::Prefix{return Err(NativeRawStageError);}
        self.prefix_used=self.prefix_used.checked_add(n).filter(|n|*n<=self.kind.prefix_bytes()).ok_or(NativeRawStageError)?;Ok(())
    }
    pub(crate) fn prefix(&self)->Result<&[u8],NativeRawStageError> {
        if self.prefix_used!=self.kind.prefix_bytes(){return Err(NativeRawStageError);}Ok(&self.prefix[..self.kind.prefix_bytes()])
    }
    pub(crate) fn body_bytes(&self)->Result<usize,NativeRawStageError> {
        if !self.prefix_ready(){return Err(NativeRawStageError);}Ok(self.body_remaining)
    }
    pub(crate) fn select(&mut self,selected:NativeRawPrefixScope)->Result<(),NativeRawStageError> {
        if !self.prefix_ready()||self.scope.is_some(){return Err(NativeRawStageError);}
        let expected_magic=match self.kind{NativeRawPrefixKind::Request=>b"PRJREQ01",NativeRawPrefixKind::Response=>b"PRJRAW01"};
        if &self.prefix[..8]!=expected_magic||self.prefix[8]!=1{return Err(NativeRawStageError);}
        match selected {
            NativeRawPrefixScope::SourcePending=>return Err(NativeRawStageError),
            NativeRawPrefixScope::RegisteredOrdinary=>self.phase=Phase::Body,
            NativeRawPrefixScope::Bound(scope)=>{self.scope=Some(scope);self.phase=Phase::Body;},
            NativeRawPrefixScope::Discard=>self.phase=Phase::Discard,
        }
        self.emit_prefix=true;Ok(())
    }
    pub(crate) fn selected_scope(&self)->Result<Option<&ScopeRef>,NativeRawStageError> {
        if self.phase!=Phase::Body{return Err(NativeRawStageError);}Ok(self.scope.as_ref())
    }
    pub(crate) fn remaining_body(&self)->Result<usize,NativeRawStageError> {
        if !matches!(self.phase,Phase::Body|Phase::Discard){return Err(NativeRawStageError);}Ok(self.body_remaining)
    }
    /// Copy only into a separately already original-paid exact fragment. Prefix
    /// may be delivered once; no backing allocation, growth or issuer happens.
    pub(crate) fn copy_prefix_to(&mut self,target:&mut[u8])->Result<usize,NativeRawStageError> {
        if self.phase!=Phase::Body||!self.emit_prefix{return Err(NativeRawStageError);}
        let n=5+self.kind.prefix_bytes();if target.len()<n{return Err(NativeRawStageError);}
        target[..5].copy_from_slice(&self.grpc);target[5..n].copy_from_slice(&self.prefix[..self.kind.prefix_bytes()]);
        self.emit_prefix=false;Ok(n)
    }
    pub(crate) fn fragment_prefix_bytes(&self)->Result<usize,NativeRawStageError> {
        if self.phase!=Phase::Body{return Err(NativeRawStageError);}Ok(if self.emit_prefix{5+self.kind.prefix_bytes()}else{0})
    }
    pub(crate) fn consume_body(&mut self,n:usize)->Result<(),NativeRawStageError> {
        if !matches!(self.phase,Phase::Body|Phase::Discard){return Err(NativeRawStageError);}
        self.body_remaining=self.body_remaining.checked_sub(n).ok_or(NativeRawStageError)?;Ok(())
    }
    pub(crate) fn discard_suffix(&mut self,n:usize)->Result<&mut[u8],NativeRawStageError>{
        if self.phase!=Phase::Discard||n>5{return Err(NativeRawStageError);}Ok(&mut self.grpc[..n])
    }
    pub(crate) fn discard_bytes(&self,n:usize)->Result<&[u8],NativeRawStageError>{
        if self.phase!=Phase::Discard||n>5{return Err(NativeRawStageError);}Ok(&self.grpc[..n])
    }
    /// Caller must first move the SAME original scope into the completed actual
    /// fragment owner. No current/registration sequence is cleared here.
    pub(crate) fn finish_message(&mut self)->Result<(),NativeRawStageError> {
        if !matches!(self.phase,Phase::Body|Phase::Discard)||self.body_remaining!=0||(self.phase==Phase::Body&&self.emit_prefix){return Err(NativeRawStageError);}
        self.grpc.fill(0);self.prefix.fill(0);self.grpc_used=0;self.prefix_used=0;self.declared=0;self.scope=None;self.emit_prefix=false;self.phase=Phase::Framing;Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_fixed_storage_retains_partial_positions_and_never_selects_early_or_renews_message(){
        let mut stage=NativeRawMessageStage::new(NativeRawPrefixKind::Request);
        assert!(stage.is_empty());assert!(stage.select(NativeRawPrefixScope::RegisteredOrdinary).is_err());
        let raw=(256u32+65536).to_be_bytes();stage.framing_suffix().unwrap()[..2].copy_from_slice(&[0,raw[0]]);stage.advance_framing(2).unwrap();
        assert!(stage.prefix().is_err());stage.framing_suffix().unwrap().copy_from_slice(&raw[1..]);stage.advance_framing(3).unwrap();
        stage.prefix_suffix().unwrap()[..7].copy_from_slice(b"PRJREQ0");stage.advance_prefix(7).unwrap();assert!(stage.select(NativeRawPrefixScope::RegisteredOrdinary).is_err());
        stage.prefix_suffix().unwrap().fill(9);stage.prefix_suffix().unwrap()[0]=b'1';stage.prefix_suffix().unwrap()[1]=1;stage.advance_prefix(249).unwrap();assert_eq!(stage.body_bytes(),Ok(65536));
        stage.select(NativeRawPrefixScope::RegisteredOrdinary).unwrap();assert!(stage.select(NativeRawPrefixScope::RegisteredOrdinary).is_err());assert!(stage.selected_scope().unwrap().is_none());
        let mut actual=[0;261];assert_eq!(stage.copy_prefix_to(&mut actual),Ok(261));assert!(stage.copy_prefix_to(&mut actual).is_err());
        assert_eq!(stage.fragment_prefix_bytes(),Ok(0));stage.consume_body(65535).unwrap();assert!(stage.finish_message().is_err());stage.consume_body(1).unwrap();stage.finish_message().unwrap();assert!(stage.is_empty());
    }
    #[test]
    fn source_fixed_response_and_bounded_known_discard_never_become_ordinary(){
        let mut stage=NativeRawMessageStage::new(NativeRawPrefixKind::Response);
        stage.framing_suffix().unwrap().copy_from_slice(&[0,0,0,0,209]);stage.advance_framing(5).unwrap();stage.prefix_suffix().unwrap().fill(1);stage.prefix_suffix().unwrap()[..8].copy_from_slice(b"PRJRAW01");stage.advance_prefix(208).unwrap();
        assert!(stage.selected_scope().is_err());stage.select(NativeRawPrefixScope::Discard).unwrap();assert_eq!(stage.phase(),Phase::Discard);assert!(stage.selected_scope().is_err());assert!(stage.copy_prefix_to(&mut[0;261]).is_err());stage.consume_body(1).unwrap();stage.finish_message().unwrap();assert!(stage.is_empty());
        for total in [0u32,208,208+65537] {let mut s=NativeRawMessageStage::new(NativeRawPrefixKind::Response);s.framing_suffix().unwrap()[1..].copy_from_slice(&total.to_be_bytes());assert!(s.advance_framing(5).is_err());}
    }
}
