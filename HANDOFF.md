# Handoff

The state of this repo for whoever works on it next, human or agent. Rewrite this file at the end of every working session; do not append a diary. Keep it under one screen.

Last updated: 2026-12-01 (M1 session)

## Status

Current milestone: M1 contracts on testnet, done on branch `m1-contracts` (branched from `m0-bootstrap`). Not pushed yet.
Locally: fmt, clippy, 91 tests, `stellar contract build` and the size budgets all pass. Deployed to testnet (`deployments/testnet.json`), and `scripts/season-testnet.sh` ran a full season there with the correct payout.
The M0 pull request (`m0-bootstrap` into `main`) is still open; merge it first (merge commit, not squash), then open M1 into `main`.

## Done in the last session

- `index`: oracle registry, readings with freshness and duplicate checks, median at quorum, admin transfer, time-locked upgrades.
- `pool`: deposits, withdrawals, pause, depleted-pool refusal, premium, reserve, release and pay for the policy contract, admin transfer, upgrades.
- `policy`: products, `buy_policy`, `settle`, admin transfer, upgrades; a full-season test that checks token conservation.
- Deploy and season scripts, the testnet deployment, wasm budgets raised to the M1 sizes, plus DECISIONS, CHANGELOG, ARCHITECTURE and README.

## In progress

- Nothing. `m1-contracts` is ready to push and open as the M1 pull request once M0 is merged.

## Next step

Push `m1-contracts`, open the M1 pull request, and confirm that CI (Linux) is green. Then write the starter issues from `docs/PROJECT_PLAN.md` using the Drips issue template (M4 asks for 20 or more).

## Open questions

- Coverage gate: CI uploads coverage but does not yet fail on a drop. M1 now gives a baseline; add the gate (`docs/standards/03-quality-and-ci.md`).
- Event snapshot tests are left as starter issue 9, not done in M1.

## Things that will bite you

- Windows GNU builds: `cargo test -p cropvane-policy` fails to link with `export ordinal too large`, because index and pool are its dev-dependencies and their cdylibs exceed the PE limit of 65,535 exports. Linux and CI are fine. Locally, use a linker wrapper that drops the `.def` export list for `cropvane_*` DLLs, set per command through `CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER`, never in repo config. Use the same linker for clippy, or every switch rebuilds everything.
- `stellar contract build` on Windows also needs `RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-gnu`; without it, the build appears to hang.
- Slow or flaky connections make the scripts fail with `Request timeout`. A timed-out step usually did not land; check the state (for example `shares_of`) and rerun. Each season run uses a new product id and period.
- Testnet identities (`cropvane-admin`, `cropvane-oracle-1`/`-2`, `cropvane-lp`, `cropvane-farmer`) live only in the Stellar CLI key store of the machine that ran the scripts. Another machine must redeploy with its own keys.

## Do not change without asking

- Error codes and event fields in `SPEC.md` once a version is tagged.
- The repo and organization names (checked as free on 2026-11-28).
