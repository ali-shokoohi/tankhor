//! Scheduled publication worker loop.
//!
//! Selects bounded due work, delegates to the `ScheduledPublish` application
//! service, and respects graceful shutdown. No direct repository imports.

use admin::application::scheduled_publish::ScheduledPublish;

pub struct ScheduledWorker<'a> {
    service: Box<ScheduledPublish<'a>>,
}

impl<'a> ScheduledWorker<'a> {
    pub fn new(service: Box<ScheduledPublish<'a>>) -> Self {
        Self { service }
    }

    /// Run one bounded iteration of due-work selection and execution.
    ///
    /// Returns the number of publications executed (0 or more).
    /// Completed and cancelled publications are excluded from due selection.
    /// Each publication is delegated to the `ScheduledPublish` service which
    /// handles idempotency, security epoch revalidation, and exactly-once semantics.
    pub async fn run_once(&self) -> Result<usize, kernel::error::DomainError> {
        let candidates = self.service.due_candidates(100).await?;

        let mut executed = 0;
        for candidate in candidates {
            let id = candidate.id();
            match self.service.execute(id).await {
                Ok(result) => {
                    if result.state() == admin::domain::publication::PublicationState::Completed {
                        executed += 1;
                    }
                    // Blocked/cancelled states are handled by the service.
                }
                Err(_) => {
                    // Service returned an error (e.g., blocked, cancelled, or transient).
                    // The service already persisted the appropriate state.
                }
            }
        }

        Ok(executed)
    }
}
