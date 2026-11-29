# Architecture: cropvane-contracts

How this repo fits into CropVane and how it is built inside. Update it in the same pull request as any change that adds a component, a dependency between repos, or a trust boundary.

## The project as a whole

```mermaid
flowchart LR
  Farmer[Farmer wallet] -->|buy_policy| Policy
  LP[Liquidity provider] -->|deposit / withdraw| Pool
  Oracle1[Oracle adapter A] -->|submit_reading| Index
  Oracle2[Oracle adapter B] -->|submit_reading| Index
  Policy -->|reserve / pay| Pool
  Policy -->|read index| Index
  Keeper[Settlement keeper] -->|settle| Policy
  Web[cropvane-web] --> Policy
  Web --> Pool
```

| Repo | What it is |
| --- | --- |
| [`cropvane-contracts`](https://github.com/cropvane/cropvane-contracts) | Soroban smart contracts (Rust) |
| [`cropvane-oracle-adapter`](https://github.com/cropvane/cropvane-oracle-adapter) | TypeScript service (Fastify, PostgreSQL) |
| [`cropvane-web`](https://github.com/cropvane/cropvane-web) | Web front end (Next.js, TypeScript) |

This repo: **cropvane-contracts** (Soroban smart contracts (Rust)).

## Inside this repo

| Component | Path | Responsibility |
| --- | --- | --- |
| `cropvane-types` | `crates/types` | TTL windows, upgrade delay, `MAX_ORACLES`, `bps_of`, `PendingUpgrade`; shared by every contract |
| `index` (`RainfallIndex`) | `contracts/index` | Oracle registry and rainfall readings per (region, period); median at quorum |
| `pool` (`LiquidityPool`) | `contracts/pool` | Provider shares, premiums, reserved liquidity and payouts in the pool asset |
| `policy` (`PolicyBook`) | `contracts/policy` | Products, policy sales and settlement; the only caller allowed to move pool reserves |
| Size budgets | `size-budgets.json`, `scripts/check-wasm-sizes.py` | Fail CI when a contract's wasm grows past its budget |
| CI | `.github/workflows/ci.yml`, `.github/actions/` | Pinned toolchain and Stellar CLI; fmt, clippy, build, size, tests, coverage, audit, secret scan |

## Data flow

Filled in at M1: step by step for the main flow, naming which component does each step.

## Trust boundaries

| Boundary | What crosses it | How it is checked |
| --- | --- | --- |
| User wallet to contract | signed invocation | `require_auth` on the acting address |
| Oracle to `index` | rainfall readings | registered oracle, freshness window, one reading per oracle per pair, median of a quorum |
| `policy` to `pool` | premium, reserve, release, pay | `require_auth` on the stored policy address, which only the policy contract itself satisfies |
| Admin to every contract | configuration, upgrades | admin `require_auth`; upgrades wait `UPGRADE_DELAY_LEDGERS` after being proposed |
| Anyone to `policy.settle` | settlement trigger | no auth needed: the outcome depends only on the stored policy and the finalized index |

## State

| Where | What is stored | Who can change it |
| --- | --- | --- |
| `index` instance storage | admin, quorum, maximum age, oracle count, pending upgrade | admin |
| `index` persistent storage | oracle flags, readings per pair, finalized values | admin (oracles); oracles (readings); finalized values never change |
| `pool` instance storage | admin, asset, policy contract, paused flag, total assets, total shares, reserved | admin (config, pause); providers (deposits, withdrawals); policy contract (premiums, reserves, payouts) |
| `pool` persistent storage | shares per provider | the provider (deposit, withdraw) |
| `policy` instance storage | admin, index and pool addresses, next policy id | admin; buyers (next id) |
| `policy` persistent storage | products, policies | admin (products); farmers (buy); anyone (settle) |

## External dependencies

| Dependency | Used for | What happens if it is down |
| --- | --- | --- |
| Stellar RPC (testnet) | reads, simulation, submission | to be filled in at M1 |

## Deployment

Testnet only until the mainnet milestone. Contract ids are recorded in `deployments/testnet.json` in the contracts repo.
