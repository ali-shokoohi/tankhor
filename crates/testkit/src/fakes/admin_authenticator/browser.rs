//! Browser-facing ceremonies. Server-only state stays in this adapter instance.
use super::{
    AuthStage, DomainError, Mutex, PasskeyChallenge, PasskeyStart, SecretBytes, denied,
    valid_context,
};
use super::{PasskeyFinish, VerifiedPasskey};
use admin::domain::auth_state::AuthPurpose;
use webauthn_rs::prelude::{
    Passkey, PasskeyAuthentication, PasskeyRegistration, PublicKeyCredential,
    RegisterPublicKeyCredential, Url, Webauthn, WebauthnBuilder,
};

pub(super) struct BrowserPasskeys {
    engine: Webauthn,
    rp: String,
    origin: String,
    pending: Mutex<Vec<(PasskeyStart, SecretBytes, Ceremony)>>,
}
enum Ceremony {
    Registration(PasskeyRegistration),
    Assertion(PasskeyAuthentication),
}
impl BrowserPasskeys {
    pub(super) fn finish(&self, req: &PasskeyFinish) -> Result<VerifiedPasskey, DomainError> {
        if !valid_context(&req.request.context, req.now) {
            return Err(denied());
        }
        let mut pending = self.pending.lock().map_err(|_| denied())?;
        let i = pending
            .iter()
            .position(|(r, h, _)| r == &req.request && h == &req.protected_state)
            .ok_or_else(denied)?;
        let credential = match &pending[i].2 {
            Ceremony::Registration(state) => {
                let response: RegisterPublicKeyCredential =
                    serde_json::from_slice(req.response.expose()).map_err(|_| denied())?;
                self.engine
                    .finish_passkey_registration(&response, state)
                    .map_err(|_| denied())?
            }
            Ceremony::Assertion(state) => {
                let response: PublicKeyCredential =
                    serde_json::from_slice(req.response.expose()).map_err(|_| denied())?;
                let result = self
                    .engine
                    .finish_passkey_authentication(&response, state)
                    .map_err(|_| denied())?;
                let [selected] = req.request.credentials.as_slice() else {
                    return Err(denied());
                };
                let mut credential: Passkey =
                    serde_json::from_slice(selected.expose()).map_err(|_| denied())?;
                credential.update_credential(&result).ok_or_else(denied)?;
                credential
            }
        };
        let verified = VerifiedPasskey {
            credential_id: SecretBytes::new(credential.cred_id().clone()),
            credential: SecretBytes::new(serde_json::to_vec(&credential).map_err(|_| denied())?),
        };
        pending.swap_remove(i);
        Ok(verified)
    }
    pub(super) fn new(rp: &str, origin: &str) -> Result<Self, DomainError> {
        let url = Url::parse(origin).map_err(|_| denied())?;
        let engine = WebauthnBuilder::new(rp, &url)
            .map_err(|_| denied())?
            .build()
            .map_err(|_| denied())?;
        Ok(Self {
            engine,
            rp: rp.into(),
            origin: origin.into(),
            pending: Mutex::default(),
        })
    }
    pub(super) fn begin(&self, req: PasskeyStart) -> Result<PasskeyChallenge, DomainError> {
        let c = &req.context;
        if req.rp_id != self.rp
            || req.origin != self.origin
            || c.binding.stage != AuthStage::Passkey
            || !valid_context(c, c.created_at)
        {
            return Err(denied());
        }
        let (json, state) = match (c.binding.purpose, req.credentials.as_slice()) {
            (AuthPurpose::Enrollment(_) | AuthPurpose::Maintenance(_), []) => {
                let name = c.binding.target.to_string();
                let (options, state) = self
                    .engine
                    .start_passkey_registration(c.binding.target.into(), &name, &name, None)
                    .map_err(|_| denied())?;
                (serde_json::to_vec(&options), Ceremony::Registration(state))
            }
            (AuthPurpose::SignIn, [selected]) => {
                let credential: Passkey =
                    serde_json::from_slice(selected.expose()).map_err(|_| denied())?;
                let (options, state) = self
                    .engine
                    .start_passkey_authentication(&[credential])
                    .map_err(|_| denied())?;
                (serde_json::to_vec(&options), Ceremony::Assertion(state))
            }
            _ => return Err(denied()),
        };
        let public_options = SecretBytes::new(json.map_err(|_| denied())?);
        let handle = SecretBytes::new(c.challenge.to_string().into_bytes());
        let mut pending = self.pending.lock().map_err(|_| denied())?;
        pending.retain(|(r, _, _)| r.context.expires_at > c.created_at);
        if pending
            .iter()
            .any(|(r, _, _)| r.context.challenge == c.challenge)
        {
            return Err(denied());
        }
        pending.push((req, handle.clone(), state));
        Ok(PasskeyChallenge {
            public_options,
            protected_state: handle,
        })
    }
}
