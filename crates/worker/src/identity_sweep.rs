//! Invoke the identity application service on one bounded page per tick.

use std::num::NonZeroU32;

use identity::application::finalise_deletion::FinaliseDeletion;
use kernel::error::DomainError;

pub struct IdentitySweep<'a> {
    service: FinaliseDeletion<'a>,
    page_size: NonZeroU32,
}

impl<'a> IdentitySweep<'a> {
    #[must_use]
    pub const fn new(service: FinaliseDeletion<'a>, page_size: NonZeroU32) -> Self {
        Self { service, page_size }
    }

    /// Processes at most one page, checking for shutdown between requests.
    ///
    /// # Errors
    /// Propagates a failed scan or finalisation. The next iteration rereads committed state.
    pub async fn run_once(&self, mut stopping: impl FnMut() -> bool) -> Result<usize, DomainError> {
        let mut erased = 0;
        if stopping() {
            return Ok(erased);
        }
        for candidate in self.service.scan(None, self.page_size).await? {
            if stopping() {
                break;
            }
            erased += usize::from(self.service.finalise(candidate).await?);
        }
        Ok(erased)
    }
}
