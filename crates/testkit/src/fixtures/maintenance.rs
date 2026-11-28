//! Independent runtime-role observations for restore and enrollment integration tests.
use super::database::{FixtureDatabase, FixtureDatabaseError};
use admin::ports::admin_repository::RestoreClaim;
use kernel::ids::CredentialId;
use sqlx::{Connection, PgConnection};
use uuid::Uuid;

/// One consistent, independently read enrollment checkpoint.
#[derive(Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct EnrollmentCounts {
    pub dispositions: i64,
    pub issued_grants: i64,
    pub spent_grants: i64,
    pub credentials: i64,
    pub matching_live_credentials: i64,
    pub completion_events: i64,
    pub full_sessions: i64,
    pub deactivated_targets: i64,
    pub live_proofs: i64,
    pub grant_events: i64,
}

impl FixtureDatabase {
    async fn fresh_reader(&self) -> Result<PgConnection, FixtureDatabaseError> {
        PgConnection::connect_with(&self.runtime_options())
            .await
            .map_err(|_| FixtureDatabaseError::ConnectionFailed)
    }

    /// Counts the consumed OTPs for precisely this target and approval.
    ///
    /// # Errors
    /// Returns an error if the restricted fixture read fails.
    pub async fn consumed_maintenance_otps(
        &self,
        claim: &RestoreClaim,
    ) -> Result<i64, FixtureDatabaseError> {
        let mut read = self.fresh_reader().await?;
        let count = sqlx::query_scalar("SELECT count(*) FROM admin_otp_challenges WHERE admin_id=$1 AND purpose=$2 AND consumed_at IS NOT NULL")
            .bind(claim.target.as_uuid())
            .bind(format!("maintenance:{}", Uuid::from_bytes(claim.approval).simple()))
            .fetch_one(&mut read)
            .await
            .map_err(|_| FixtureDatabaseError::ConnectionFailed)?;
        read.close()
            .await
            .map_err(|_| FixtureDatabaseError::ConnectionFailed)?;
        Ok(count)
    }

    /// Reads all ten enrollment invariants in a single statement on a fresh restricted connection.
    ///
    /// # Errors
    /// Returns an error if the restricted fixture read fails.
    pub async fn maintenance_enrollment_counts(
        &self,
        claim: &RestoreClaim,
        factor: &str,
    ) -> Result<EnrollmentCounts, FixtureDatabaseError> {
        let mut read = self.fresh_reader().await?;
        let counts = sqlx::query_as("SELECT (SELECT count(*) FROM restore_apply_dispositions WHERE target_id=$1 AND approval_id=$2) AS dispositions,
                (SELECT count(*) FROM restore_enrollment_grants WHERE target_id=$1 AND approval_id=$2 AND issuance_epoch=7) AS issued_grants,
                (SELECT count(*) FROM restore_enrollment_grants WHERE consumed_at IS NOT NULL) AS spent_grants,
                (SELECT count(*) FROM admin_credentials) AS credentials,
                (SELECT count(*) FROM admin_credentials WHERE admin_id=$1 AND security_epoch=7 AND kind=$3 AND revoked_at IS NULL) AS matching_live_credentials,
                (SELECT count(*) FROM audit_log WHERE action='maintenance_enrollment_completed') AS completion_events,
                (SELECT count(*) FROM admin_sessions) AS full_sessions,
                (SELECT count(*) FROM admins WHERE id=$1 AND eligibility='deactivated' AND security_epoch=7 AND enrollment_purpose IS NULL) AS deactivated_targets,
                (SELECT count(*) FROM admin_session_states WHERE consumed_at IS NULL AND superseded_at IS NULL AND revoked_at IS NULL) AS live_proofs,
                (SELECT count(*) FROM audit_log WHERE action='restore_enrollment_granted') AS grant_events")
            .bind(claim.target.as_uuid())
            .bind(Uuid::from_bytes(claim.approval))
            .bind(factor)
            .fetch_one(&mut read)
            .await
            .map_err(|_| FixtureDatabaseError::ConnectionFailed)?;
        read.close()
            .await
            .map_err(|_| FixtureDatabaseError::ConnectionFailed)?;
        Ok(counts)
    }

    /// Reads the credential's stored TOTP replay watermark as the runtime role.
    ///
    /// # Errors
    /// Returns an error if the read or conversion fails.
    pub async fn last_totp_step(
        &self,
        id: CredentialId,
    ) -> Result<Option<u64>, FixtureDatabaseError> {
        let mut read = self.fresh_reader().await?;
        let step: Option<String> =
            sqlx::query_scalar("SELECT last_totp_step::text FROM admin_credentials WHERE id = $1")
                .bind(id.as_uuid())
                .fetch_one(&mut read)
                .await
                .map_err(|_| FixtureDatabaseError::ConnectionFailed)?;
        read.close()
            .await
            .map_err(|_| FixtureDatabaseError::ConnectionFailed)?;
        step.map(|v| {
            v.parse()
                .map_err(|_| FixtureDatabaseError::ConnectionFailed)
        })
        .transpose()
    }

    /// Makes audit inserts fail in this isolated database until the trigger is removed.
    ///
    /// # Errors
    /// Returns an error if the fixture owner cannot install the trigger.
    pub async fn install_audit_rejection(&self) -> Result<(), FixtureDatabaseError> {
        sqlx::raw_sql(
            "CREATE OR REPLACE FUNCTION reject_access_audit()
             RETURNS TRIGGER LANGUAGE plpgsql SECURITY DEFINER AS $$
             BEGIN
                 RAISE EXCEPTION 'injected audit dependency failure';
             END;
             $$;
             CREATE TRIGGER reject_access_audit BEFORE INSERT ON audit_log
             FOR EACH ROW EXECUTE FUNCTION reject_access_audit();",
        )
        .execute(self.admin_pool())
        .await
        .map_err(|_| FixtureDatabaseError::ConnectionFailed)?;
        Ok(())
    }

    /// Restores normal audit insertion after a rollback checkpoint.
    ///
    /// # Errors
    /// Returns an error if the fixture owner cannot remove the trigger.
    pub async fn remove_audit_rejection(&self) -> Result<(), FixtureDatabaseError> {
        sqlx::raw_sql("DROP TRIGGER IF EXISTS reject_access_audit ON audit_log")
            .execute(self.admin_pool())
            .await
            .map_err(|_| FixtureDatabaseError::ConnectionFailed)?;
        Ok(())
    }
}
