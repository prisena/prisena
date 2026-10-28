//! The consumer's funding as the builder sees it: one prior payment per
//! request, then the request itself, made at exactly the paid size.

use prisena_model::document::{DOCUMENT_PAGE_SCHEMA_V1, DocumentPageResultV1, Page};
use std::{alloc::Layout, fmt};

/// What one request buys, for a consumer that traces its constructors.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestKind {
    /// The fixed lease list and the first error's storage.
    Controls,
    /// A Vec at its typed Layout and fixed capacity.
    TypedVec,
    /// A copied String.
    Text,
    /// Formatter output written into an exact String.
    Format,
    /// A navigator's private request map.
    Map,
    /// The Document validator's scratch for one private request.
    Validation,
    /// A Box at its Layout.
    Box,
    /// The page result's schema version.
    Schema,
}

/// A consumer's original P, as the builder spends it.
pub trait Payer {
    /// One paid request, held until the page and every value in it drop.
    type Lease;
    /// The consumer's own failure. Its first cause is returned unchanged.
    type Error;

    /// Pay `bytes` for one request of `kind`, before it is made.
    fn reserve(&self, kind: RequestKind, bytes: usize) -> Result<Self::Lease, Self::Error>;

    /// Make one paid request. A consumer may bracket it to trace the
    /// allocation it makes against the bytes it paid.
    fn construct<T>(
        &self,
        kind: RequestKind,
        bytes: usize,
        make: impl FnOnce() -> Result<T, Self::Error>,
    ) -> Result<T, Self::Error> {
        let _ = (kind, bytes);
        make()
    }

    /// Whether the read may go on. A consumer that observes cancellation
    /// checks it here; the builder calls it before each step of every walk
    /// over the footer.
    fn checkpoint(&self) -> Result<(), Self::Error> {
        Ok(())
    }

    /// The failure for a request the builder refuses: a selector off the
    /// footer, a footer past the builder's bounds, a request past the model's.
    fn refused(&self, subject: &'static str) -> Self::Error;
}

/// A consumer's prior P admission for one page: the lease list, the first
/// error's storage, and `requests` requests of at most `largest` bytes each.
/// It is a ceiling to admit, never credit to spend: every request still pays
/// its own bytes before it is made.
pub fn upper_bytes<L>(requests: usize, largest: usize, error_bytes: usize) -> Option<usize> {
    Layout::array::<L>(requests)
        .ok()?
        .size()
        .checked_add(error_bytes)?
        .checked_add(requests.checked_mul(largest)?)
}

struct Count(usize);
impl fmt::Write for Count {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0 = self.0.checked_add(text.len()).ok_or(fmt::Error)?;
        Ok(())
    }
}

/// The bytes `args` formats to, counted without allocating.
pub(crate) fn formatted_len(args: fmt::Arguments<'_>) -> Option<usize> {
    let mut count = Count(0);
    fmt::write(&mut count, args).ok()?;
    Some(count.0)
}

/// Formatter output into a String that never grows past its capacity.
struct Fixed<'a>(&'a mut String);
impl fmt::Write for Fixed<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if text.len() > self.0.capacity() - self.0.len() {
            return Err(fmt::Error);
        }
        self.0.push_str(text);
        Ok(())
    }
}

/// Every allocation of one page, each paid from the consumer's P first.
///
/// The model is kept apart from the page it builds. It drops after the page
/// and every alias of its values, so each lease outlives what it paid for.
pub struct Model<'a, P: Payer> {
    payer: &'a P,
    // Fields drop in order: the leases before the controls that paid for
    // their list.
    leases: Vec<P::Lease>,
    limit: usize,
    largest: usize,
    validation: usize,
    _controls: P::Lease,
}

impl<'a, P: Payer> Model<'a, P> {
    /// Pay for the lease list of `requests` requests and the first error's
    /// `error_bytes`, then make that list. No later request may exceed
    /// `largest` bytes or overflow the list.
    pub fn new(
        payer: &'a P,
        requests: usize,
        largest: usize,
        error_bytes: usize,
    ) -> Result<Self, P::Error> {
        let list = Layout::array::<P::Lease>(requests)
            .map_err(|_| payer.refused("model-controls"))?
            .size();
        let controls = payer.reserve(
            RequestKind::Controls,
            list.checked_add(error_bytes)
                .ok_or_else(|| payer.refused("model-controls"))?,
        )?;
        let leases = payer.construct(RequestKind::Controls, list, || {
            let mut leases = Vec::new();
            leases
                .try_reserve_exact(requests)
                .map_err(|_| payer.refused("model-controls"))?;
            if size_of::<P::Lease>() != 0 && leases.capacity() != requests {
                return Err(payer.refused("model-controls"));
            }
            Ok(leases)
        })?;
        Ok(Self {
            payer,
            leases,
            limit: requests,
            largest,
            validation: 0,
            _controls: controls,
        })
    }

    pub fn payer(&self) -> &'a P {
        self.payer
    }

    /// The requests paid so far.
    pub fn requests(&self) -> usize {
        self.leases.len()
    }

    /// Pay `bytes` for one request of `kind`.
    pub fn pay(&mut self, kind: RequestKind, bytes: usize) -> Result<(), P::Error> {
        if self.leases.len() == self.limit || bytes > self.largest {
            return Err(self.payer.refused("model-request"));
        }
        let lease = self.payer.reserve(kind, bytes)?;
        // Within the fixed capacity: pushing allocates nothing.
        self.leases.push(lease);
        Ok(())
    }

    /// Make one request already paid with [`Model::pay`].
    pub fn construct<T>(
        &self,
        kind: RequestKind,
        bytes: usize,
        make: impl FnOnce() -> Result<T, P::Error>,
    ) -> Result<T, P::Error> {
        self.payer.construct(kind, bytes, make)
    }

    /// An exact copy of `text`.
    pub fn text(&mut self, text: &str) -> Result<String, P::Error> {
        self.pay(RequestKind::Text, text.len())?;
        let payer = self.payer;
        payer.construct(RequestKind::Text, text.len(), || {
            let mut out = String::new();
            out.try_reserve_exact(text.len())
                .map_err(|_| payer.refused("model-text"))?;
            if out.capacity() != text.len() {
                return Err(payer.refused("model-text"));
            }
            out.push_str(text);
            Ok(out)
        })
    }

    /// `args` written into a String of exactly its counted length.
    pub fn format(&mut self, args: fmt::Arguments<'_>) -> Result<String, P::Error> {
        let bytes = formatted_len(args).ok_or_else(|| self.payer.refused("model-format"))?;
        self.pay(RequestKind::Format, bytes)?;
        let payer = self.payer;
        payer.construct(RequestKind::Format, bytes, || {
            let mut out = String::new();
            out.try_reserve_exact(bytes)
                .map_err(|_| payer.refused("model-format"))?;
            if out.capacity() != bytes {
                return Err(payer.refused("model-format"));
            }
            fmt::write(&mut Fixed(&mut out), args).map_err(|_| payer.refused("model-format"))?;
            Ok(out)
        })
    }

    /// An empty Vec of exactly `capacity`, which the builder never grows.
    pub fn vec<T>(&mut self, capacity: usize) -> Result<Vec<T>, P::Error> {
        let bytes = Layout::array::<T>(capacity)
            .map_err(|_| self.payer.refused("model-vec"))?
            .size();
        self.pay(RequestKind::TypedVec, bytes)?;
        let payer = self.payer;
        payer.construct(RequestKind::TypedVec, bytes, || {
            let mut out = Vec::new();
            out.try_reserve_exact(capacity)
                .map_err(|_| payer.refused("model-vec"))?;
            if size_of::<T>() != 0 && out.capacity() != capacity {
                return Err(payer.refused("model-vec"));
            }
            Ok(out)
        })
    }

    /// `value` in a Box at its Layout.
    pub fn boxed<T>(&mut self, value: T) -> Result<Box<T>, P::Error> {
        let bytes = size_of::<T>();
        self.pay(RequestKind::Box, bytes)?;
        self.payer
            .construct(RequestKind::Box, bytes, || Ok(Box::new(value)))
    }

    /// Pay the scratch the Document validator spends on one private request.
    pub fn validation(&mut self, bytes: usize) -> Result<(), P::Error> {
        self.pay(RequestKind::Validation, bytes)?;
        self.validation = self
            .validation
            .checked_add(bytes)
            .ok_or_else(|| self.payer.refused("model-validation"))?;
        Ok(())
    }

    /// Validate the page result, within the scratch its requests paid.
    pub fn validate(&self, value: &DocumentPageResultV1) -> Result<(), P::Error> {
        let payer = self.payer;
        payer.construct(RequestKind::Validation, self.validation, || {
            value
                .validate()
                .map_err(|_| payer.refused("document-validation"))
        })
    }

    /// The page as a result, its schema version paid.
    pub fn envelope(&mut self, page: Page) -> Result<DocumentPageResultV1, P::Error> {
        let bytes = DOCUMENT_PAGE_SCHEMA_V1.len();
        self.pay(RequestKind::Schema, bytes)?;
        self.payer.construct(RequestKind::Schema, bytes, || {
            Ok(DocumentPageResultV1::new(page))
        })
    }
}
