# Decisions

Architecture and product decisions for this repo, newest first. Add an entry whenever a choice is made that the PRD, SPEC or standards do not already settle. Never edit an old entry; if a decision changes, add a new entry that supersedes it.

## 2026-12-02: Ignore RUSTSEC-2026-0620 (curve25519-dalek 4.1) until soroban-sdk moves past it

- Status: accepted by the maintainer on 2026-12-02; remove when soroban-sdk no longer depends on curve25519-dalek 4
- Context: An advisory published on 2026-11-29 turned `cargo audit` red on `main` and on the M1 pull request: wrong scalar multiplication results in the AVX-512 backend of curve25519-dalek 4.1.3. The crate comes in through soroban-sdk -> soroban-env-host -> ed25519-dalek 2.2.
- Options: upgrade to the patched 5.1 (not possible: ed25519-dalek 2.2 requires curve25519-dalek ^4); leave the audit red (a permanently red check hides the next real advisory); ignore this one advisory with the reason recorded.
- Decision: ignore exactly this advisory ID in `.cargo/audit.toml`, as with RUSTSEC-2026-0387.
- Reason: `cargo tree --target wasm32v1-none -e normal -i curve25519-dalek@4.1.3` prints nothing, so no deployed contract links it. It runs only in the test host, and the affected backend only on AVX-512 machines running tests.
- Consequences: every other advisory still fails CI. Re-check at every soroban-sdk upgrade, and remove the ignore once the SDK uses curve25519-dalek 5.

## 2026-12-01: Testnet USDC is a test asset issued by the deployer

- Status: accepted; revisit before mainnet, where the pool must use Circle's USDC
- Context: `HANDOFF.md` left open which Stellar Asset Contract the deploy script gives the pool.
- Options: Circle's testnet USDC (needs Circle's faucet, which a script cannot call, and caps how much can be minted); a `USDC` asset issued by the admin identity and wrapped in its Stellar Asset Contract.
- Decision: the deploy script wraps `USDC:<admin address>`; the season script adds trustlines and mints from the admin.
- Reason: a fresh clone can deploy and run a whole season unattended, as many times as needed, with nothing but Friendbot.
- Consequences: testnet balances are not real USDC and say so in the asset issuer. The pool takes any Stellar Asset Contract address in its constructor, so mainnet needs no code change.

## 2026-12-01: The scripted season runs on short timestamps

- Status: accepted
- Context: M1 needs an end-to-end season on testnet: deposit, buy, two oracle readings, settle, payout received. A real season lasts months.
- Decision: `scripts/season-testnet.sh` lists a product whose season starts one minute after it is created and lasts one minute (both configurable), with a unique product id and period per run.
- Reason: the contracts compare ledger timestamps only, so a two-minute season exercises exactly the same code as a three-month one.
- Consequences: each run leaves one finished demo product and policy on testnet, which is harmless.

## 2026-11-29: Ignore RUSTSEC-2026-0387 (crypto-bigint 0.5) until soroban-sdk moves past it

- Status: accepted; remove when soroban-sdk no longer depends on crypto-bigint 0.5
- Context: The first CI run's `cargo audit` failed on RUSTSEC-2026-0387, a timing variability issue in crypto-bigint 0.5.5, reached through soroban-sdk -> soroban-env-host -> elliptic-curve 0.13.
- Options: downgrade or patch the SDK (not possible: elliptic-curve 0.13 pins crypto-bigint ^0.5); drop the audit (weakens CI); ignore this one advisory with the reason recorded.
- Decision: ignore exactly this advisory ID in `.cargo/audit.toml`.
- Reason: the deployed contracts link soroban-env-guest, not the host; `cargo tree --target wasm32v1-none -e normal -i crypto-bigint@0.5.5` prints nothing. The crate runs only in tests and tooling. plimsoll-contracts ignores the same advisory for the same reason.
- Consequences: every other advisory still fails CI. Re-check at every soroban-sdk upgrade.

## 2026-11-29: soroban-sdk 29.0.1 with Rust 1.100.0 and Stellar CLI 28.1.0

- Status: accepted
- Context: The standards cite plimsoll-contracts' pins as a reference (soroban-sdk 28); that repo has since moved to 29.0.1.
- Options: soroban-sdk 28.0.0; soroban-sdk 29.0.1.
- Decision: soroban-sdk 29.0.1, Rust 1.100.0, Stellar CLI 28.1.0 (checksum-verified in CI).
- Reason: the newest combination already proven together in an active Stellar Wave repo's CI.
- Consequences: a future SDK bump changes `SPEC.md`'s versions table, the workspace dependency and possibly the size budgets in one pull request.

## 2026-11-29: The pool tracks its assets internally

- Status: accepted
- Context: Share price must not be movable by sending tokens straight to the pool (the first-depositor share-inflation attack).
- Options: read the token balance; keep `TotalAssets` in storage and change it only in deposit, withdraw, premium and pay.
- Decision: `TotalAssets` in instance storage.
- Reason: tokens sent directly to the contract do not change any share's value, so the attack has nothing to inflate.
- Consequences: tokens sent directly are stuck unless a later, separately specified recovery function is added.

## 2026-11-29: The policy contract never moves tokens itself

- Status: accepted
- Context: Premiums must reach the pool and payouts must leave it.
- Options: the policy contract transfers tokens; the pool moves all tokens and the policy contract only instructs it.
- Decision: all transfers happen inside the pool (`receive_premium`, `pay`), authorized by the stored policy address.
- Reason: one contract holds and accounts for funds, so balance conservation can be tested in one place.
- Consequences: the farmer's authorization for `buy_policy` must cover the nested `pool.receive_premium` token transfer.

## 2026-11-29: Upgrade delay of two days and at most ten oracles

- Status: accepted
- Context: The standards require time-locked upgrades and bounded storage without fixing the numbers.
- Decision: `UPGRADE_DELAY_LEDGERS = 34,560` (about two days) and `MAX_ORACLES = 10`.
- Reason: two days gives liquidity providers time to withdraw before an upgrade they object to; ten oracles is far more than a quorum of two or three needs while keeping the median computation cheap.
- Consequences: both are constants in `cropvane-types`; changing them is a spec change.

## 2026-11-29: Local Windows builds use the GNU toolchain

- Status: accepted
- Context: The maintainer's Windows machine has no Visual Studio C++ build tools, so the default MSVC toolchain cannot link build scripts.
- Decision: build and test locally with `1.100.0-x86_64-pc-windows-gnu` via `RUSTUP_TOOLCHAIN`; CI uses Linux and the pinned `1.100.0`.
- Reason: same compiler version, no extra install of several gigabytes.
- Consequences: documented in the README quick start; CI remains the reference build.

## 2026-11-28: Project and repo names

- Status: accepted
- Context: The first names proposed were already used on GitHub.
- Options: keep the original names; choose new names that are free.
- Decision: `cropvane` for the organization and `cropvane-contracts` for this repo.
- Reason: on 2026-11-28 no GitHub account, organization or repo used the name, and no Stellar Wave repo did.
- Consequences: re-check right before creating the organization; names can be taken at any time.
