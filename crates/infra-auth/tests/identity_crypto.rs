use infra_auth::identity_crypto::UserIdentityCrypto;
use testkit::contracts::identity_secrets::identity_crypto_contract;

#[tokio::test]
async fn identity_crypto_contract_user_auth() {
    let key = *b"fixture-only-identity-key-000001";
    let crypto = UserIdentityCrypto::new(key).unwrap();
    identity_crypto_contract(&crypto).await;
    assert!(!format!("{crypto:?}").contains(std::str::from_utf8(&key).unwrap()));
    assert!(!format!("{crypto:?}").contains(&format!("{key:?}")));
}
