# T021 — typed origin and binding drivers

Revision `059f977421dfe4f858b07c23c675ade2958625be+worktree`. Ran `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p identity --all-features --test origin_context`: exit 101, E0433 missing `identity::domain`; two registered, zero executed.

The cases cover separate preceding selection and intended action for every web contract origin; expiry, failed authentication of claims, mismatched key/binding, and already-taken disposition. The pure guard consumes an authenticated claims value, so `None` exercises refusal after authentication fails, while the crypto contract exercises wire tampering. T022 reruns the same selection.
