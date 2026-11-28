//! Canonical on-disk encoding shared by OTP intake, challenges and pending proofs.
use admin::domain::{admin_state::EnrollmentPurpose, auth_state::AuthPurpose};
use kernel::error::{DomainError, ErrorCode};
use uuid::Uuid;

pub(crate) fn purpose_text(purpose: AuthPurpose) -> String {
    match purpose {
        AuthPurpose::SignIn => "sign_in".into(),
        AuthPurpose::Enrollment(EnrollmentPurpose::Addition) => "addition".into(),
        AuthPurpose::Enrollment(EnrollmentPurpose::Recovery) => "recovery".into(),
        AuthPurpose::Maintenance(id) => {
            format!("maintenance:{}", Uuid::from_bytes(id).simple())
        }
    }
}

pub(crate) fn parse_purpose(value: &str) -> Result<AuthPurpose, DomainError> {
    match value {
        "sign_in" => Ok(AuthPurpose::SignIn),
        "addition" => Ok(AuthPurpose::Enrollment(EnrollmentPurpose::Addition)),
        "recovery" => Ok(AuthPurpose::Enrollment(EnrollmentPurpose::Recovery)),
        _ => value
            .strip_prefix("maintenance:")
            .filter(|hex| {
                hex.len() == 32
                    && hex
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
            .and_then(|hex| Uuid::parse_str(hex).ok())
            .map(|id| AuthPurpose::Maintenance(id.into_bytes()))
            .ok_or_else(|| DomainError::validation(ErrorCode::InvalidValue)),
    }
}
