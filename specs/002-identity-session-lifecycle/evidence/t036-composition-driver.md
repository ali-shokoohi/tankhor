# T036 — executable composition driver

Revision `059f977421dfe4f858b07c23c675ade2958625be` plus worktree; FR-IDN-03–08. Ran `env -u DATABASE_URL -u TANKHOR_MIGRATION_DATABASE_URL CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked --profile integration -p app --features dev-fakes --test integration_identity_composition` (exit 100, run `5530bf9e-4080-4759-9b8d-6d7ab687afeb`). Three selected and executed; one passed, two failed, zero skipped. Guarded PostgreSQL setup passed, the real test migrated a private database and launched with its restricted role, and the fake test verified network isolation. The two executable routes tests each reached `GET /sign-in` and observed 404. The existing production fake refusal passed on first execution.

The real case next checks separate user templates and key and both provider submissions using only loopback. The driver does not establish carrier delivery or vendor template approval. Release-feature checks rerun during T037.
