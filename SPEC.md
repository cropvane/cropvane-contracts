# cropvane-contracts specification

The public surface of this repo. Change this file first, in its own commit, then the code, then the tests. Never renumber an error code or change an event's fields after a version is tagged; append instead.

The **M** column says which milestone implements each function. Everything in this file is the agreed design; anything not yet implemented is marked with its milestone.

## Build and versions

| Item | Version |
| --- | --- |
| Rust | 1.100.0, pinned in `rust-toolchain.toml` |
| soroban-sdk | 29.0.1 (workspace dependency) |
| Target | `wasm32v1-none` |
| Stellar CLI | 28.1.0 (`stellar contract build`) |

## Units

| Quantity | Type | Unit |
| --- | --- | --- |
| Token amounts | `i128` | the asset's smallest unit (7 decimals for Stellar assets: 1 USDC = 10,000,000) |
| Rainfall | `u32` | tenths of a millimetre (`rainfall_mm_x10`; 300 mm = 3000) |
| Percentages (payouts, premiums) | `u32` basis points | 10,000 = 100% |
| Pool shares | `i128` | units of ownership of the pool; the first deposit mints one share per token unit |
| Time | `u64` | seconds since the Unix epoch, from `env.ledger().timestamp()` |
| Upgrade delay | `u32` | ledgers, from `env.ledger().sequence()` |

## Shared crate `cropvane-types`

| Item | Value or shape | Purpose |
| --- | --- | --- |
| `DAY_IN_LEDGERS` | 17,280 | about one day at 5-second ledgers |
| `INSTANCE_THRESHOLD` / `INSTANCE_EXTEND_TO` | 30 / 90 days in ledgers | instance storage TTL |
| `PERSISTENT_THRESHOLD` / `PERSISTENT_EXTEND_TO` | 30 / 90 days in ledgers | persistent storage TTL |
| `UPGRADE_DELAY_LEDGERS` | 34,560 (about 2 days) | time lock between proposing and executing an upgrade |
| `BPS_DENOMINATOR` | 10,000 | basis-point denominator |
| `MAX_ORACLES` | 10 | most oracles the index contract accepts |
| `bps_of(amount: i128, bps: u32) -> Option<i128>` | `amount * bps / 10000`, rounded down, `None` on overflow or negative input | every percentage calculation |
| `PendingUpgrade { wasm_hash: BytesN<32>, executable_at_ledger: u32 }` | contract type | stored by every contract's upgrade flow |

## Functions every contract has

| Function | Auth | Errors | Event | M |
| --- | --- | --- | --- | --- |
| `admin() -> Address` | view | | | M0 |
| `transfer_admin(new_admin)` | current admin and `new_admin` | | `admin_transferred {new_admin}` | M1 |
| `propose_upgrade(wasm_hash: BytesN<32>)` | admin | | `upgrade_proposed {wasm_hash} executable_at_ledger` | M1 |
| `execute_upgrade()` | admin | `UpgradeNotProposed`, `UpgradeDelayNotElapsed` | `upgrade_executed {wasm_hash}` | M1 |
| `cancel_upgrade()` | admin | `UpgradeNotProposed` | `upgrade_cancelled {wasm_hash}` | M1 |
| `pending_upgrade() -> Option<PendingUpgrade>` | view | | | M1 |

`execute_upgrade` installs the wasm with `env.deployer().update_current_contract(ContractExecutable::Wasm(hash))` once `env.ledger().sequence() >= executable_at_ledger`. A new proposal replaces a pending one and restarts the delay.

## `index` contract: rainfall readings

Collects rainfall readings from registered oracles for a (region, period) pair and fixes one value once enough oracles agree.

### Storage

| Key | Storage | Value |
| --- | --- | --- |
| `Admin` | instance | `Address` |
| `Quorum` | instance | `u32`, readings needed to finalize |
| `MaxAgeSecs` | instance | `u64`, oldest reading accepted |
| `OracleCount` | instance | `u32` |
| `PendingUpgrade` | instance | `PendingUpgrade` |
| `Oracle(Address)` | persistent | `bool` (present means registered) |
| `Readings(Symbol, u32)` | persistent | `Vec<Reading>`, at most `MAX_ORACLES` entries, for (region, period) |
| `Final(Symbol, u32)` | persistent | `u32`, the finalized rainfall |

`Reading { oracle: Address, rainfall_mm_x10: u32, observed_at: u64 }`

### Functions

| Function | Auth | Errors | Event | M |
| --- | --- | --- | --- | --- |
| `__constructor(admin, quorum: u32, max_age_secs: u64)` | none | `InvalidConfig` (quorum is 0 or above `MAX_ORACLES`, or `max_age_secs` is 0) | | M0 |
| `quorum() -> u32`, `max_age_secs() -> u64` | view | | | M0 |
| `add_oracle(oracle)` | admin | `OracleExists`, `TooManyOracles` | `oracle_added {oracle}` | M1 |
| `remove_oracle(oracle)` | admin | `OracleNotFound`, `QuorumUnreachable` (fewer oracles than the quorum would remain) | `oracle_removed {oracle}` | M1 |
| `is_oracle(oracle) -> bool`, `oracle_count() -> u32` | view | | | M1 |
| `submit_reading(oracle, region: Symbol, period: u32, rainfall_mm_x10: u32, observed_at: u64)` | oracle | `NotOracle`, `FutureReading` (`observed_at` after now), `StaleReading` (older than `max_age_secs`), `DuplicateReading` (this oracle already submitted for the pair), `AlreadyFinalized` | `reading_submitted {region, period} oracle, rainfall_mm_x10, observed_at`; and `reading_finalized {region, period} rainfall_mm_x10, readings` when this reading reaches the quorum | M1 |
| `finalized(region, period) -> Option<u32>` | view | | | M1 |
| `readings(region, period) -> Vec<Reading>` | view | | | M1 |

Finalization: when the number of readings for a pair reaches `quorum`, the finalized value is the median of those readings. With an even count it is the mean of the two middle values, rounded down. A finalized value never changes.

### Errors (`IndexError`)

| Code | Name |
| --- | --- |
| 1 | `InvalidConfig` |
| 2 | `OracleExists` |
| 3 | `OracleNotFound` |
| 4 | `TooManyOracles` |
| 5 | `QuorumUnreachable` |
| 6 | `NotOracle` |
| 7 | `FutureReading` |
| 8 | `StaleReading` |
| 9 | `DuplicateReading` |
| 10 | `AlreadyFinalized` |
| 11 | `UpgradeNotProposed` |
| 12 | `UpgradeDelayNotElapsed` |

## `pool` contract: liquidity

Holds the liquidity that backs policies. Liquidity providers own shares of it; premiums raise the value of every share; payouts lower it.

### Storage

| Key | Storage | Value |
| --- | --- | --- |
| `Admin` | instance | `Address` |
| `Asset` | instance | `Address`, the Stellar Asset Contract of the pool's token (USDC) |
| `PolicyContract` | instance | `Address`, set once |
| `Paused` | instance | `bool` |
| `TotalAssets` | instance | `i128`, tracked internally, never read from the token balance |
| `TotalShares` | instance | `i128` |
| `Reserved` | instance | `i128`, maximum payout of unsettled policies |
| `PendingUpgrade` | instance | `PendingUpgrade` |
| `Shares(Address)` | persistent | `i128` |

Total assets are tracked internally rather than read from the token balance, so tokens sent directly to the contract cannot change the share price (this blocks the share-inflation attack on the first depositor).

### Functions

| Function | Auth | Errors | Event | M |
| --- | --- | --- | --- | --- |
| `__constructor(admin, asset: Address)` | none | | | M0 |
| `asset() -> Address` | view | | | M0 |
| `set_policy_contract(policy: Address)` | admin | `PolicyContractAlreadySet` | `policy_contract_set {policy}` | M1 |
| `deposit(provider, amount) -> i128` (shares minted) | provider | `InvalidAmount` (amount ≤ 0, or too small to mint a share), `Paused`, `PoolDepleted` | `deposited {provider} amount, shares` | M1 |
| `withdraw(provider, shares) -> i128` (amount paid) | provider | `InvalidAmount`, `InsufficientShares`, `InsufficientFreeLiquidity` | `withdrawn {provider} amount, shares` | M1 |
| `receive_premium(from, amount)` | policy contract (and `from` through the policy call) | `PolicyContractNotSet`, `InvalidAmount` | `premium_received {from} amount` | M1 |
| `reserve(amount)` | policy contract | `PolicyContractNotSet`, `InvalidAmount`, `InsufficientFreeLiquidity` | `reserved amount, total_reserved` | M1 |
| `release(amount)` | policy contract | `PolicyContractNotSet`, `InvalidAmount`, `ExceedsReserved` | `released amount, total_reserved` | M1 |
| `pay(to, amount)` | policy contract | `PolicyContractNotSet`, `InvalidAmount`, `ExceedsReserved` | `paid {to} amount` | M1 |
| `pause()` / `unpause()` | admin | | `paused {by}` / `unpaused {by}` (`by` is the admin) | M1 |
| `total_assets()`, `total_shares()`, `reserved()`, `free_liquidity()`, `shares_of(provider)`, `is_paused()`, `policy_contract()` | view | | | M1 |

Rules:

- `deposit` mints `amount` shares when `TotalShares` is 0, otherwise `amount * TotalShares / TotalAssets`, rounded down. If payouts have reduced `TotalAssets` to 0 while shares still exist, deposits are refused with `PoolDepleted`: no fair share price exists, and new money would otherwise be shared with holders of worthless shares.
- `withdraw` pays `shares * TotalAssets / TotalShares`, rounded down, and only up to `free_liquidity() = TotalAssets - Reserved`.
- A paused pool refuses deposits and new premiums, but withdrawals of free liquidity always work.
- `pay` lowers both `Reserved` and `TotalAssets` by `amount` and transfers it; `release` lowers only `Reserved`.
- The policy contract is authenticated with `require_auth()` on the stored policy address, which the host satisfies only when that contract is the direct caller.

### Errors (`PoolError`)

| Code | Name |
| --- | --- |
| 1 | `InvalidAmount` |
| 2 | `Paused` |
| 3 | `InsufficientShares` |
| 4 | `InsufficientFreeLiquidity` |
| 5 | `PolicyContractNotSet` |
| 6 | `PolicyContractAlreadySet` |
| 7 | `ExceedsReserved` |
| 8 | `UpgradeNotProposed` |
| 9 | `UpgradeDelayNotElapsed` |
| 10 | `PoolDepleted` |

## `policy` contract: products and policies

Defines insurance products and sells policies against them; settles each policy from the index once its season has ended.

### Storage

| Key | Storage | Value |
| --- | --- | --- |
| `Admin` | instance | `Address` |
| `Index` | instance | `Address` of the index contract |
| `Pool` | instance | `Address` of the pool contract |
| `NextPolicyId` | instance | `u64`, starts at 1 |
| `PendingUpgrade` | instance | `PendingUpgrade` |
| `Product(Symbol)` | persistent | `Product` |
| `Policy(u64)` | persistent | `Policy` |

```
Product {
  id: Symbol, region: Symbol, period: u32,
  season_start: u64, season_end: u64,
  drought_trigger_mm_x10: u32, drought_payout_bps: u32,
  flood_trigger_mm_x10: u32, flood_payout_bps: u32,
  premium_bps: u32,
}

Policy {
  id: u64, farmer: Address, product: Symbol,
  sum_insured: i128, premium: i128, max_payout: i128,
  bought_at: u64, settled: bool, payout: i128,
}
```

### Functions

| Function | Auth | Errors | Event | M |
| --- | --- | --- | --- | --- |
| `__constructor(admin, index: Address, pool: Address)` | none | | | M0 |
| `index() -> Address`, `pool() -> Address` | view | | | M0 |
| `create_product(product: Product)` | admin | `ProductExists`, `InvalidProduct` | `product_created {id} region, period, season_start, season_end` | M1 |
| `buy_policy(farmer, product: Symbol, sum_insured: i128) -> u64` | farmer | `ProductNotFound`, `SaleClosed`, `IndexAlreadyFinal`, `InvalidAmount`, `InsufficientFreeLiquidity` | `policy_bought {policy_id, farmer} product, sum_insured, premium` | M1 |
| `settle(policy_id: u64)` | anyone | `PolicyNotFound`, `SeasonNotEnded`, `IndexNotFinal`, `AlreadySettled` | `policy_settled {policy_id, farmer} rainfall_mm_x10, payout` | M1 |
| `get_product(id) -> Option<Product>`, `get_policy(id) -> Option<Policy>` | view | | | M1 |

Rules:

- `create_product` accepts a product only if `season_start` is in the future, `season_start < season_end`, `drought_trigger_mm_x10 < flood_trigger_mm_x10`, both payout values are 1 to 10,000 bps and `premium_bps` is 1 to 10,000 bps. Otherwise `InvalidProduct`.
- `buy_policy` is open while `now < season_start` (else `SaleClosed`) and while the index has no finalized value for the product's (region, period) (else `IndexAlreadyFinal`), so cover cannot be bought once the outcome is known. `premium = bps_of(sum_insured, premium_bps)` and `max_payout = bps_of(sum_insured, max(drought_payout_bps, flood_payout_bps))`; both must be above 0 (else `InvalidAmount`). The pool's free liquidity must cover `max_payout` (else `InsufficientFreeLiquidity`). The premium moves from the farmer to the pool through `pool.receive_premium`, then the pool reserves `max_payout`.
- `settle` works once `now >= season_end` and the index has a finalized value for the product's (region, period). Payout is `bps_of(sum_insured, drought_payout_bps)` if rainfall is below the drought trigger, `bps_of(sum_insured, flood_payout_bps)` if above the flood trigger, otherwise 0. The pool pays the payout to the farmer and releases the rest of `max_payout`.

### Errors (`PolicyError`)

| Code | Name |
| --- | --- |
| 1 | `ProductExists` |
| 2 | `InvalidProduct` |
| 3 | `ProductNotFound` |
| 4 | `SaleClosed` |
| 5 | `InvalidAmount` |
| 6 | `InsufficientFreeLiquidity` |
| 7 | `PolicyNotFound` |
| 8 | `SeasonNotEnded` |
| 9 | `IndexNotFinal` |
| 10 | `AlreadySettled` |
| 11 | `UpgradeNotProposed` |
| 12 | `UpgradeDelayNotElapsed` |
| 13 | `IndexAlreadyFinal` |

## Deployment order

1. `index` with its admin, quorum and maximum reading age.
2. `pool` with its admin and the USDC Stellar Asset Contract address.
3. `policy` with its admin and the two addresses above.
4. `pool.set_policy_contract(policy)`.
5. `index.add_oracle(...)` for each oracle.

The deploy script writes every contract id to `deployments/testnet.json`.
