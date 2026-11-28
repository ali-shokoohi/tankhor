//! FR-001, FR-002: issue browser-bound form presentation without granting access.
use crate::{
    domain::{auth_state::BindingDigest, secrets::SecretBytes},
    ports::admin_authenticator::{AdminAuthenticator, TokenPurpose},
};
use kernel::error::DomainError;

/// Opaque form capabilities; neither value is a primary proof or admin session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessForm {
    pub csrf: SecretBytes,
    pub browser: BindingDigest,
}

pub struct PrepareAccessForm<'a> {
    pub authenticator: &'a dyn AdminAuthenticator,
}

impl PrepareAccessForm<'_> {
    /// Derive a non-reversible abuse-limit key from trusted transport metadata.
    /// # Errors
    /// Propagates sanitized authenticator failures.
    pub async fn network_origin(
        &self,
        peer: std::net::IpAddr,
    ) -> Result<BindingDigest, DomainError> {
        self.authenticator.network_origin_digest(peer).await
    }

    /// Derive the expected form token from a host-only browser capability.
    /// The purpose-separated digest is safe to render; the browser capability is not.
    /// Rotating the browser capability invalidates its previously rendered forms.
    /// # Errors
    /// Propagates sanitized browser-binding failures.
    pub async fn browser_bound(&self, browser: SecretBytes) -> Result<AccessForm, DomainError> {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let binding = self
            .authenticator
            .token_digest(TokenPurpose::Browser, browser.clone())
            .await?;
        let digest = self
            .authenticator
            .token_digest(TokenPurpose::Csrf, browser)
            .await?;
        let mut encoded = Vec::with_capacity(64);
        for byte in digest.as_bytes() {
            encoded.push(HEX[usize::from(byte >> 4)]);
            encoded.push(HEX[usize::from(byte & 15)]);
        }
        Ok(AccessForm {
            csrf: SecretBytes::new(encoded),
            browser: binding,
        })
    }

    /// # Errors
    /// Propagates sanitized capability-generation and browser-binding failures.
    pub async fn execute(&self, browser: SecretBytes) -> Result<AccessForm, DomainError> {
        let browser = self
            .authenticator
            .token_digest(TokenPurpose::Browser, browser)
            .await?;
        let csrf = self.authenticator.issue_token(TokenPurpose::Csrf).await?;
        Ok(AccessForm { csrf, browser })
    }
}
