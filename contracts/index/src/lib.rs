//! Rainfall index: registered oracles submit rainfall readings for a
//! (region, period) pair, and the value is finalized once a quorum agrees.
//!
//! See `SPEC.md`, section "`index` contract".
#![no_std]

use cropvane_types::{
    PendingUpgrade, INSTANCE_EXTEND_TO, INSTANCE_THRESHOLD, MAX_ORACLES, PERSISTENT_EXTEND_TO,
    PERSISTENT_THRESHOLD, UPGRADE_DELAY_LEDGERS,
};
use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, panic_with_error, Address,
    BytesN, ContractExecutable, Env, Symbol, Vec,
};

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Quorum,
    MaxAgeSecs,
    OracleCount,
    Oracle(Address),
    Readings(Symbol, u32),
    Final(Symbol, u32),
    PendingUpgrade,
}

/// One oracle's reading for a (region, period) pair.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Reading {
    pub oracle: Address,
    pub rainfall_mm_x10: u32,
    pub observed_at: u64,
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

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadingSubmitted {
    #[topic]
    pub region: Symbol,
    #[topic]
    pub period: u32,
    pub oracle: Address,
    pub rainfall_mm_x10: u32,
    pub observed_at: u64,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadingFinalized {
    #[topic]
    pub region: Symbol,
    #[topic]
    pub period: u32,
    pub rainfall_mm_x10: u32,
    pub readings: u32,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdminTransferred {
    #[topic]
    pub new_admin: Address,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpgradeProposed {
    #[topic]
    pub wasm_hash: BytesN<32>,
    pub executable_at_ledger: u32,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpgradeExecuted {
    #[topic]
    pub wasm_hash: BytesN<32>,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpgradeCancelled {
    #[topic]
    pub wasm_hash: BytesN<32>,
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

fn read_persistent<V: soroban_sdk::TryFromVal<Env, soroban_sdk::Val>>(
    env: &Env,
    key: &DataKey,
) -> Option<V> {
    let value = env.storage().persistent().get(key);
    if value.is_some() {
        env.storage()
            .persistent()
            .extend_ttl(key, PERSISTENT_THRESHOLD, PERSISTENT_EXTEND_TO);
    }
    value
}

/// Median of the readings; the mean of the two middle values, rounded down,
/// for an even count. `readings` holds at most `MAX_ORACLES` entries.
fn median(readings: &Vec<Reading>) -> u32 {
    let mut values = [0u32; MAX_ORACLES as usize];
    let count = readings.len() as usize;
    for (slot, reading) in values.iter_mut().zip(readings.iter()) {
        *slot = reading.rainfall_mm_x10;
    }
    let sorted = &mut values[..count];
    sorted.sort_unstable();
    let middle = count / 2;
    if count % 2 == 1 {
        sorted[middle]
    } else {
        // Sum in u64 so two large readings cannot overflow.
        ((u64::from(sorted[middle - 1]) + u64::from(sorted[middle])) / 2) as u32
    }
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

    /// Records `oracle`'s rainfall for (`region`, `period`). The reading that
    /// reaches the quorum finalizes the pair with the median of all readings.
    pub fn submit_reading(
        env: Env,
        oracle: Address,
        region: Symbol,
        period: u32,
        rainfall_mm_x10: u32,
        observed_at: u64,
    ) {
        oracle.require_auth();
        if !is_oracle(&env, &oracle) {
            panic_with_error!(&env, IndexError::NotOracle);
        }
        let now = env.ledger().timestamp();
        if observed_at > now {
            panic_with_error!(&env, IndexError::FutureReading);
        }
        let max_age: u64 = read_instance(&env, &DataKey::MaxAgeSecs);
        if now - observed_at > max_age {
            panic_with_error!(&env, IndexError::StaleReading);
        }
        let final_key = DataKey::Final(region.clone(), period);
        if env.storage().persistent().has(&final_key) {
            panic_with_error!(&env, IndexError::AlreadyFinalized);
        }
        let readings_key = DataKey::Readings(region.clone(), period);
        let mut readings: Vec<Reading> =
            read_persistent(&env, &readings_key).unwrap_or_else(|| Vec::new(&env));
        if readings.iter().any(|reading| reading.oracle == oracle) {
            panic_with_error!(&env, IndexError::DuplicateReading);
        }
        readings.push_back(Reading {
            oracle: oracle.clone(),
            rainfall_mm_x10,
            observed_at,
        });
        env.storage().persistent().set(&readings_key, &readings);
        env.storage().persistent().extend_ttl(
            &readings_key,
            PERSISTENT_THRESHOLD,
            PERSISTENT_EXTEND_TO,
        );

        ReadingSubmitted {
            region: region.clone(),
            period,
            oracle,
            rainfall_mm_x10,
            observed_at,
        }
        .publish(&env);

        let quorum: u32 = read_instance(&env, &DataKey::Quorum);
        if readings.len() >= quorum {
            let value = median(&readings);
            env.storage().persistent().set(&final_key, &value);
            env.storage().persistent().extend_ttl(
                &final_key,
                PERSISTENT_THRESHOLD,
                PERSISTENT_EXTEND_TO,
            );
            ReadingFinalized {
                region,
                period,
                rainfall_mm_x10: value,
                readings: readings.len(),
            }
            .publish(&env);
        }
        bump_instance(&env);
    }

    /// Hands the admin role to `new_admin`; both must sign.
    pub fn transfer_admin(env: Env, new_admin: Address) {
        admin(&env).require_auth();
        new_admin.require_auth();
        env.storage().instance().set(&DataKey::Admin, &new_admin);
        bump_instance(&env);
        AdminTransferred { new_admin }.publish(&env);
    }

    /// Proposes installing `wasm_hash` after `UPGRADE_DELAY_LEDGERS`. A new
    /// proposal replaces a pending one and restarts the delay.
    pub fn propose_upgrade(env: Env, wasm_hash: BytesN<32>) {
        admin(&env).require_auth();
        let executable_at_ledger = env
            .ledger()
            .sequence()
            .saturating_add(UPGRADE_DELAY_LEDGERS);
        env.storage().instance().set(
            &DataKey::PendingUpgrade,
            &PendingUpgrade {
                wasm_hash: wasm_hash.clone(),
                executable_at_ledger,
            },
        );
        bump_instance(&env);
        UpgradeProposed {
            wasm_hash,
            executable_at_ledger,
        }
        .publish(&env);
    }

    /// Installs the pending upgrade once its delay has passed.
    pub fn execute_upgrade(env: Env) {
        admin(&env).require_auth();
        let pending: PendingUpgrade = match env.storage().instance().get(&DataKey::PendingUpgrade) {
            Some(pending) => pending,
            None => panic_with_error!(&env, IndexError::UpgradeNotProposed),
        };
        if env.ledger().sequence() < pending.executable_at_ledger {
            panic_with_error!(&env, IndexError::UpgradeDelayNotElapsed);
        }
        env.storage().instance().remove(&DataKey::PendingUpgrade);
        bump_instance(&env);
        UpgradeExecuted {
            wasm_hash: pending.wasm_hash.clone(),
        }
        .publish(&env);
        env.deployer()
            .update_current_contract(ContractExecutable::Wasm(pending.wasm_hash));
    }

    /// Withdraws the pending upgrade.
    pub fn cancel_upgrade(env: Env) {
        admin(&env).require_auth();
        let pending: PendingUpgrade = match env.storage().instance().get(&DataKey::PendingUpgrade) {
            Some(pending) => pending,
            None => panic_with_error!(&env, IndexError::UpgradeNotProposed),
        };
        env.storage().instance().remove(&DataKey::PendingUpgrade);
        bump_instance(&env);
        UpgradeCancelled {
            wasm_hash: pending.wasm_hash,
        }
        .publish(&env);
    }

    pub fn pending_upgrade(env: Env) -> Option<PendingUpgrade> {
        env.storage().instance().get(&DataKey::PendingUpgrade)
    }

    /// The finalized rainfall for (`region`, `period`), once a quorum agreed.
    pub fn finalized(env: Env, region: Symbol, period: u32) -> Option<u32> {
        read_persistent(&env, &DataKey::Final(region, period))
    }

    /// Every reading submitted for (`region`, `period`), in submission order.
    pub fn readings(env: Env, region: Symbol, period: u32) -> Vec<Reading> {
        read_persistent(&env, &DataKey::Readings(region, period)).unwrap_or_else(|| Vec::new(&env))
    }
}

#[cfg(test)]
mod test;
