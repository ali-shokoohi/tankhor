# T053 — recovery on the shared store

FR-IDN-14 / AC-IDN-5 / SC-07. Revision `059f977421dfe4f858b07c23c675ade2958625be` plus working tree. `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test fake_restore --status-level fail` exit 100, 4 selected/4 executed, 0 passed, 0 skipped (`42600358-794a-4ad4-841b-af545582d9e7`).

The fixture signed in with captured codes and confirmed deletion through the service. The unused pre-confirmation proof was correctly refused while still unexpired. Both fresh pending-lifecycle success assertions failed: the day-29 proof and the fresh replacement for the pre-confirmation proof did not restore. A wrong guess returned a refusal instead of recording a wrong guess under the pending purpose; the injected session write fault was never reached. T054 owns recovery GREEN. Both original sessions in the day-29 driver are independently created by verification and B's original still-unexpired bearer is retained.
