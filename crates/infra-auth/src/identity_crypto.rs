//! User-purpose cryptography; key domains and encodings are independent of Console.

use std::{fmt, net::IpAddr};

use admin::domain::secrets::SecretBytes;
use identity::ports::{
    Bearer, BindingDigest, ChangeScope, EncryptedPhone, IdentityCrypto, NetworkRateKey,
    OperationKey, OriginClaims, OtpBinding, OtpCode, OtpDigest, PhoneDigest, PhoneNumber,
    PhoneRateKey, SessionDigest, SignedOrigin,
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{AccountId, UserChallengeId},
};
use rand::{Rng, RngCore, rng};
use sha2::{Digest, Sha256, digest::CtOutput};
use time::OffsetDateTime;

use crate::envelopes::EnvelopeCipher;

const PHONE_KEY_ID: &str = "user-phone-v1";
const FLOW_PHONE_KEY_ID: &str = "user-flow-phone-v1";
const ORIGIN_VERSION: u8 = 1;
const ORIGIN_BODY_LEN: usize = 1 + 32 + 32 + 16;

pub struct UserIdentityCrypto {
    challenge: [u8; 32],
    phone_lookup: [u8; 32],
    phone_rate: [u8; 32],
    network_rate: [u8; 32],
    session: [u8; 32],
    browser_flow: [u8; 32],
    browser_csrf: [u8; 32],
    verification: [u8; 32],
    origin: [u8; 32],
    phone_cipher: EnvelopeCipher,
    flow_phone_cipher: EnvelopeCipher,
}

impl UserIdentityCrypto {
    /// Derive independent subkeys from a provisioned end-user key.
    ///
    /// # Errors
    /// Rejects an all-zero key.
    pub fn new(root: [u8; 32]) -> Result<Self, DomainError> {
        if tags_match(&root, &[0; 32]) {
            return Err(DomainError::validation(ErrorCode::InvalidValue));
        }
        let derive = |purpose: &[u8]| keyed(&root, &[b"tankhor/user-identity/subkey/v1", purpose]);
        Ok(Self {
            challenge: derive(b"challenge"),
            phone_lookup: derive(b"phone-lookup"),
            phone_rate: derive(b"phone-rate"),
            network_rate: derive(b"network-rate"),
            session: derive(b"session"),
            browser_flow: derive(b"browser-flow"),
            browser_csrf: derive(b"browser-csrf"),
            verification: derive(b"verification-operation"),
            origin: derive(b"origin"),
            phone_cipher: EnvelopeCipher::new(derive(b"phone-envelope")),
            flow_phone_cipher: EnvelopeCipher::new(derive(b"flow-phone-envelope")),
        })
    }

    fn otp_digest(
        &self,
        challenge: UserChallengeId,
        purpose: &OtpBinding,
        code: &OtpCode,
    ) -> [u8; 32] {
        keyed(
            &self.challenge,
            &[
                challenge.as_uuid().as_bytes(),
                &encode_binding(purpose),
                code.expose(),
            ],
        )
    }
}

impl fmt::Debug for UserIdentityCrypto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("UserIdentityCrypto([REDACTED])")
    }
}

#[async_trait::async_trait]
impl IdentityCrypto for UserIdentityCrypto {
    async fn issue_otp(&self) -> Result<OtpCode, DomainError> {
        OtpCode::parse(&format!("{:06}", rng().random_range(0..1_000_000)))
    }

    async fn digest_otp(
        &self,
        challenge: UserChallengeId,
        purpose: &OtpBinding,
        code: &OtpCode,
    ) -> Result<OtpDigest, DomainError> {
        Ok(OtpDigest::new(self.otp_digest(challenge, purpose, code)))
    }

    async fn verify_otp(
        &self,
        challenge: UserChallengeId,
        purpose: &OtpBinding,
        code: &OtpCode,
        expected: OtpDigest,
    ) -> Result<bool, DomainError> {
        Ok(tags_match(
            &self.otp_digest(challenge, purpose, code),
            expected.as_bytes(),
        ))
    }

    async fn lookup_digest(&self, phone: &PhoneNumber) -> Result<PhoneDigest, DomainError> {
        Ok(PhoneDigest::new(keyed(
            &self.phone_lookup,
            &[phone.expose().as_bytes()],
        )))
    }

    async fn phone_rate_key(&self, phone: &PhoneNumber) -> Result<PhoneRateKey, DomainError> {
        Ok(PhoneRateKey::new(keyed(
            &self.phone_rate,
            &[phone.expose().as_bytes()],
        )))
    }

    async fn network_rate_key(&self, network: IpAddr) -> Result<NetworkRateKey, DomainError> {
        let digest = match network.to_canonical() {
            IpAddr::V4(ip) => keyed(&self.network_rate, &[b"ipv4", &ip.octets()]),
            IpAddr::V6(ip) => keyed(&self.network_rate, &[b"ipv6", &ip.octets()]),
        };
        Ok(NetworkRateKey::new(digest))
    }

    async fn issue_bearer(&self) -> Result<Bearer, DomainError> {
        let mut bytes = [0; 32];
        rng().fill_bytes(&mut bytes);
        Ok(Bearer::from_bytes(bytes))
    }

    async fn digest_bearer(&self, bearer: &Bearer) -> Result<SessionDigest, DomainError> {
        Ok(SessionDigest::new(keyed(&self.session, &[bearer.expose()])))
    }

    async fn bind_browser_flow(
        &self,
        browser: &Bearer,
        tab: &Bearer,
    ) -> Result<BindingDigest, DomainError> {
        Ok(BindingDigest::new(keyed(
            &self.browser_flow,
            &[browser.expose(), tab.expose()],
        )))
    }

    async fn browser_csrf(&self, flow: &Bearer) -> Result<[u8; 32], DomainError> {
        Ok(keyed(&self.browser_csrf, &[flow.expose()]))
    }

    async fn verification_key(
        &self,
        binding: BindingDigest,
        challenge: UserChallengeId,
        nonce: OperationKey,
        submitted: &str,
    ) -> Result<OperationKey, DomainError> {
        Ok(OperationKey::new(keyed(
            &self.verification,
            &[
                binding.as_bytes(),
                challenge.as_uuid().as_bytes(),
                nonce.as_bytes(),
                submitted.as_bytes(),
            ],
        )))
    }

    async fn sign_origin(&self, claims: &OriginClaims) -> Result<SignedOrigin, DomainError> {
        let mut reference = Vec::with_capacity(ORIGIN_BODY_LEN + 32);
        reference.push(ORIGIN_VERSION);
        reference.extend_from_slice(claims.origin.as_bytes());
        reference.extend_from_slice(claims.browser.as_bytes());
        reference.extend_from_slice(&claims.expires_at.unix_timestamp_nanos().to_be_bytes());
        reference.extend_from_slice(&keyed(&self.origin, &[&reference]));
        Ok(SignedOrigin::from_envelope(reference))
    }

    async fn verify_origin(&self, reference: &SignedOrigin) -> Result<OriginClaims, DomainError> {
        let (body, tag) = reference
            .expose()
            .split_at_checked(ORIGIN_BODY_LEN)
            .ok_or_else(refused)?;
        let tag = <&[u8; 32]>::try_from(tag).map_err(|_| refused())?;
        if !tags_match(&keyed(&self.origin, &[body]), tag) || body[0] != ORIGIN_VERSION {
            return Err(refused());
        }
        let origin = body[1..33].try_into().map_err(|_| refused())?;
        let browser = body[33..65].try_into().map_err(|_| refused())?;
        let timestamp = body[65..].try_into().map_err(|_| refused())?;
        Ok(OriginClaims {
            origin: OperationKey::new(origin),
            browser: BindingDigest::new(browser),
            expires_at: OffsetDateTime::from_unix_timestamp_nanos(i128::from_be_bytes(timestamp))
                .map_err(|_| refused())?,
        })
    }

    async fn seal_flow_phone(
        &self,
        binding: BindingDigest,
        phone: &PhoneNumber,
    ) -> Result<EncryptedPhone, DomainError> {
        seal_phone(
            &self.flow_phone_cipher,
            FLOW_PHONE_KEY_ID,
            binding.as_bytes(),
            phone,
        )
    }

    async fn open_flow_phone(
        &self,
        binding: BindingDigest,
        encrypted: &EncryptedPhone,
    ) -> Result<PhoneNumber, DomainError> {
        open_phone(
            &self.flow_phone_cipher,
            FLOW_PHONE_KEY_ID,
            binding.as_bytes(),
            encrypted,
        )
    }

    async fn protect_phone(
        &self,
        record: AccountId,
        phone: &PhoneNumber,
    ) -> Result<EncryptedPhone, DomainError> {
        seal_phone(
            &self.phone_cipher,
            PHONE_KEY_ID,
            record.as_uuid().as_bytes(),
            phone,
        )
    }

    async fn open_phone(
        &self,
        record: AccountId,
        encrypted: &EncryptedPhone,
    ) -> Result<PhoneNumber, DomainError> {
        open_phone(
            &self.phone_cipher,
            PHONE_KEY_ID,
            record.as_uuid().as_bytes(),
            encrypted,
        )
    }
}

fn seal_phone(
    cipher: &EnvelopeCipher,
    key_id: &str,
    context: &[u8],
    phone: &PhoneNumber,
) -> Result<EncryptedPhone, DomainError> {
    cipher
        .seal(
            key_id,
            context,
            &SecretBytes::new(phone.expose().as_bytes().to_vec()),
        )
        .map(|sealed| EncryptedPhone::from_envelope(sealed.expose().to_vec()))
        .map_err(|_| DomainError::unavailable(ErrorCode::PrerequisiteUnavailable))
}

fn open_phone(
    cipher: &EnvelopeCipher,
    key_id: &str,
    context: &[u8],
    encrypted: &EncryptedPhone,
) -> Result<PhoneNumber, DomainError> {
    let opened = cipher
        .open(
            key_id,
            context,
            &SecretBytes::new(encrypted.expose().to_vec()),
        )
        .map_err(|_| refused())?;
    let phone = std::str::from_utf8(opened.expose()).map_err(|_| refused())?;
    PhoneNumber::from_canonical(phone).map_err(|_| refused())
}

fn refused() -> DomainError {
    DomainError::unauthorised(ErrorCode::AuthenticationRequired)
}

fn encode_binding(binding: &OtpBinding) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(1 + 32 + 16 + 8 + 32 + 32);
    let scope = match binding {
        OtpBinding::SignIn => {
            bytes.push(0);
            None
        }
        OtpBinding::PendingRestore(request) => {
            bytes.push(1);
            bytes.extend_from_slice(request.as_uuid().as_bytes());
            None
        }
        OtpBinding::OldPhone(scope) => {
            bytes.push(2);
            Some(scope)
        }
        OtpBinding::NewPhone(scope) => {
            bytes.push(3);
            Some(scope)
        }
        OtpBinding::ReviewedReplacement { case, scope } => {
            bytes.push(4);
            bytes.extend_from_slice(case.as_bytes());
            Some(scope)
        }
    };
    if let Some(ChangeScope {
        account,
        phone_version,
        phone,
        flow,
    }) = scope
    {
        bytes.extend_from_slice(account.as_uuid().as_bytes());
        bytes.extend_from_slice(&phone_version.to_be_bytes());
        bytes.extend_from_slice(phone.as_bytes());
        bytes.extend_from_slice(flow.as_bytes());
    }
    bytes
}

fn keyed(key: &[u8; 32], parts: &[&[u8]]) -> [u8; 32] {
    hmac_sha256(key, |hash| {
        for part in parts {
            hash.update((part.len() as u64).to_be_bytes());
            hash.update(part);
        }
    })
}

// RFC 2104 for provisioned 256-bit keys, using SHA-256's 64-byte block.
fn hmac_sha256(key: &[u8; 32], update: impl FnOnce(&mut Sha256)) -> [u8; 32] {
    let mut ipad = [0x36; 64];
    let mut opad = [0x5c; 64];
    for ((inner, outer), byte) in ipad.iter_mut().zip(&mut opad).zip(key) {
        *inner ^= byte;
        *outer ^= byte;
    }
    let mut inner = Sha256::new_with_prefix(ipad);
    update(&mut inner);
    let mut outer = Sha256::new_with_prefix(opad);
    outer.update(inner.finalize());
    outer.finalize().into()
}

fn tags_match(left: &[u8; 32], right: &[u8; 32]) -> bool {
    CtOutput::<Sha256>::new((*left).into()) == CtOutput::new((*right).into())
}

#[cfg(test)]
mod tests {
    use sha2::Digest;

    use super::hmac_sha256;

    #[test]
    fn hmac_sha256_matches_rfc4231_case_one() {
        let mut key = [0; 32];
        key[..20].fill(0x0b);
        let expected = [
            0xb0, 0x34, 0x4c, 0x61, 0xd8, 0xdb, 0x38, 0x53, 0x5c, 0xa8, 0xaf, 0xce, 0xaf, 0x0b,
            0xf1, 0x2b, 0x88, 0x1d, 0xc2, 0x00, 0xc9, 0x83, 0x3d, 0xa7, 0x26, 0xe9, 0x37, 0x6c,
            0x2e, 0x32, 0xcf, 0xf7,
        ];
        assert_eq!(hmac_sha256(&key, |hash| hash.update(b"Hi There")), expected);
    }
}
