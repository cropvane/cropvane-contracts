//! Products and policies: the admin defines rainfall-index products, farmers
//! buy policies before the season starts, and anyone settles a policy once the
//! season has ended and the index is final.
//!
//! See `SPEC.md`, section "`policy` contract".
#![no_std]

use cropvane_types::{INSTANCE_EXTEND_TO, INSTANCE_THRESHOLD};
use soroban_sdk::{contract, contracterror, contractimpl, contracttype, Address, Env};

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Index,
    Pool,
}

/// Errors of the policy contract. Codes are fixed: append, never renumber.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum PolicyError {
    ProductExists = 1,
    InvalidProduct = 2,
    ProductNotFound = 3,
    SaleClosed = 4,
    InvalidAmount = 5,
    InsufficientFreeLiquidity = 6,
    PolicyNotFound = 7,
    SeasonNotEnded = 8,
    IndexNotFinal = 9,
    AlreadySettled = 10,
    UpgradeNotProposed = 11,
    UpgradeDelayNotElapsed = 12,
}

#[contract]
pub struct PolicyBook;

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
impl PolicyBook {
    /// Creates the policy book, linked to the rainfall `index` and the
    /// liquidity `pool` it settles against.
    pub fn __constructor(env: Env, admin: Address, index: Address, pool: Address) {
        let storage = env.storage().instance();
        storage.set(&DataKey::Admin, &admin);
        storage.set(&DataKey::Index, &index);
        storage.set(&DataKey::Pool, &pool);
        bump_instance(&env);
    }

    pub fn admin(env: Env) -> Address {
        read_address(&env, &DataKey::Admin)
    }

    pub fn index(env: Env) -> Address {
        read_address(&env, &DataKey::Index)
    }

    pub fn pool(env: Env) -> Address {
        read_address(&env, &DataKey::Pool)
    }
}

#[cfg(test)]
mod test;
