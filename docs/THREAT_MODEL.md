# Threat model: CropVane

What can go wrong with farmers' cover and liquidity providers' money, who could make it go wrong, and what stops them or limits the damage. It covers the whole system: the `index`, `pool` and `policy` contracts (this repo), `cropvane-oracle-adapter` and `cropvane-web`. It is the one threat model for the project; the other repos link here.

Written at M4 (2026-12-03) against `SPEC.md`, `deployments/testnet.json`, `cropvane-oracle-adapter/docs/API.md` and `cropvane-web/docs/SCREENS.md`. Unaudited. Testnet only. Selling insurance is regulated in most countries; nothing here is legal advice.

## Assets

| Asset | Where it lives | Why it matters |
| --- | --- | --- |
| Pool liquidity | the pool contract's USDC balance, tracked as `TotalAssets` | Liquidity providers' money and the only source of payouts. |
| Reserved liquidity | `Reserved` in the pool | The maximum payout owed to unsettled policies. If it is not there when a season ends, farmers are not paid. |
| Finalized rainfall | `Final(region, period)` in the index | Decides every payout for that region and season, and can never be changed once set. |
| Product terms | `Product(id)` in the policy contract | Triggers, payouts and premium. Wrong terms misprice risk for every policy sold under them. |
| The admin key | one Stellar key, admin of all three contracts | Upgrades the code, registers oracles, creates products, pauses the pool. |
| Oracle keys | `ORACLE_SECRET_KEY` on each adapter instance | Each key is one reading per region and period. |
| The oracle databases | PostgreSQL behind each adapter | The raw daily rainfall behind every reading, for audit through `GET /readings`. |
| Farmers' and providers' wallet keys | their wallets (Freighter and others) | Each signs that person's purchases, deposits and withdrawals. |

## Actors

| Actor | What they can do legitimately |
| --- | --- |
| Farmer | Buy a policy before its season starts; receive the payout. |
| Liquidity provider | Deposit and withdraw free liquidity. |
| Admin | Create products, add and remove oracles, pause the pool, propose and execute upgrades after a 2-day delay, transfer admin. |
| Oracle operator | Run an adapter instance with one oracle key; submit one reading per region and period. |
| Anyone | Call `settle` on any policy once its season has ended and its index is final; read everything on chain and from the adapters' APIs. |
| Weather data provider | Open-Meteo and NASA POWER publish the daily rainfall the adapters read. |
| Outside attacker | No access to start with. |

## Trust assumptions

1. **The contract code is correct.** The admin can replace it after a 2-day time lock. Until M5 the admin is a single key, so in practice the admin is trusted with everything (see "Admin key").
2. **Fewer than `quorum` oracles lie or fail together.** The index accepts the first `quorum` readings for a pair and fixes their median for good. With the testnet setting `quorum = 2`, this assumption is weaker than it sounds (see "Oracle manipulation").
3. **The weather sources are roughly right.** CropVane insures an index, not a harvest. If both sources are wrong in the same direction, every policy for that region settles wrongly and no on-chain check can notice.
4. **The USDC issuer behaves.** The pool holds a Stellar Asset Contract token. An issuer that can freeze or claw back (Circle can, for USDC on mainnet) can lock or take the pool's balance whatever the contracts do. On testnet the issuer is the admin key.
5. **Stellar and the RPC are available and honest.** A dishonest RPC can lie to the web app and the adapters about state. It cannot forge signatures or change what the network accepts.

## Oracle manipulation

**The attack.** Someone controls what the index finalizes for a region and period, so that policies pay when they should not (draining the pool) or do not pay when they should (cheating farmers). They need oracle keys, the data an adapter reads, or the admin key.

**What one compromised oracle can do with `quorum = 2`:**
- Move the finalized value by half its own error. The median of two readings is their mean (`SPEC.md`, "Finalization"), so if the honest reading is 2,600 and the attacker submits 0, the index finalizes 1,300. That is below any realistic drought trigger. **One key is enough to trigger drought payouts.** A median only resists a single liar with three or more readings.
- Race the honest oracle. Readings after the quorum is reached are refused with `AlreadyFinalized`, so with more oracles than the quorum, whoever submits first decides. An attacker holding `quorum` keys does not need to wait for anyone.

**What it can do whatever the quorum:**
- Submit early. The index does not know when a period ends: `submit_reading` checks only that `observed_at` is not in the future and not older than `max_age_secs` (7 days on testnet). Oracles can finalize a season before it has ended, before the rain has fallen. The policy contract waits for `season_end` before settling, but by then the value is fixed.
- Submit any number. `rainfall_mm_x10` has no upper bound and no sanity check against other readings.
- Readings from a removed oracle still count. `remove_oracle` does not touch readings already stored, so a reading submitted just before removal can still help reach the quorum.

**What limits the damage:**
- Every reading is public: `reading_submitted` with the oracle, value and `observed_at`, and `readings(region, period)` lists them. Each adapter publishes the raw daily data behind its reading (`GET /readings/:region/:period`), so anyone can recompute it.
- The two adapters use different sources (Open-Meteo and NASA POWER) and separate keys and databases.
- The admin can remove a lying oracle while a pair is still open; `QuorumUnreachable` stops it removing so many that nothing can finalize.

**What is missing.** An odd quorum of three or more; a check that `observed_at` is after the period's end; bounds or a spread check between readings; a dispute window before a value becomes final. All are Wave issues. Until then, `quorum = 2` means CropVane is only as safe as the less secure of its two oracle keys.

**The data sources.** Both sources are reanalysis or interpolated models, not rain gauges in the farmer's field. Both could be wrong together: an outage that fills a gap with zeros, or a model change. The adapters refuse to submit a season with missing days (`cropvane-oracle-adapter/docs/DECISIONS.md`), which turns a source outage into a delay rather than a false drought. A source returning plausible but wrong numbers is not detected.

## Pool insolvency

**Can the pool owe more than it holds?** Not by design. `buy_policy` reserves the largest payout a policy can make before it succeeds, and `withdraw` pays only from `free_liquidity = TotalAssets - Reserved`. Every unsettled policy is fully collateralized, so even if every region triggers at once, the reserved liquidity covers every payout. `TotalAssets` is tracked internally, so tokens sent straight to the contract cannot move the share price (the first-depositor inflation attack). The full-season test in `contracts/policy/src/test.rs` checks that no token is created or lost.

What can still go wrong:

**Providers leaving before a loss.** The share price counts reserved liquidity at full value until a payout is made. A provider who sees a drought coming (from public readings, or the weather itself) can withdraw their free share at the old price before `settle` runs. The payout then falls only on the providers who stayed. This is a run on unrealized losses: it does not make the pool insolvent, but it is unfair to slower or less informed providers and rewards watching the index. A withdrawal delay, or a share price that marks open policies at their expected loss, would fix it.

**Farmers who know more than the price.** Sales close at `season_start`, and seasonal forecasts are public weeks before that. Farmers (or anyone posing as one, since anyone can buy) can buy cover only when a drought is forecast. Premiums set by the admin do not adjust to demand. This is adverse selection; the mitigation is closing sales earlier and limiting cover per product.

**A product whose outcome is already known.** `create_product` checks dates, triggers and percentages but not whether `Final(region, period)` already exists in the index. A product for a past period with future sale dates sells cover whose payout anyone can read in advance. Mistyping the period is enough to do this by accident.

**Correlated risk.** All policies for one region and period pay out together. One severe season can take most of the reserved liquidity, and providers cannot choose which products their money backs. This is the business, not a bug, but the pool page should say so.

**Storage expiry.** Persistent entries live 90 days and are extended when touched. A policy that is not read for longer than that (a long season with no activity) is archived. Anyone can restore it, and restoring is cheap, so this delays settlement rather than losing money, but the keeper must handle it.

**Rounding.** `bps_of` rounds down, so premiums and payouts lose at most one stroop each, in the pool's favour for premiums and against the farmer for payouts. Amounts so small that the premium or maximum payout rounds to 0 are refused with `InvalidAmount`.

## Admin key

The admin is one key. On testnet the same key is also the USDC issuer and the mint authority. It is the single largest risk in the system, which is why M5 makes it a multisig.

**What the admin can do at once, with no delay:**
- **Add oracles.** With `quorum = 2` and `MAX_ORACLES = 10`, the admin can add two keys it controls and finalize any value for any open pair. Combined with buying policies as a farmer, that drains the reserved liquidity. This is the shortest path from a stolen admin key to stolen funds.
- **Remove honest oracles**, down to the quorum.
- **Create products** with any terms that pass validation: a 0.01% premium for full cover, or a period already finalized (see above).
- **Pause the pool.** This stops deposits and new sales, but withdrawals of free liquidity always work.
- **Transfer admin.** This needs the new admin's signature too, so a typo cannot lose the role.

**What needs the 2-day time lock:** replacing any contract's code with `propose_upgrade` and then `execute_upgrade`. New code can do anything, including moving the pool's whole balance. During the delay `upgrade_proposed` is public, and providers can withdraw their free liquidity. They cannot withdraw reserved liquidity, and farmers can do nothing.

**What the admin cannot do:** change an existing product or policy, change a finalized index value, call `pay`, `reserve` or `release` (only the policy contract can), or change which policy contract the pool trusts once set.

**What is missing.** A time lock on oracle changes as long as the one on upgrades; a multisig admin (M5); monitoring that alerts providers to `oracle_added`, `upgrade_proposed` and `product_created` events.

## Other threats

| Threat | What happens | What limits it |
| --- | --- | --- |
| A stolen oracle key | That oracle's readings are the attacker's; with `quorum = 2` this is enough to trigger payouts (see above). | The admin removes the oracle; readings are public and checkable against `GET /readings`. Keys live only in the adapter's environment, never in the repo; gitleaks runs in CI. |
| The keeper stops | Ended policies stay unsettled and their reservations stay locked. | `settle` is open to anyone, and the web app's "My policies" page settles a policy with one click. Each adapter instance runs its own keeper. |
| An adapter's database is lost or altered | Its audit trail is gone; a submitted reading cannot be rechecked from that instance. | The other instance has its own database; the on-chain readings stay. Back up both. |
| Adapter API flooding | `GET /readings` and `/submissions` slow down. | 120 requests a minute per IP; `/submissions` is paginated. Readings submission does not depend on the API. |
| A phishing copy of the web app | Users sign transactions they did not mean to: approving a transfer to the attacker instead of buying cover. | Wallets show the contract and function before signing. The app's contract ids are fixed at build time. Nothing stops a clone; publish the official URL in the README. |
| A dishonest RPC | The web app shows wrong balances, terms or rainfall. | It cannot forge transactions: what the user signs is what the network checks. |
| A compromised npm dependency | Code in the web app or adapter does what the attacker wants, including asking wallets to sign other transactions. | Pinned lockfiles, `npm audit` in CI, overrides for advisories (`cropvane-web/docs/DECISIONS.md`). No CSP with script nonces yet. |
| Basis risk | A farmer loses a crop but the index does not trigger, or the reverse. | Not an attack, but the most likely way a farmer is let down. The product page says plainly that payouts follow the index, not the harvest. |

## Open problems

In order of how much they matter before mainnet:

1. **Quorum 2 is a mean, not a median.** Deploy with three or more oracles and an odd quorum, and refuse an even quorum in the constructor ([#3](https://github.com/cropvane/cropvane-contracts/issues/3)); a third data source makes three oracles possible ([oracle adapter #7](https://github.com/cropvane/cropvane-oracle-adapter/issues/7)).
2. **Oracles can finalize a season before it ends.** Tie periods to an end time in the index and refuse readings observed before it ([#4](https://github.com/cropvane/cropvane-contracts/issues/4)).
3. **Oracle registration has no time lock.** Give `add_oracle` the same delay as upgrades, so providers can react ([#5](https://github.com/cropvane/cropvane-contracts/issues/5)); the web app warns of pending upgrades ([web #9](https://github.com/cropvane/cropvane-web/issues/9)) and the adapter alerts on admin events ([oracle adapter #6](https://github.com/cropvane/cropvane-oracle-adapter/issues/6)).
4. **Single admin key.** A multisig, planned for M5, also as the USDC trust anchor on mainnet. Not a Wave issue: it needs the owner's keys.
5. **Providers can leave before a loss.** A withdrawal delay or loss-aware share price ([#11](https://github.com/cropvane/cropvane-contracts/issues/11)).
6. **Products for finalized periods.** `create_product` should refuse a (region, period) the index has already finalized ([#6](https://github.com/cropvane/cropvane-contracts/issues/6)).
7. **No dispute window.** A short delay between quorum and final, in which the admin or a third oracle can challenge an outlier. Not yet an issue: it needs a design discussion first.

Smaller fixes from this document are Wave issues too: a bound on readings ([#12](https://github.com/cropvane/cropvane-contracts/issues/12)), a cap on cover per product ([#14](https://github.com/cropvane/cropvane-contracts/issues/14)), restoring archived policies ([oracle adapter #5](https://github.com/cropvane/cropvane-oracle-adapter/issues/5)), divergence warnings between oracles ([oracle adapter #8](https://github.com/cropvane/cropvane-oracle-adapter/issues/8)), a Content-Security-Policy ([web #6](https://github.com/cropvane/cropvane-web/issues/6)) and per-region exposure on the pool page ([web #8](https://github.com/cropvane/cropvane-web/issues/8)).
