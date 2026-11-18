# T467 timezone migration evidence

Owner-approved policy, 2026-11-17: use the pinned embedded IANA 2026b
PACKRATDATA=backzone / PACKRATLIST=zone.tab profile. Preserve the console grammar,
numeric boundaries, exact case-sensitive 597-name inventory (exclude Factory),
unique-time resolution, explicit time input, immutable stored UTC instants and
exact approval identity. Historical-profile and recurring-future-rule differences
listed below are approved policy changes, not claims of universal historical accuracy.

## Durable original evidence

`reviewed-evidence.tar.gz` (878764 bytes), SHA-256:
`7cb882ee717aa525b668df58a4297235448c21a521aecf93aba71f83f21024f8`.
It contains the original oracle/candidate source and locks, one copy of each
corpus, classified differences, independent IANA build instructions and source
archive, upstream generator/profile evidence, command results and limitations.
`SHA256.json` records every archived file's original bytes and hash. No binaries,
build caches or redundant four-environment copies are retained.

Oracle: chrono 0.4.45 / chrono-tz 0.10.4, embedded IANA 2025b.
Candidate: tz-rs 0.7.3 / tzdb 0.7.3 / tzdb_data 0.2.5, IANA 2026b.
IANA archive SHA-512 (also embedded VERSION_HASH):
`5ec7f74f14cd2c70a0730e3690e82bd0ba889ac26c96397c16aa08005473c2c86feb47958b52e0301810c8eb908e6d8faf998ffae75b2337a912cc9e52c0f9e9`.

## Reviewed acceptance changes

All 2220 distinct differences (2226 rows in a 21492-row sampled corpus) are
accounted for: 1088 main/backward-link versus packrat/backzone cases; 1104
finite Chrono transition-tail versus recurring-rule cases; eight Baja historical
DST corrections; 20 British Columbia permanent-minus-seven cases, including
mixed future-tail effects. Two raw resolver results exceed the final UTC
representation range and are not accepted `ScheduledTime` examples.

UTC, Asia/Tehran, Europe/Berlin and unset host TZ yielded identical normalized
oracle, candidate and difference hashes. Corrected namespace-isolated tests
also used no installed timezone database. See `environment-results.json` and
the retained original logs. Candidate-only cargo-deny passed at investigation
time; this is not a substitute for the production checkpoint gate.

## Reproduction and limits

Extract with `tar -xzf reviewed-evidence.tar.gz -C <scratch>`. Verify SHA256.json
before running. The original standalone projects support `cargo run --locked`
and `cargo test --locked`; oracle and candidate must remain separate. Replay
`UTC-oracle.tsv` through `compare_environment` with each documented TZ value.
The old all-zone equality test intentionally fails under the approved policy;
its result is historical comparison evidence, not a required equality gate.

Original classifier scripts retain their recorded `/tmp/opencode` and Cargo
registry paths; adjust those roots in a disposable copy before replaying.
The upstream IANA build commands and corrected setup failures are preserved in
`commands-and-limits.md`. Source-and-data-hashes.json includes provenance for
files outside this compact archive; missing external files must be reacquired
and hash-checked, never treated as silently verified.

The sampled numeric resolver corpus does not prove parser equivalence or all
dates. Console parser fixtures and production acceptance tests must separately
establish grammar, error categories, boundaries, persisted identity and retry
behavior. Future timezone updates require a new reviewed comparison and exact
lock/data identity; never reinterpret already approved or persisted UTC values.

## Console grammar characterization before replacement

`parser-oracle-source.rs` was executed in the separate locked Chrono oracle project
before production replacement. It reads one console string per line and emits
the parsed UTC epoch or `reject`. `parser-oracle.tsv` preserves all 272 cases;
the production test also applies the unchanged final UTC representation and
strictly-future boundaries. Cases include signed extended years, zero/padding,
numeric-field whitespace, non-ASCII digits, invalid calendar values, trailing
text/space, seconds and fractional precision. This is bounded characterization,
supplemented by the explicit scanner grammar and existing boundary tests.

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| parser-oracle.tsv | 7019 | adb9112b6549a85dfd8e9278a114971aaccc54abf3c2625e8402c3256bc35cab |
| parser-oracle-source.rs | 318 | c7593c7dddbc923a1b754baeae4af8cf1ae5f772834368ff97bd2017e8bbc0d5 |
| zone-names.txt | 9094 | 92b90ad47e72e7d816bee5df595b9dc387ba95b43f48090cf47a9953064cdfa1 |

`zone-names.txt` is the sorted distinct original 597-zone oracle inventory. Its
executable comparison against the embedded candidate inventory rejects additions
other than the explicitly excluded Factory and rejects removals.
