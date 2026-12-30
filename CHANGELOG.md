# Changelog

All notable changes to this repo are recorded here. The format follows Keep a Changelog.

## [Unreleased]

### Added (M1 contracts on testnet)

- `index`: oracle registry (at most ten, never below the quorum), readings checked for freshness and duplicates, and one value per region and period finalized as the median once the quorum has reported.
- `pool`: share-based deposits and withdrawals on internally tracked assets, pause (withdrawals stay open), refusal of deposits into a depleted pool, and premium, reserve, release and pay calls for the policy contract only.
- `policy`: products with validated seasons, triggers and rates; `buy_policy` before the season starts; `settle` by anyone once the season has ended and the index is final.
- Admin transfer signed by both admins, and upgrades delayed by `UPGRADE_DELAY_LEDGERS`, on all three contracts.
- Tests for every function's success path and every error it returns, auth failures, and a full season that conserves every token.
- `scripts/deploy-testnet.sh` deploys in the order of `SPEC.md` and writes `deployments/testnet.json`; `scripts/season-testnet.sh` runs a season on testnet from deposit to payout.

### Fixed

- `policy`: `buy_policy` now rejects a product whose (region, period) is already final in the index, with the new error `IndexAlreadyFinal` (13), so cover cannot be bought once the outcome is known. Contracts already deployed on testnet need redeploying to get this.

### Changed (M1)

- Wasm size budgets raised to the M1 sizes plus 20%.

### Added (M0 bootstrap)

- Full specification of the `index`, `pool` and `policy` contracts in `SPEC.md`: constructors, functions, storage keys, numbered errors, events and rules, each marked with its milestone.
- Cargo workspace pinned to Rust 1.100.0 and soroban-sdk 29.0.1, with a size-optimised release profile.
- `cropvane-types`: TTL windows, upgrade delay, oracle limit, `bps_of` and `PendingUpgrade`.
- Constructors and configuration views for all three contracts; the index validates its quorum and maximum reading age.
- Wasm size budgets and `scripts/check-wasm-sizes.py`.
- CI: fmt, clippy, wasm build, size budgets, tests, coverage report, `cargo audit` and a gitleaks history scan, with every action pinned to a commit SHA and the Stellar CLI checksum-verified.
- Apache-2.0 licence and Contributor Covenant code of conduct.
