//! Maps the closed handoff vocabulary onto bounded analytics categories (PRD §13).

use crate::{
    domain::origin::Intent,
    ports::{OperationKey, OriginCategory},
};

/// Tag for the primary-slot dispatch fact derived from the send operation key.
pub const DISPATCH_PRIMARY: u8 = 0x81;
/// Tag for the secondary-slot dispatch fact derived from the send operation key.
pub const DISPATCH_SECONDARY: u8 = 0x82;
/// Tag for the cancellation fact derived from the origin key.
pub const CANCELLED: u8 = 0x84;
/// Tag for the restore fact derived from the verification operation key.
pub const RESTORED: u8 = 0x88;

/// Derive the idempotency key of a secondary fact committed by the same decision as
/// `base`. The tag namespace keeps each derived fact on its own key, so replaying the
/// decision re-records the same payload idempotently while two facts from one decision
/// (for example a provider failure immediately followed by a failover send) never
/// overwrite each other. Only byte zero is altered, so a derived key could collide with
/// an unrelated 32-byte operation or origin key only by an astronomically unlikely
/// (2^-248) coincidence in the untouched bytes.
#[must_use]
pub const fn derive_event_key(base: &OperationKey, tag: u8) -> OperationKey {
    let mut bytes = *base.as_bytes();
    bytes[0] ^= tag;
    OperationKey::new(bytes)
}

impl From<&Intent> for OriginCategory {
    fn from(intent: &Intent) -> Self {
        match intent {
            Intent::Account(_) => Self::AccountAccess,
            Intent::TryOn { .. } => Self::TryOn,
            Intent::SetAside(_) => Self::SetAside,
            Intent::PermanentPhoto(_) => Self::PermanentPhoto,
            Intent::Saved(_) => Self::Saved,
            Intent::Ring { .. } => Self::RingModel,
            Intent::Sample { .. } => Self::Sample,
            Intent::CreateProject => Self::CreateProject,
        }
    }
}
