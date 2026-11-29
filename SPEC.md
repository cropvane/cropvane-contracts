# cropvane-contracts specification

The public surface of this repo. Change this file first, in its own commit, then the code, then the tests. Never renumber an error code or change an event's fields after a version is tagged.

Seeded from the CropVane project plan on 2026-11-28. Milestone M0 expands it with the exact types, storage keys and error codes; later milestones keep it in step with the code.

## Contracts (`cropvane-contracts`)



### `index` contract: rainfall readings

| Function | Auth | Errors | Event |
| --- | --- | --- | --- |
| `__constructor(admin, quorum: u32, max_age_secs: u64)` | none | | |
| `add_oracle(oracle)` / `remove_oracle(oracle)` | admin | `OracleExists`, `OracleNotFound` | `oracle_added {oracle}` / `oracle_removed {oracle}` |
| `submit_reading(oracle, region: Symbol, period: u32, rainfall_mm_x10: u32, observed_at: u64)` | oracle | `NotOracle`, `StaleReading`, `FutureReading`, `DuplicateReading` | `reading_submitted {region, period} oracle, rainfall_mm_x10` |
| `finalized(region, period) -> Option<u32>` | view | | |

A period's value is finalized when `quorum` oracles have submitted; the finalized value is the median of their readings. Emits `reading_finalized {region, period} rainfall_mm_x10`.

### `pool` contract: liquidity

| Function | Auth | Errors | Event |
| --- | --- | --- | --- |
| `__constructor(admin, asset: Address)` | none | | |
| `deposit(provider, amount) -> shares` | provider | `InvalidAmount`, `Paused` | `deposited {provider} amount, shares` |
| `withdraw(provider, shares) -> amount` | provider | `InsufficientShares`, `InsufficientFreeLiquidity` | `withdrawn {provider} amount, shares` |
| `reserve(policy_contract, amount)` | policy contract | `NotPolicyContract`, `InsufficientFreeLiquidity` | `reserved amount` |
| `release(amount)` / `pay(to, amount)` | policy contract | `NotPolicyContract` | `released amount` / `paid {to} amount` |
| `free_liquidity()`, `total_assets()`, `shares_of(provider)` | view | | |

Shares are minted pro rata to total assets. Reserved liquidity (maximum payout of active policies) cannot be withdrawn.

### `policy` contract: products and policies

| Function | Auth | Errors | Event |
| --- | --- | --- | --- |
| `create_product(id: Symbol, region, season_start, season_end, drought_trigger_mm_x10, drought_payout_bps, flood_trigger_mm_x10, flood_payout_bps, premium_bps)` | admin | `ProductExists`, `InvalidProduct` | `product_created {id}` |
| `buy_policy(farmer, product: Symbol, sum_insured) -> policy_id: u64` | farmer | `ProductNotFound`, `SaleClosed`, `InvalidAmount`, `InsufficientFreeLiquidity` | `policy_bought {policy_id, farmer} product, sum_insured, premium` |
| `settle(policy_id)` | anyone | `PolicyNotFound`, `SeasonNotEnded`, `IndexNotFinal`, `AlreadySettled` | `policy_settled {policy_id} payout` |
| `get_policy(policy_id)`, `get_product(id)` | view | | |

Rules: sales close at `season_start`. Premium = `sum_insured * premium_bps / 10000`, paid into the pool. On purchase the pool reserves the maximum payout. On settlement, drought pays if finalized rainfall is below the drought trigger, flood pays if above the flood trigger, otherwise nothing; the unused reservation is released.
