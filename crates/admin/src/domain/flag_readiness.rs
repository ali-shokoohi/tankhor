//! Pure flag capability readiness; absence of evidence always blocks enablement.

use crate::domain::{
    change_preview::{EffectRule, ImpactProvenance, PreviewReport},
    change_revision::{ChangeDraft, ChangeSubject, ChangeValue},
    flag::{FlagKey, launch_flags},
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{AdminId, PreviewId, RevisionId, VersionId},
};
use std::collections::BTreeMap;
#[cfg(any(test, feature = "mocks"))]
use std::sync::{Arc, Mutex, PoisonError};
use time::OffsetDateTime;

pub const READINESS_POLICY: &str = "flag-capability-readiness/v1";
pub const REGISTERED_SOURCE: &str = "registered-capability-evidence";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadinessStatus {
    NotDelivered,
    Unknown,
    Failed,
    Ready,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enablement {
    Blocked,
    Permitted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapabilityEvidence {
    delivered: bool,
    conformance_passed: Option<bool>,
}

impl CapabilityEvidence {
    #[must_use]
    pub const fn new(delivered: bool, conformance_passed: Option<bool>) -> Self {
        Self {
            delivered,
            conformance_passed,
        }
    }

    #[must_use]
    pub const fn status(self) -> ReadinessStatus {
        if self.delivered {
            match self.conformance_passed {
                None => ReadinessStatus::Unknown,
                Some(false) => ReadinessStatus::Failed,
                Some(true) => ReadinessStatus::Ready,
            }
        } else {
            ReadinessStatus::NotDelivered
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityReadiness {
    flag: FlagKey,
    revision: RevisionId,
    baseline: VersionId,
    provenance: ImpactProvenance,
    status: ReadinessStatus,
}

impl CapabilityReadiness {
    #[must_use]
    pub fn not_delivered(
        flag: FlagKey,
        revision: RevisionId,
        baseline: VersionId,
        provenance: ImpactProvenance,
    ) -> Self {
        Self::evaluate(
            flag,
            revision,
            baseline,
            provenance,
            CapabilityEvidence::new(false, None),
        )
    }

    #[must_use]
    pub fn evaluate(
        flag: FlagKey,
        revision: RevisionId,
        baseline: VersionId,
        provenance: ImpactProvenance,
        evidence: CapabilityEvidence,
    ) -> Self {
        let status = evidence.status();
        Self {
            flag,
            revision,
            baseline,
            provenance,
            status,
        }
    }

    #[must_use]
    pub const fn status(&self) -> ReadinessStatus {
        self.status
    }

    #[must_use]
    pub const fn enablement(&self) -> Enablement {
        match self.status {
            ReadinessStatus::Ready => Enablement::Permitted,
            _ => Enablement::Blocked,
        }
    }

    #[must_use]
    pub const fn flag(&self) -> FlagKey {
        self.flag
    }

    #[must_use]
    pub const fn revision(&self) -> RevisionId {
        self.revision
    }

    #[must_use]
    pub const fn baseline(&self) -> VersionId {
        self.baseline
    }

    #[must_use]
    pub const fn provenance(&self) -> &ImpactProvenance {
        &self.provenance
    }
}

/// Trusted evidence for one capability together with the provenance source that produced it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapabilityObservation {
    evidence: CapabilityEvidence,
    source: &'static str,
}

impl CapabilityObservation {
    const NOT_DELIVERED: Self = Self {
        evidence: CapabilityEvidence::new(false, None),
        source: REGISTERED_SOURCE,
    };

    #[must_use]
    pub const fn evidence(self) -> CapabilityEvidence {
        self.evidence
    }

    #[must_use]
    pub const fn source(self) -> &'static str {
        self.source
    }
}

/// Evidence for every launch flag read once, outside any write transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilitySnapshot {
    observations: BTreeMap<FlagKey, CapabilityObservation>,
}

impl CapabilitySnapshot {
    /// Missing evidence is treated as not delivered.
    #[must_use]
    pub fn observation(&self, flag: FlagKey) -> CapabilityObservation {
        self.observations
            .get(&flag)
            .copied()
            .unwrap_or(CapabilityObservation::NOT_DELIVERED)
    }

    /// Assesses the draft's exact revision and baseline against this snapshot.
    ///
    /// # Errors
    /// Rejects drafts without a current revision or with invalid effect rules.
    pub fn assess(
        &self,
        draft: &ChangeDraft,
        flag: FlagKey,
        now: OffsetDateTime,
    ) -> Result<(CapabilityReadiness, ImpactProvenance, EffectRule), DomainError> {
        let observation = self.observation(flag);
        let provenance = ImpactProvenance::new(READINESS_POLICY, observation.source(), now)?;
        let readiness = CapabilityReadiness::evaluate(
            flag,
            draft
                .head()
                .ok_or_else(|| DomainError::validation(ErrorCode::InvalidValue))?,
            draft.baseline_version(),
            provenance.clone(),
            observation.evidence(),
        );
        let rule = match readiness.status() {
            ReadinessStatus::NotDelivered => "capability-not-delivered/enablement-blocked",
            ReadinessStatus::Unknown => "capability-unknown/enablement-blocked",
            ReadinessStatus::Failed => "capability-failed/enablement-blocked",
            ReadinessStatus::Ready => "capability-ready/enablement-permitted",
        };
        Ok((readiness, provenance, EffectRule::new(rule)?))
    }

    /// Report that must be treated as current: freshly assessed for a flag enablement,
    /// otherwise the stored `reviewed` report.
    ///
    /// # Errors
    /// Rejects drafts without a current revision.
    pub fn current_report(
        &self,
        draft: &ChangeDraft,
        reviewed: &PreviewReport,
        now: OffsetDateTime,
    ) -> Result<PreviewReport, DomainError> {
        match (
            draft.subject(),
            draft
                .current()
                .map(super::change_revision::ChangeRevision::value),
        ) {
            (ChangeSubject::Flag(flag), Some(ChangeValue::Boolean(true))) => {
                self.fresh_report(reviewed.id(), draft, flag, reviewed.reviewed_by(), now)
            }
            _ => Ok(reviewed.clone()),
        }
    }

    /// Builds the report that fresh evidence would produce for this exact draft.
    ///
    /// # Errors
    /// Rejects drafts without a current revision.
    pub fn fresh_report(
        &self,
        id: PreviewId,
        draft: &ChangeDraft,
        flag: FlagKey,
        reviewed_by: AdminId,
        now: OffsetDateTime,
    ) -> Result<PreviewReport, DomainError> {
        let (readiness, provenance, rule) = self.assess(draft, flag, now)?;
        PreviewReport::new_with_readiness(
            id,
            draft,
            reviewed_by,
            provenance,
            rule,
            vec![],
            Some(readiness.status()),
        )
    }
}

#[derive(Debug)]
enum SourceState {
    Registered,
    #[cfg(any(test, feature = "mocks"))]
    Controlled(Arc<Mutex<BTreeMap<FlagKey, CapabilityObservation>>>),
}

/// Service-owned trusted readiness evidence. Production uses the code-owned registry, which
/// marks all six launch capabilities not delivered; there is no runtime way to change it.
#[derive(Debug)]
pub struct CapabilityEvidenceSource {
    state: SourceState,
}

static REGISTERED: CapabilityEvidenceSource = CapabilityEvidenceSource {
    state: SourceState::Registered,
};

impl CapabilityEvidenceSource {
    #[must_use]
    pub fn registered() -> &'static Self {
        &REGISTERED
    }

    #[must_use]
    pub fn snapshot(&self) -> CapabilitySnapshot {
        let observations = match &self.state {
            SourceState::Registered => launch_flags()
                .into_iter()
                .map(|flag| (flag.key(), CapabilityObservation::NOT_DELIVERED))
                .collect(),
            #[cfg(any(test, feature = "mocks"))]
            SourceState::Controlled(shared) => shared
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
        };
        CapabilitySnapshot { observations }
    }
}

/// Test-only controller for typed evidence transitions between service invocations.
#[cfg(any(test, feature = "mocks"))]
#[derive(Debug, Clone)]
pub struct ControlledCapabilityEvidence {
    shared: Arc<Mutex<BTreeMap<FlagKey, CapabilityObservation>>>,
}

#[cfg(any(test, feature = "mocks"))]
impl Default for ControlledCapabilityEvidence {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(any(test, feature = "mocks"))]
impl ControlledCapabilityEvidence {
    /// Starts with every launch capability not delivered, like the production registry.
    #[must_use]
    pub fn new() -> Self {
        let observations = launch_flags()
            .into_iter()
            .map(|flag| (flag.key(), CapabilityObservation::NOT_DELIVERED))
            .collect();
        Self {
            shared: Arc::new(Mutex::new(observations)),
        }
    }

    pub fn set(&self, flag: FlagKey, evidence: CapabilityEvidence) {
        self.set_with_source(flag, evidence, REGISTERED_SOURCE);
    }

    pub fn set_with_source(
        &self,
        flag: FlagKey,
        evidence: CapabilityEvidence,
        source: &'static str,
    ) {
        self.shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(flag, CapabilityObservation { evidence, source });
    }

    #[must_use]
    pub fn source(&self) -> CapabilityEvidenceSource {
        CapabilityEvidenceSource {
            state: SourceState::Controlled(Arc::clone(&self.shared)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{change_preview::ImpactProvenance, flag::launch_flags};
    use kernel::ids::{RevisionId, VersionId};
    use std::str::FromStr;
    use time::{Duration, OffsetDateTime};

    fn id<T: FromStr>(value: &str) -> T {
        value.parse().ok().unwrap()
    }

    #[test]
    fn flag_enablement_requires_delivered_passing_evidence() {
        let revision = id::<RevisionId>("018f2f7c-8a3c-7000-9000-0000000000a1");
        let baseline = id::<VersionId>("018f2f7c-8a3c-7000-9000-0000000000a2");
        let provenance = ImpactProvenance::new(
            "flag-capability-readiness/v1",
            "registered-capability-evidence",
            OffsetDateTime::UNIX_EPOCH + Duration::days(20_000),
        )
        .unwrap();
        for flag in launch_flags() {
            let readiness = CapabilityReadiness::not_delivered(
                flag.key(),
                revision,
                baseline,
                provenance.clone(),
            );
            assert_eq!(readiness.status(), ReadinessStatus::NotDelivered);
            assert_eq!(readiness.enablement(), Enablement::Blocked);
            assert_eq!(readiness.provenance(), &provenance);
        }

        let cases = [
            (
                CapabilityEvidence::new(false, None),
                ReadinessStatus::NotDelivered,
            ),
            (
                CapabilityEvidence::new(true, None),
                ReadinessStatus::Unknown,
            ),
            (
                CapabilityEvidence::new(true, Some(false)),
                ReadinessStatus::Failed,
            ),
            (
                CapabilityEvidence::new(true, Some(true)),
                ReadinessStatus::Ready,
            ),
        ];
        for (evidence, expected) in cases {
            let readiness = CapabilityReadiness::evaluate(
                launch_flags()[0].key(),
                revision,
                baseline,
                provenance.clone(),
                evidence,
            );
            assert_eq!(readiness.status(), expected);
            assert_eq!(
                readiness.enablement() == Enablement::Permitted,
                expected == ReadinessStatus::Ready
            );
            assert_eq!(readiness.revision(), revision);
            assert_eq!(readiness.baseline(), baseline);
        }
    }

    #[test]
    fn registered_source_marks_every_launch_flag_not_delivered_and_controlled_evidence_transitions()
    {
        let registered = CapabilityEvidenceSource::registered().snapshot();
        let controlled = ControlledCapabilityEvidence::new();
        let source = controlled.source();
        for flag in launch_flags() {
            let observation = registered.observation(flag.key());
            assert_eq!(observation.evidence(), CapabilityEvidence::new(false, None));
            assert_eq!(observation.source(), REGISTERED_SOURCE);
            assert_eq!(source.snapshot().observation(flag.key()), observation);
        }
        let key = launch_flags()[0].key();
        controlled.set(key, CapabilityEvidence::new(true, Some(true)));
        assert_eq!(
            source.snapshot().observation(key).evidence(),
            CapabilityEvidence::new(true, Some(true))
        );
        assert_eq!(
            CapabilityEvidenceSource::registered()
                .snapshot()
                .observation(key)
                .evidence(),
            CapabilityEvidence::new(false, None)
        );
        controlled.set_with_source(key, CapabilityEvidence::new(true, Some(true)), "rotated");
        assert_eq!(source.snapshot().observation(key).source(), "rotated");
    }
}
