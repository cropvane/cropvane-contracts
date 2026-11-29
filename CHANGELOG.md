# Changelog

All notable changes to this repo are recorded here. The format follows Keep a Changelog.

## [Unreleased]

### Added (M0 bootstrap)

- Full specification of the `index`, `pool` and `policy` contracts in `SPEC.md`: constructors, functions, storage keys, numbered errors, events and rules, each marked with its milestone.
- Cargo workspace pinned to Rust 1.100.0 and soroban-sdk 29.0.1, with a size-optimised release profile.
- `cropvane-types`: TTL windows, upgrade delay, oracle limit, `bps_of` and `PendingUpgrade`.
- Constructors and configuration views for all three contracts; the index validates its quorum and maximum reading age.
- Wasm size budgets and `scripts/check-wasm-sizes.py`.
- CI: fmt, clippy, wasm build, size budgets, tests, coverage report, `cargo audit` and a gitleaks history scan, with every action pinned to a commit SHA and the Stellar CLI checksum-verified.
- Apache-2.0 licence and Contributor Covenant code of conduct.
