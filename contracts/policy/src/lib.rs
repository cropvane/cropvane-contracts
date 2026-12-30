//! Products and policies: the admin defines rainfall-index products, farmers
//! buy policies before the season starts, and anyone settles a policy once the
//! season has ended and the index is final.
//!
//! See `SPEC.md`, section "`policy` contract".
#![no_std]

use cropvane_types::{
    bps_of, IndexClient, PendingUpgrade, PoolClient, BPS_DENOMINATOR, INSTANCE_EXTEND_TO,
    INSTANCE_THRESHOLD, PERSISTENT_EXTEND_TO, PERSISTENT_THRESHOLD, UPGRADE_DELAY_LEDGERS,
};
use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, panic_with_error, Address,
    BytesN, ContractExecutable, Env, Symbol,
};

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Index,
    Pool,
    NextPolicyId,
    Product(Symbol),
    Policy(u64),
    PendingUpgrade,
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
    IndexAlreadyFinal = 13,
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

/// One farmer's cover under a product.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Policy {
    pub id: u64,
    pub farmer: Address,
    pub product: Symbol,
    pub sum_insured: i128,
    pub premium: i128,
    pub max_payout: i128,
    pub bought_at: u64,
    pub settled: bool,
    pub payout: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PolicyBought {
    #[topic]
    pub policy_id: u64,
    #[topic]
    pub farmer: Address,
    pub product: Symbol,
    pub sum_insured: i128,
    pub premium: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PolicySettled {
    #[topic]
    pub policy_id: u64,
    #[topic]
    pub farmer: Address,
    pub rainfall_mm_x10: u32,
    pub payout: i128,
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
            None => panic_with_error!(&env, PolicyError::UpgradeNotProposed),
        };
        if env.ledger().sequence() < pending.executable_at_ledger {
            panic_with_error!(&env, PolicyError::UpgradeDelayNotElapsed);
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
            None => panic_with_error!(&env, PolicyError::UpgradeNotProposed),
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

    /// Sells `farmer` a cover of `sum_insured` under `product` before its
    /// season starts, and only while the index has no final value for it. The premium moves from the farmer to the pool, and the
    /// pool reserves the largest payout the policy can make.
    pub fn buy_policy(env: Env, farmer: Address, product: Symbol, sum_insured: i128) -> u64 {
        farmer.require_auth();
        let product: Product = match read_persistent(&env, &DataKey::Product(product)) {
            Some(product) => product,
            None => panic_with_error!(&env, PolicyError::ProductNotFound),
        };
        let now = env.ledger().timestamp();
        if now >= product.season_start {
            panic_with_error!(&env, PolicyError::SaleClosed);
        }
        // Cover is not sold once the outcome is known.
        let index = IndexClient::new(&env, &read_address(&env, &DataKey::Index));
        if index.finalized(&product.region, &product.period).is_some() {
            panic_with_error!(&env, PolicyError::IndexAlreadyFinal);
        }
        if sum_insured <= 0 {
            panic_with_error!(&env, PolicyError::InvalidAmount);
        }
        let max_bps = product.drought_payout_bps.max(product.flood_payout_bps);
        let (premium, max_payout) = match (
            bps_of(sum_insured, product.premium_bps),
            bps_of(sum_insured, max_bps),
        ) {
            (Some(premium), Some(max_payout)) if premium > 0 && max_payout > 0 => {
                (premium, max_payout)
            }
            _ => panic_with_error!(&env, PolicyError::InvalidAmount),
        };
        let pool = PoolClient::new(&env, &read_address(&env, &DataKey::Pool));
        if pool.free_liquidity() < max_payout {
            panic_with_error!(&env, PolicyError::InsufficientFreeLiquidity);
        }
        pool.receive_premium(&farmer, &premium);
        pool.reserve(&max_payout);

        let id: u64 = env
            .storage()
            .instance()
            .get(&DataKey::NextPolicyId)
            .unwrap_or(1);
        write_persistent(
            &env,
            &DataKey::Policy(id),
            &Policy {
                id,
                farmer: farmer.clone(),
                product: product.id.clone(),
                sum_insured,
                premium,
                max_payout,
                bought_at: now,
                settled: false,
                payout: 0,
            },
        );
        env.storage()
            .instance()
            .set(&DataKey::NextPolicyId, &(id + 1));
        bump_instance(&env);
        PolicyBought {
            policy_id: id,
            farmer,
            product: product.id,
            sum_insured,
            premium,
        }
        .publish(&env);
        id
    }

    pub fn get_policy(env: Env, id: u64) -> Option<Policy> {
        read_persistent(&env, &DataKey::Policy(id))
    }

    /// Settles a policy once its season has ended and the index has a final
    /// rainfall value for it. Anyone can call this. The pool pays the farmer
    /// the drought or flood payout, if any, and releases the rest of the
    /// policy's reserve.
    pub fn settle(env: Env, policy_id: u64) {
        let key = DataKey::Policy(policy_id);
        let mut policy: Policy = match read_persistent(&env, &key) {
            Some(policy) => policy,
            None => panic_with_error!(&env, PolicyError::PolicyNotFound),
        };
        if policy.settled {
            panic_with_error!(&env, PolicyError::AlreadySettled);
        }
        let product: Product = read_persistent(&env, &DataKey::Product(policy.product.clone()))
            .expect("a policy's product is never removed");
        if env.ledger().timestamp() < product.season_end {
            panic_with_error!(&env, PolicyError::SeasonNotEnded);
        }
        let index = IndexClient::new(&env, &read_address(&env, &DataKey::Index));
        let rainfall_mm_x10 = match index.finalized(&product.region, &product.period) {
            Some(rainfall) => rainfall,
            None => panic_with_error!(&env, PolicyError::IndexNotFinal),
        };

        let payout_bps = if rainfall_mm_x10 < product.drought_trigger_mm_x10 {
            product.drought_payout_bps
        } else if rainfall_mm_x10 > product.flood_trigger_mm_x10 {
            product.flood_payout_bps
        } else {
            0
        };
        // Never above max_payout, which used the larger of the two rates.
        let payout = bps_of(policy.sum_insured, payout_bps).unwrap_or(0);

        policy.settled = true;
        policy.payout = payout;
        write_persistent(&env, &key, &policy);
        bump_instance(&env);

        let pool = PoolClient::new(&env, &read_address(&env, &DataKey::Pool));
        if payout > 0 {
            pool.pay(&policy.farmer, &payout);
        }
        let unused = policy.max_payout - payout;
        if unused > 0 {
            pool.release(&unused);
        }
        PolicySettled {
            policy_id,
            farmer: policy.farmer,
            rainfall_mm_x10,
            payout,
        }
        .publish(&env);
    }
}

#[cfg(test)]
mod test;
