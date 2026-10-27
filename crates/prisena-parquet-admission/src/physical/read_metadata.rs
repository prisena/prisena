//! Prior-paid Arrow reader metadata from the SAME already checked footer.
//!
//! No source bytes, metadata loader, data reader or fallback is exposed. Arrow
//! schema/Field aliases cannot carry arbitrary leases: a closed consumer must
//! keep this owning view until every raw metadata/schema/Field alias has died.
use std::sync::Arc;

use parquet::arrow::arrow_reader::{ArrowReaderMetadata, ArrowReaderOptions};
use parquet::file::metadata::ParquetMetaData;

use super::cursor;
use super::prepared::PreparedView;
use super::{PhysicalControl, PhysicalError, schema_only};

type Result<T, E> = std::result::Result<T, PhysicalError<E>>;
struct Owner<P, O> {
    // The constructed schema/root-field tree drops before original preparation
    // and the new reservation. The metadata's Arc aliases the admitted footer.
    metadata: ArrowReaderMetadata,
    _source: O,
    _permit: P,
}
/// Metadata-only owning view for one source-audited closed consumer. Cloning
/// shares the SAME preparation/reservation; it grants no rows or source access.
///
/// A cloned raw ArrowReaderMetadata/SchemaRef/FieldRef is not automatically
/// funded. Keep an owning view alive through its actual last alias, including
/// after producer/source quiescence. Do not publish these naked file schemas.
pub struct PhysicalReadMetadata<P, O> {
    owner: Arc<Owner<P, O>>,
}
impl<P, O> Clone for PhysicalReadMetadata<P, O> {
    fn clone(&self) -> Self {
        Self {
            owner: self.owner.clone(),
        }
    }
}
impl<P, O> PhysicalReadMetadata<P, O> {
    /// Borrow only; cloning nested raw aliases does not transfer this lease.
    pub fn metadata(&self) -> &ArrowReaderMetadata {
        &self.owner.metadata
    }
}
fn add<E>(a: u64, b: u64) -> Result<u64, E> {
    a.checked_add(b)
        .ok_or(PhysicalError::Limit("read-metadata storage"))
}
pub(super) fn quote<P, O, C: PhysicalControl>(
    view: &PreparedView<'_>,
    control: &mut C,
) -> Result<u64, C::Error> {
    // SAME allocation-free flat-owned/ARROW:schema/profile admission and SAME
    // actual schema construction. No descriptor clone or old Owner allowance.
    let construction = schema_only::quote_flat_construction(view, control)?;
    let bytes = add(
        add(construction, schema_only::root_field_owner_bytes()?)?,
        cursor::arc_bytes::<Owner<P, O>, C::Error>()?,
    )?;
    if add(view.metadata_allowance, bytes)? > view.limits.max_working_bytes {
        return Err(PhysicalError::Limit("read-metadata joint working bytes"));
    }
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    Ok(bytes)
}
pub(super) fn prepare<C: PhysicalControl, O>(
    view: PreparedView<'_>,
    metadata: Arc<ParquetMetaData>,
    source: O,
    control: &mut C,
) -> Result<PhysicalReadMetadata<C::Permit, O>, C::Error> {
    if !std::ptr::eq(view.metadata, metadata.as_ref()) {
        return Err(PhysicalError::Invalid("read-metadata prepared identity"));
    }
    let bytes = quote::<C::Permit, O, C>(&view, control)?;
    let permit = control.reserve(bytes).map_err(PhysicalError::Interrupted)?;
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    // try_new ONLY converts the existing metadata. It does not parse a footer,
    // load PageIndex, read a source or accept a supplied/embedded Arrow schema.
    let metadata = ArrowReaderMetadata::try_new(
        metadata,
        ArrowReaderOptions::new().with_skip_arrow_metadata(true),
    )
    .map_err(|_| PhysicalError::Invalid("read-metadata admitted constructor"))?;
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    let owner = Arc::new(Owner {
        metadata,
        _source: source,
        _permit: permit,
    });
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    Ok(PhysicalReadMetadata { owner })
}
