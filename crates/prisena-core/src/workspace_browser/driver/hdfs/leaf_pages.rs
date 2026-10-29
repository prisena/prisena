//! Adapter over the unchanged leaf pages; also compiled by the synthetic leaf fixture.
use prisena_hdfs_nn::{Funding, ListingBatch, ListingEntry, ListingPages, ServerCursor};

/// Admitted leaf batch, not a second NameNode decoder. Implementations must
/// retain the original Directory/Listing/Cursor payments through all pages.
pub(crate) trait Listing: Send {
    type Cursor: Send;
    fn entries(&self) -> &[ListingEntry];
    fn total_entries(&self) -> usize;
    fn remaining(&self) -> u32;
    fn next_page(&mut self) -> bool;
    fn take_server_cursor(&mut self) -> Option<Self::Cursor>;
}

pub(crate) struct LeafListing<P> {
    pages: ListingPages<P>,
    count: usize,
}

impl<P> LeafListing<P> {
    pub fn from_batch<F: Funding<Permit = P>>(
        batch: ListingBatch<P>,
        funding: &F,
    ) -> prisena_hdfs_nn::Result<Self> {
        let count = batch.entry_count();
        Ok(Self {
            pages: batch.into_pages(funding)?,
            count,
        })
    }
}

impl<P: Send + Sync> Listing for LeafListing<P> {
    type Cursor = ServerCursor<P>;
    fn entries(&self) -> &[ListingEntry] {
        self.pages.page.entries()
    }
    fn total_entries(&self) -> usize {
        self.count
    }
    fn remaining(&self) -> u32 {
        self.pages.page.server_remaining_entries()
    }
    fn next_page(&mut self) -> bool {
        let Some(cursor) = self.pages.next_page.take() else {
            return false;
        };
        let (page, next) = cursor.next_page();
        self.pages.page = page;
        self.pages.next_page = next;
        true
    }
    fn take_server_cursor(&mut self) -> Option<Self::Cursor> {
        self.pages.next_server.take()
    }
}
