//! Constants, types and helpers shared by the CropVane contracts.
//!
//! Every value here is part of the specification in `SPEC.md` ("Shared crate
//! `cropvane-types`"); change the specification first.
#![no_std]

use soroban_sdk::{contractclient, contracttype, Address, BytesN, Env, Symbol};

/// About one day of ledgers at Stellar's usual 5-second close time.
pub const DAY_IN_LEDGERS: u32 = 17_280;

/// Extend instance storage when fewer than this many ledgers of TTL remain.
pub const INSTANCE_THRESHOLD: u32 = 30 * DAY_IN_LEDGERS;
/// Extend instance storage up to this many ledgers of TTL.
pub const INSTANCE_EXTEND_TO: u32 = 90 * DAY_IN_LEDGERS;

/// Extend a persistent entry when fewer than this many ledgers of TTL remain.
pub const PERSISTENT_THRESHOLD: u32 = 30 * DAY_IN_LEDGERS;
/// Extend a persistent entry up to this many ledgers of TTL.
pub const PERSISTENT_EXTEND_TO: u32 = 90 * DAY_IN_LEDGERS;

/// Ledgers that must pass between proposing and executing an upgrade.
pub const UPGRADE_DELAY_LEDGERS: u32 = 2 * DAY_IN_LEDGERS;

// Each TTL window must extend past its own threshold, or every write would
// trigger another extension. Checked at compile time.
const _: () = assert!(INSTANCE_THRESHOLD < INSTANCE_EXTEND_TO);
const _: () = assert!(PERSISTENT_THRESHOLD < PERSISTENT_EXTEND_TO);

/// Basis-point denominator: 10,000 bps is 100%.
pub const BPS_DENOMINATOR: u32 = 10_000;

/// Most oracles the index contract accepts.
pub const MAX_ORACLES: u32 = 10;

/// `amount * bps / 10_000`, rounded down.
///
/// Returns `None` for a negative amount, for `bps` above 10,000, or on
/// overflow, so callers turn every bad input into their own typed error.
pub fn bps_of(amount: i128, bps: u32) -> Option<i128> {
    if amount < 0 || bps > BPS_DENOMINATOR {
        return None;
    }
    amount
        .checked_mul(i128::from(bps))?
        .checked_div(i128::from(BPS_DENOMINATOR))
}

/// The calls the policy contract makes on the rainfall index.
#[contractclient(name = "IndexClient")]
pub trait IndexInterface {
    /// The finalized rainfall for (`region`, `period`), once a quorum agreed.
    fn finalized(env: Env, region: Symbol, period: u32) -> Option<u32>;
}

/// The calls the policy contract makes on the liquidity pool.
#[contractclient(name = "PoolClient")]
pub trait PoolInterface {
    fn free_liquidity(env: Env) -> i128;
    fn receive_premium(env: Env, from: Address, amount: i128);
    fn reserve(env: Env, amount: i128);
    fn release(env: Env, amount: i128);
    fn pay(env: Env, to: Address, amount: i128);
}

/// An upgrade waiting for its time lock to pass.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PendingUpgrade {
    pub wasm_hash: BytesN<32>,
    pub executable_at_ledger: u32,
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn bps_of_takes_a_share_rounded_down() {
        assert_eq!(bps_of(10_000_000, 250), Some(250_000));
        assert_eq!(bps_of(999, 5_000), Some(499));
        assert_eq!(bps_of(1, 1), Some(0));
    }

    #[test]
    fn bps_of_accepts_the_edges() {
        assert_eq!(bps_of(0, 10_000), Some(0));
        assert_eq!(bps_of(123_456, 0), Some(0));
        assert_eq!(bps_of(123_456, 10_000), Some(123_456));
    }

    #[test]
    fn bps_of_rejects_bad_input() {
        assert_eq!(bps_of(-1, 100), None);
        assert_eq!(bps_of(100, 10_001), None);
        assert_eq!(bps_of(i128::MAX, 2), None);
    }
}
