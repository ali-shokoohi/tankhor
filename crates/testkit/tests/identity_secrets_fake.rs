use identity::ports::SubmissionOutcome;
use testkit::{
    contracts::identity_secrets::{identity_crypto_contract, identity_sms_sender_contract},
    fakes::identity::{FakeIdentityCrypto, FakeIdentitySmsSender},
};

#[tokio::test]
async fn identity_crypto_contract_on_fake() {
    identity_crypto_contract(&FakeIdentityCrypto::default()).await;
}

#[tokio::test]
async fn identity_sms_sender_contract_on_fake() {
    for outcome in [
        SubmissionOutcome::Accepted,
        SubmissionOutcome::Rejected,
        SubmissionOutcome::Unavailable,
        SubmissionOutcome::Unknown,
    ] {
        let sender = FakeIdentitySmsSender::scripted([outcome]);
        identity_sms_sender_contract(&sender, outcome, || async { sender.captured() }).await;
    }
}
