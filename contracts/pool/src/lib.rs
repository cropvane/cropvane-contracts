//! Liquidity pool: providers deposit the pool's asset for shares, premiums
//! raise the value of every share, and payouts to farmers lower it.
//!
//! See `SPEC.md`, section "`pool` contract".
#![no_std]

use cropvane_types::{
    INSTANCE_EXTEND_TO, INSTANCE_THRESHOLD, PERSISTENT_EXTEND_TO, PERSISTENT_THRESHOLD,
};
use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, panic_with_error, token,
    Address, Env,
};

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Asset,
    PolicyContract,
    Paused,
    TotalAssets,
    TotalShares,
    Reserved,
    Shares(Address),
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
    PoolDepleted = 10,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PolicyContractSet {
    #[topic]
    pub policy: Address,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Deposited {
    #[topic]
    pub provider: Address,
    pub amount: i128,
    pub shares: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Withdrawn {
    #[topic]
    pub provider: Address,
    pub amount: i128,
    pub shares: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Paused {
    pub by: Address,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Unpaused {
    pub by: Address,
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

fn read_i128(env: &Env, key: &DataKey) -> i128 {
    env.storage().instance().get(key).unwrap_or(0)
}

fn admin(env: &Env) -> Address {
    read_address(env, &DataKey::Admin)
}

fn is_paused(env: &Env) -> bool {
    env.storage()
        .instance()
        .get(&DataKey::Paused)
        .unwrap_or(false)
}

fn shares_of(env: &Env, provider: &Address) -> i128 {
    let key = DataKey::Shares(provider.clone());
    let shares: Option<i128> = env.storage().persistent().get(&key);
    if shares.is_some() {
        env.storage()
            .persistent()
            .extend_ttl(&key, PERSISTENT_THRESHOLD, PERSISTENT_EXTEND_TO);
    }
    shares.unwrap_or(0)
}

fn write_shares(env: &Env, provider: &Address, shares: i128) {
    let key = DataKey::Shares(provider.clone());
    if shares == 0 {
        env.storage().persistent().remove(&key);
    } else {
        env.storage().persistent().set(&key, &shares);
        env.storage()
            .persistent()
            .extend_ttl(&key, PERSISTENT_THRESHOLD, PERSISTENT_EXTEND_TO);
    }
}

fn free_liquidity(env: &Env) -> i128 {
    read_i128(env, &DataKey::TotalAssets) - read_i128(env, &DataKey::Reserved)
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
        admin(&env)
    }

    pub fn asset(env: Env) -> Address {
        read_address(&env, &DataKey::Asset)
    }

    /// Links the policy contract, the only caller allowed to move reserves.
    /// Can be set once.
    pub fn set_policy_contract(env: Env, policy: Address) {
        admin(&env).require_auth();
        if env.storage().instance().has(&DataKey::PolicyContract) {
            panic_with_error!(&env, PoolError::PolicyContractAlreadySet);
        }
        env.storage()
            .instance()
            .set(&DataKey::PolicyContract, &policy);
        bump_instance(&env);
        PolicyContractSet { policy }.publish(&env);
    }

    /// Deposits `amount` of the pool asset and mints shares for it.
    pub fn deposit(env: Env, provider: Address, amount: i128) -> i128 {
        provider.require_auth();
        if is_paused(&env) {
            panic_with_error!(&env, PoolError::Paused);
        }
        if amount <= 0 {
            panic_with_error!(&env, PoolError::InvalidAmount);
        }
        let total_assets = read_i128(&env, &DataKey::TotalAssets);
        let total_shares = read_i128(&env, &DataKey::TotalShares);
        let shares = if total_shares == 0 {
            amount
        } else if total_assets == 0 {
            panic_with_error!(&env, PoolError::PoolDepleted)
        } else {
            amount
                .checked_mul(total_shares)
                .map(|value| value / total_assets)
                .unwrap_or_else(|| panic_with_error!(&env, PoolError::InvalidAmount))
        };
        if shares == 0 {
            panic_with_error!(&env, PoolError::InvalidAmount);
        }
        let new_assets = total_assets
            .checked_add(amount)
            .unwrap_or_else(|| panic_with_error!(&env, PoolError::InvalidAmount));

        token::TokenClient::new(&env, &read_address(&env, &DataKey::Asset)).transfer(
            &provider,
            env.current_contract_address(),
            &amount,
        );
        let storage = env.storage().instance();
        storage.set(&DataKey::TotalAssets, &new_assets);
        storage.set(&DataKey::TotalShares, &(total_shares + shares));
        write_shares(&env, &provider, shares_of(&env, &provider) + shares);
        bump_instance(&env);
        Deposited {
            provider,
            amount,
            shares,
        }
        .publish(&env);
        shares
    }

    /// Burns `shares` and pays out their value from free liquidity. Works
    /// while paused.
    pub fn withdraw(env: Env, provider: Address, shares: i128) -> i128 {
        provider.require_auth();
        if shares <= 0 {
            panic_with_error!(&env, PoolError::InvalidAmount);
        }
        let held = shares_of(&env, &provider);
        if held < shares {
            panic_with_error!(&env, PoolError::InsufficientShares);
        }
        let total_assets = read_i128(&env, &DataKey::TotalAssets);
        let total_shares = read_i128(&env, &DataKey::TotalShares);
        let amount = shares
            .checked_mul(total_assets)
            .map(|value| value / total_shares)
            .unwrap_or_else(|| panic_with_error!(&env, PoolError::InvalidAmount));
        if amount > free_liquidity(&env) {
            panic_with_error!(&env, PoolError::InsufficientFreeLiquidity);
        }

        let storage = env.storage().instance();
        storage.set(&DataKey::TotalAssets, &(total_assets - amount));
        storage.set(&DataKey::TotalShares, &(total_shares - shares));
        write_shares(&env, &provider, held - shares);
        bump_instance(&env);
        if amount > 0 {
            token::TokenClient::new(&env, &read_address(&env, &DataKey::Asset)).transfer(
                &env.current_contract_address(),
                &provider,
                &amount,
            );
        }
        Withdrawn {
            provider,
            amount,
            shares,
        }
        .publish(&env);
        amount
    }

    /// Stops deposits and new premiums. Withdrawals keep working.
    pub fn pause(env: Env) {
        let by = admin(&env);
        by.require_auth();
        env.storage().instance().set(&DataKey::Paused, &true);
        bump_instance(&env);
        Paused { by }.publish(&env);
    }

    pub fn unpause(env: Env) {
        let by = admin(&env);
        by.require_auth();
        env.storage().instance().set(&DataKey::Paused, &false);
        bump_instance(&env);
        Unpaused { by }.publish(&env);
    }

    pub fn total_assets(env: Env) -> i128 {
        read_i128(&env, &DataKey::TotalAssets)
    }

    pub fn total_shares(env: Env) -> i128 {
        read_i128(&env, &DataKey::TotalShares)
    }

    pub fn reserved(env: Env) -> i128 {
        read_i128(&env, &DataKey::Reserved)
    }

    pub fn free_liquidity(env: Env) -> i128 {
        free_liquidity(&env)
    }

    pub fn shares_of(env: Env, provider: Address) -> i128 {
        shares_of(&env, &provider)
    }

    pub fn is_paused(env: Env) -> bool {
        is_paused(&env)
    }

    pub fn policy_contract(env: Env) -> Option<Address> {
        env.storage().instance().get(&DataKey::PolicyContract)
    }
}

#[cfg(test)]
mod test;
