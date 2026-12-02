# Handoff

The state of this repo for whoever works on it next, human or agent. Rewrite this file at the end of every working session; do not append a diary. Keep it under one screen.

Last updated: 2026-11-29 (M0 bootstrap session)

## Status

Current milestone: M0 bootstrap, done on branch `m0-bootstrap`; M1 not started.
Default branch is green: `main` holds only the project documents; `m0-bootstrap` passes fmt, clippy, all tests, `stellar contract build` and the size budgets locally. CI has not run yet because nothing has been pushed.

## Done in the last session

- `SPEC.md` expanded to the full interface of `index`, `pool` and `policy` (constructors, storage keys, numbered errors, events, rules, milestone per function).
- Workspace, `cropvane-types`, and the three contracts with constructors and views; 10 tests.
- Size budgets and checker; CI workflow with pinned actions; LICENSE; CODE_OF_CONDUCT; README; ARCHITECTURE; DECISIONS; CHANGELOG.

## In progress

- Nothing. `m0-bootstrap` is ready to push and open as a pull request into `main` (merge commit, not squash).

## Next step

Build M1 in `contracts/index` first: `add_oracle`, `remove_oracle`, `submit_reading` with freshness and duplicate checks, median finalization at quorum, `finalized` and `readings` views, upgrades and `transfer_admin`, exactly as in `SPEC.md`, committing one function with its tests at a time. Then `pool`, then `policy`, then the event snapshot tests and `scripts/deploy-testnet.sh`.

## Open questions

- Coverage gate: CI uploads coverage but does not yet fail on a drop; add the gate once M1 gives a meaningful baseline (`docs/standards/03-quality-and-ci.md`).
- Testnet USDC: which Stellar Asset Contract the deploy script uses for the pool asset (a test asset issued by the deployer, or Circle's testnet USDC).

## Things that will bite you

- Windows without Visual Studio build tools: set `RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-gnu` (see README) or linking fails.
- The maintainer's C: drive was nearly full (65 MB free). `target/` reaches about 2.5 GB; delete `target/debug` if a build fails with "not enough space on the disk" (os error 112).
- A workspace member must exist before it is listed in `Cargo.toml`, or every cargo command fails.

## Do not change without asking

- Error codes and event fields in `SPEC.md` once a version is tagged.
- The repo and organization names (checked as free on 2026-11-28).
