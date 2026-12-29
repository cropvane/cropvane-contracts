# Handoff

The state of this repo for whoever works on it next, human or agent. Rewrite this file at the end of every working session; do not append a diary. Keep it under one screen.

Last updated: 2026-12-29 (release workflow)

## Status

Current milestone: M4 Wave-ready, done. M1 and M4 are merged into `main`, as are the oracle adapter's M0 and M2 and the web app's M0 and M3. The demo video is recorded with `npm run demo` in cropvane-web and kept local (owner's decision, 2026-12-04). The app is live at https://cropvane-web.vercel.app.
`docs/THREAT_MODEL.md` covers the whole system. 26 Wave issues are open: 12 here (#3 to #14), 6 in cropvane-oracle-adapter (#3 to #8), 8 in cropvane-web (#3 to #10), each labelled `wave` and `complexity: 100/150/200` (3,750 points in all).
M2 (oracle adapter) and M3 (web app, checked by a person with Freighter) are done on their own branches.

## Done in the last session

- Threat model: oracle manipulation, pool insolvency, admin key, other threats, open problems linked to issues.
- Wave issues written to the Drips guide: description, context, files, steps, acceptance criteria, test commands, example commit, guidelines.
- README and SECURITY.md link the threat model.

## In progress

- Nothing.

## Next step

Repo upkeep, spread out so the history grows steadily: security checks were added on 2026-12-17 and a release workflow (`.github/workflows/release.yml`) on 2026-12-29. It runs when a tag `vX.Y.Z` is pushed: it builds the wasm, checks sizes, runs the tests and publishes a GitHub release with the wasm files, `SHA256SUMS` and the matching `CHANGELOG.md` section as notes. Before tagging `v0.1.0`, rename `[Unreleased]` in `CHANGELOG.md` to `[0.1.0]` (the workflow fails without that section). Next: `docs/roadmap.md` (branch `docs/roadmap`).

Apply to the Drips Wave with the 26 open issues, then review contributors' pull requests. Before mainnet (M5): the open problems in `docs/THREAT_MODEL.md`, an external review and a multisig admin.

## Open questions

- Testnet runs with quorum 2, which the threat model shows a single oracle can bend (#3). Redeploying with three oracles needs a third data source (oracle adapter #7).

## Things that will bite you

- Windows GNU builds: `cargo test -p cropvane-policy` fails to link with `export ordinal too large`, because index and pool are its dev-dependencies and their cdylibs exceed the PE limit of 65,535 exports. Linux and CI are fine. Locally, use a linker wrapper that drops the `.def` export list for `cropvane_*` DLLs, set per command through `CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER`, never in repo config. Use the same linker for clippy, or every switch rebuilds everything.
- `stellar contract build` on Windows also needs `RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-gnu`; without it, the build appears to hang.
- Slow or flaky connections make the scripts fail with `Request timeout`. A timed-out step usually did not land; check the state (for example `shares_of`) and rerun. Each season run uses a new product id and period.
- Testnet identities (`cropvane-admin`, `cropvane-oracle-1`/`-2`, `cropvane-lp`, `cropvane-farmer`) live only in the Stellar CLI key store of the machine that ran the scripts. Another machine must redeploy with its own keys.

## Do not change without asking

- Error codes and event fields in `SPEC.md` once a version is tagged.
- The repo and organization names (checked as free on 2026-11-28).
