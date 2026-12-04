# cropvane-contracts

Soroban smart contracts for **CropVane**: parametric crop insurance on Stellar.

Smallholder farmers buy a season's cover against drought or excess rain in USDC. The policy pays out automatically when an agreed rainfall index for their area crosses a trigger, with no claim to file and no assessor visit. Liquidity providers fund the pool and earn the premiums.

> Status: in development on testnet. Not audited. Do not use with real funds.

## Contracts

```mermaid
flowchart LR
  Farmer[Farmer wallet] -->|buy_policy| Policy[policy]
  LP[Liquidity provider] -->|deposit / withdraw| Pool[pool]
  Oracles[Oracle adapters] -->|submit_reading| Index[index]
  Policy -->|receive_premium / reserve / pay / release| Pool
  Policy -->|finalized| Index
```

| Contract | Crate | What it does |
| --- | --- | --- |
| `index` | `contracts/index` | Collects rainfall readings from registered oracles and finalizes one value per region and season once a quorum agrees |
| `pool` | `contracts/pool` | Holds the liquidity that backs policies; providers own shares, premiums raise their value, payouts lower it |
| `policy` | `contracts/policy` | Defines products, sells policies before the season and settles them from the index after it |
| shared types | `crates/types` | TTL constants, upgrade delay, basis-point math |

The full interface (every function, storage key, error code and event) is in [`SPEC.md`](SPEC.md).

## Try it

The web app runs against these testnet contracts at **[cropvane-web.vercel.app](https://cropvane-web.vercel.app)**. Use Freighter or another Stellar wallet set to Testnet; ask for test USDC in an issue.

## Demo

[Watch the one-minute demo](https://github.com/cropvane/cropvane-web/blob/main/docs/demo/cropvane-demo.mp4): a farmer buys a cover and is paid for a drought season, a provider funds the pool, and the admin page. The scripted season on testnet (below) runs the same steps on chain.

## Status

| Milestone | State |
| --- | --- |
| M0 bootstrap: workspace, constructors, CI | done |
| M1 contracts on testnet: full logic, tests, deploy script, scripted season | done |
| M2 oracle adapter, M3 web app (in their repos) | done |
| M4 Wave-ready: threat model, 26 Wave issues, [demo video](https://github.com/cropvane/cropvane-web/blob/main/docs/demo/cropvane-demo.mp4) | done |

What works now: everything in `SPEC.md`. Oracles report rainfall and the index finalizes the median once a quorum agrees. Providers fund the pool, farmers buy cover before the season starts, and anyone settles a policy after the season ends, which pays the drought or flood rate straight to the farmer. Admin transfer and time-locked upgrades work on all three contracts. See [`HANDOFF.md`](HANDOFF.md) for the current state and next step.

## On testnet

The contracts are deployed on Stellar testnet; their ids are in [`deployments/testnet.json`](deployments/testnet.json).

| Contract | Id | Deploy transaction | Ledger |
| --- | --- | --- | --- |
| `index` | [`CCTUCYF6…FORRQ`](https://stellar.expert/explorer/testnet/contract/CCTUCYF6ABAMA7JDDLT44F6I27O6PQCKUXSQNDOZ4INUDK7TLZHFORRQ) | [`f84d822e…`](https://stellar.expert/explorer/testnet/tx/f84d822ed5ae4771ecdf90f0c3f65cf354b470121286b26f24fc55102e0c4342) | [6,024,897](https://stellar.expert/explorer/testnet/ledger/6024897) |
| `pool` | [`CBNITB33…GX76N`](https://stellar.expert/explorer/testnet/contract/CBNITB33NZ3M7YLP5GB44IYEB76YZLCQDV33CEVXUT7AELAMNEVGX76N) | [`88e5800b…`](https://stellar.expert/explorer/testnet/tx/88e5800b854f8b7237f8ff20d5c03b3d3d326bbbd9556e3ae1a46ae36fbf60a6) | [6,024,905](https://stellar.expert/explorer/testnet/ledger/6024905) |
| `policy` | [`CBC4IS7E…OQI7E`](https://stellar.expert/explorer/testnet/contract/CBC4IS7EFMFIBRDNYMV4BFKQMP4P4NPXYQYL3PVQMALIF7VNCMXOQI7E) | [`f8be5a15…`](https://stellar.expert/explorer/testnet/tx/f8be5a156701650e8d5101fd969276537430ba20a36671b22f24705a0fae3b1e) | [6,024,913](https://stellar.expert/explorer/testnet/ledger/6024913) |

Network: Stellar testnet. Deployed on 2026-12-01 by [`GCIPMBP7…ART5TR`](https://stellar.expert/explorer/testnet/account/GCIPMBP7MQBGNQF24YYE6454XIBY7LJEWM3UGSD2R5LPJNXLIUART5TR), which is also the admin of all three contracts.

The pool asset is a test `USDC` issued by the admin, not Circle's USDC (see `docs/DECISIONS.md`).

A scripted season ran on 2026-12-01: a provider deposited 1,000 USDC, a farmer bought 100 USDC of cover for a 5 USDC premium, both oracles reported 200 mm (below the 300 mm drought trigger), and the [settlement](https://stellar.expert/explorer/testnet/tx/e510cf0e07d106dad7509af6594ab9e1df816e81e8fcf8f1c27bd04e42dd7f01) paid the farmer 50 USDC.

To deploy your own set and run a season (needs the Stellar CLI and network access; identities are generated and funded by Friendbot and stay in the CLI's key store):

```bash
scripts/deploy-testnet.sh   # builds, deploys, writes deployments/testnet.json
scripts/season-testnet.sh   # deposit, buy, oracle readings, settle; checks the payout
```

## Quick start

Requirements: [Rust via rustup](https://rustup.rs) and the [Stellar CLI](https://developers.stellar.org/docs/tools/cli) 28.1.0. `rust-toolchain.toml` makes rustup install Rust 1.100.0 with the `wasm32v1-none` target on first use.

```bash
git clone https://github.com/cropvane/cropvane-contracts.git
cd cropvane-contracts
cargo test                          # unit tests for every crate
cargo clippy --all-targets -- -D warnings
stellar contract build --locked     # wasm in target/wasm32v1-none/release/
python3 scripts/check-wasm-sizes.py # compare with size-budgets.json
```

On Windows without the Visual Studio C++ build tools, use the GNU toolchain for the same Rust version:

```powershell
rustup toolchain install 1.100.0-x86_64-pc-windows-gnu --target wasm32v1-none --component rustfmt --component clippy
$env:RUSTUP_TOOLCHAIN = "1.100.0-x86_64-pc-windows-gnu"
```

## Documents

| Document | What it holds |
| --- | --- |
| [`SPEC.md`](SPEC.md) | The contracts' public interface: the source of truth |
| [`docs/PRD.md`](docs/PRD.md) | What the product must do and for whom |
| [`docs/PROJECT_PLAN.md`](docs/PROJECT_PLAN.md) | Every CropVane repo, milestones and starter issues |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | How this repo fits into CropVane |
| [`docs/DECISIONS.md`](docs/DECISIONS.md) | Dated decisions |
| [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md) | What can go wrong across all three repos, and the open problems |
| [`docs/standards/`](docs/standards/) | Engineering standards shared by every CropVane repo |
| [`CONTRIBUTING.md`](CONTRIBUTING.md) | How to pick an issue and open a pull request |
| [`AGENTS.md`](AGENTS.md) | Rules for anyone, human or agent, changing this repo |

## Other CropVane repos

- [`cropvane-oracle-adapter`](https://github.com/cropvane/cropvane-oracle-adapter): rainfall data, oracle submissions and settlement keeper (TypeScript)
- [`cropvane-web`](https://github.com/cropvane/cropvane-web): farmer, liquidity-provider and admin app (Next.js)

## License

[Apache-2.0](LICENSE)
