//! Products and policies: the admin defines rainfall-index products, farmers
//! buy policies before the season starts, and anyone settles a policy once the
//! season has ended and the index is final.
//!
//! See `SPEC.md`, section "`policy` contract".
#![no_std]

use cropvane_types::{
    BPS_DENOMINATOR, INSTANCE_EXTEND_TO, INSTANCE_THRESHOLD, PERSISTENT_EXTEND_TO,
    PERSISTENT_THRESHOLD,
};
use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, panic_with_error, Address,
    Env, Symbol,
};

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Index,
    Pool,
    Product(Symbol),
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

/// A rainfall cover for one region and season.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Product {
    pub id: Symbol,
    pub region: Symbol,
    pub period: u32,
    pub season_start: u64,
    pub season_end: u64,
    pub drought_trigger_mm_x10: u32,
    pub drought_payout_bps: u32,
    pub flood_trigger_mm_x10: u32,
    pub flood_payout_bps: u32,
    pub premium_bps: u32,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProductCreated {
    #[topic]
    pub id: Symbol,
    pub region: Symbol,
    pub period: u32,
    pub season_start: u64,
    pub season_end: u64,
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

fn admin(env: &Env) -> Address {
    read_address(env, &DataKey::Admin)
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

fn write_persistent<V: soroban_sdk::IntoVal<Env, soroban_sdk::Val>>(
    env: &Env,
    key: &DataKey,
    value: &V,
) {
    env.storage().persistent().set(key, value);
    env.storage()
        .persistent()
        .extend_ttl(key, PERSISTENT_THRESHOLD, PERSISTENT_EXTEND_TO);
}

fn valid_bps(bps: u32) -> bool {
    (1..=BPS_DENOMINATOR).contains(&bps)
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
        admin(&env)
    }

    pub fn index(env: Env) -> Address {
        read_address(&env, &DataKey::Index)
    }

    pub fn pool(env: Env) -> Address {
        read_address(&env, &DataKey::Pool)
    }

    /// Defines a product. Its season must start in the future, the drought
    /// trigger must be below the flood trigger, and every rate must be
    /// between 1 and 10,000 basis points.
    pub fn create_product(env: Env, product: Product) {
        admin(&env).require_auth();
        let key = DataKey::Product(product.id.clone());
        if env.storage().persistent().has(&key) {
            panic_with_error!(&env, PolicyError::ProductExists);
        }
        let valid = product.season_start > env.ledger().timestamp()
            && product.season_start < product.season_end
            && product.drought_trigger_mm_x10 < product.flood_trigger_mm_x10
            && valid_bps(product.drought_payout_bps)
            && valid_bps(product.flood_payout_bps)
            && valid_bps(product.premium_bps);
        if !valid {
            panic_with_error!(&env, PolicyError::InvalidProduct);
        }
        write_persistent(&env, &key, &product);
        bump_instance(&env);
        ProductCreated {
            id: product.id,
            region: product.region,
            period: product.period,
            season_start: product.season_start,
            season_end: product.season_end,
        }
        .publish(&env);
    }

    pub fn get_product(env: Env, id: Symbol) -> Option<Product> {
        read_persistent(&env, &DataKey::Product(id))
    }
}

#[cfg(test)]
mod test;
