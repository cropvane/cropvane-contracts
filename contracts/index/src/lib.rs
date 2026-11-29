//! Rainfall index: registered oracles submit rainfall readings for a
//! (region, period) pair, and the value is finalized once a quorum agrees.
//!
//! See `SPEC.md`, section "`index` contract".
#![no_std]

use cropvane_types::{
    INSTANCE_EXTEND_TO, INSTANCE_THRESHOLD, MAX_ORACLES, PERSISTENT_EXTEND_TO, PERSISTENT_THRESHOLD,
};
use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, panic_with_error, Address,
    Env,
};

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Quorum,
    MaxAgeSecs,
    OracleCount,
    Oracle(Address),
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

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OracleAdded {
    #[topic]
    pub oracle: Address,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OracleRemoved {
    #[topic]
    pub oracle: Address,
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

fn admin(env: &Env) -> Address {
    read_instance(env, &DataKey::Admin)
}

fn oracle_count(env: &Env) -> u32 {
    env.storage()
        .instance()
        .get(&DataKey::OracleCount)
        .unwrap_or(0)
}

fn is_oracle(env: &Env, oracle: &Address) -> bool {
    let key = DataKey::Oracle(oracle.clone());
    let present = env.storage().persistent().has(&key);
    if present {
        env.storage()
            .persistent()
            .extend_ttl(&key, PERSISTENT_THRESHOLD, PERSISTENT_EXTEND_TO);
    }
    present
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
        admin(&env)
    }

    pub fn quorum(env: Env) -> u32 {
        read_instance(&env, &DataKey::Quorum)
    }

    pub fn max_age_secs(env: Env) -> u64 {
        read_instance(&env, &DataKey::MaxAgeSecs)
    }

    /// Registers an oracle that may submit readings.
    pub fn add_oracle(env: Env, oracle: Address) {
        admin(&env).require_auth();
        if is_oracle(&env, &oracle) {
            panic_with_error!(&env, IndexError::OracleExists);
        }
        let count = oracle_count(&env);
        if count >= MAX_ORACLES {
            panic_with_error!(&env, IndexError::TooManyOracles);
        }
        let key = DataKey::Oracle(oracle.clone());
        env.storage().persistent().set(&key, &true);
        env.storage()
            .persistent()
            .extend_ttl(&key, PERSISTENT_THRESHOLD, PERSISTENT_EXTEND_TO);
        env.storage()
            .instance()
            .set(&DataKey::OracleCount, &(count + 1));
        bump_instance(&env);
        OracleAdded { oracle }.publish(&env);
    }

    /// Removes an oracle. Refused if fewer oracles than the quorum would remain.
    pub fn remove_oracle(env: Env, oracle: Address) {
        admin(&env).require_auth();
        if !is_oracle(&env, &oracle) {
            panic_with_error!(&env, IndexError::OracleNotFound);
        }
        let quorum: u32 = read_instance(&env, &DataKey::Quorum);
        let remaining = oracle_count(&env) - 1;
        if remaining < quorum {
            panic_with_error!(&env, IndexError::QuorumUnreachable);
        }
        env.storage()
            .persistent()
            .remove(&DataKey::Oracle(oracle.clone()));
        env.storage()
            .instance()
            .set(&DataKey::OracleCount, &remaining);
        bump_instance(&env);
        OracleRemoved { oracle }.publish(&env);
    }

    pub fn is_oracle(env: Env, oracle: Address) -> bool {
        is_oracle(&env, &oracle)
    }

    pub fn oracle_count(env: Env) -> u32 {
        oracle_count(&env)
    }
}

#[cfg(test)]
mod test;
