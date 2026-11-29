//! Rainfall index: registered oracles submit rainfall readings for a
//! (region, period) pair, and the value is finalized once a quorum agrees.
//!
//! See `SPEC.md`, section "`index` contract".
#![no_std]

use cropvane_types::{INSTANCE_EXTEND_TO, INSTANCE_THRESHOLD, MAX_ORACLES};
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, panic_with_error, Address, Env,
};

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Quorum,
    MaxAgeSecs,
}

/// Errors of the index contract. Codes are fixed: append, never renumber.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum IndexError {
    InvalidConfig = 1,
    OracleExists = 2,
    OracleNotFound = 3,
    TooManyOracles = 4,
    QuorumUnreachable = 5,
    NotOracle = 6,
    FutureReading = 7,
    StaleReading = 8,
    DuplicateReading = 9,
    AlreadyFinalized = 10,
    UpgradeNotProposed = 11,
    UpgradeDelayNotElapsed = 12,
}

#[contract]
pub struct RainfallIndex;

fn bump_instance(env: &Env) {
    env.storage()
        .instance()
        .extend_ttl(INSTANCE_THRESHOLD, INSTANCE_EXTEND_TO);
}

fn read_instance<V: soroban_sdk::TryFromVal<Env, soroban_sdk::Val>>(env: &Env, key: &DataKey) -> V {
    env.storage()
        .instance()
        .get(key)
        .expect("set by the constructor")
}

#[contractimpl]
impl RainfallIndex {
    /// Creates the index. `quorum` readings finalize a period; readings older
    /// than `max_age_secs` are refused.
    pub fn __constructor(env: Env, admin: Address, quorum: u32, max_age_secs: u64) {
        if quorum == 0 || quorum > MAX_ORACLES || max_age_secs == 0 {
            panic_with_error!(&env, IndexError::InvalidConfig);
        }
        let storage = env.storage().instance();
        storage.set(&DataKey::Admin, &admin);
        storage.set(&DataKey::Quorum, &quorum);
        storage.set(&DataKey::MaxAgeSecs, &max_age_secs);
        bump_instance(&env);
    }

    pub fn admin(env: Env) -> Address {
        read_instance(&env, &DataKey::Admin)
    }

    pub fn quorum(env: Env) -> u32 {
        read_instance(&env, &DataKey::Quorum)
    }

    pub fn max_age_secs(env: Env) -> u64 {
        read_instance(&env, &DataKey::MaxAgeSecs)
    }
}

#[cfg(test)]
mod test;
