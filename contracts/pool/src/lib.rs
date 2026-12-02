//! Liquidity pool: providers deposit the pool's asset for shares, premiums
//! raise the value of every share, and payouts to farmers lower it.
//!
//! See `SPEC.md`, section "`pool` contract".
#![no_std]

use cropvane_types::{INSTANCE_EXTEND_TO, INSTANCE_THRESHOLD};
use soroban_sdk::{contract, contracterror, contractimpl, contracttype, Address, Env};

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Asset,
}

/// Errors of the pool contract. Codes are fixed: append, never renumber.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum PoolError {
    InvalidAmount = 1,
    Paused = 2,
    InsufficientShares = 3,
    InsufficientFreeLiquidity = 4,
    PolicyContractNotSet = 5,
    PolicyContractAlreadySet = 6,
    ExceedsReserved = 7,
    UpgradeNotProposed = 8,
    UpgradeDelayNotElapsed = 9,
}

#[contract]
pub struct LiquidityPool;

fn bump_instance(env: &Env) {
    env.storage()
        .instance()
        .extend_ttl(INSTANCE_THRESHOLD, INSTANCE_EXTEND_TO);
}

fn read_address(env: &Env, key: &DataKey) -> Address {
    env.storage()
        .instance()
        .get(key)
        .expect("set by the constructor")
}

#[contractimpl]
impl LiquidityPool {
    /// Creates the pool for `asset`, the Stellar Asset Contract of its token.
    pub fn __constructor(env: Env, admin: Address, asset: Address) {
        let storage = env.storage().instance();
        storage.set(&DataKey::Admin, &admin);
        storage.set(&DataKey::Asset, &asset);
        bump_instance(&env);
    }

    pub fn admin(env: Env) -> Address {
        read_address(&env, &DataKey::Admin)
    }

    pub fn asset(env: Env) -> Address {
        read_address(&env, &DataKey::Asset)
    }
}

#[cfg(test)]
mod test;
