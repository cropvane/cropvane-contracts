//! Liquidity pool: providers deposit the pool's asset for shares, premiums
//! raise the value of every share, and payouts to farmers lower it.
//!
//! See `SPEC.md`, section "`pool` contract".
#![no_std]

use cropvane_types::{
    PendingUpgrade, INSTANCE_EXTEND_TO, INSTANCE_THRESHOLD, PERSISTENT_EXTEND_TO,
    PERSISTENT_THRESHOLD, UPGRADE_DELAY_LEDGERS,
};
use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, panic_with_error, token,
    Address, BytesN, ContractExecutable, Env,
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
    PendingUpgrade,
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

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PremiumReceived {
    #[topic]
    pub from: Address,
    pub amount: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Reserved {
    pub amount: i128,
    pub total_reserved: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Released {
    pub amount: i128,
    pub total_reserved: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Paid {
    #[topic]
    pub to: Address,
    pub amount: i128,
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

/// Authenticates the linked policy contract: only it, as the direct caller,
/// satisfies `require_auth` on its own address.
fn require_policy(env: &Env) {
    let policy: Address = match env.storage().instance().get(&DataKey::PolicyContract) {
        Some(policy) => policy,
        None => panic_with_error!(env, PoolError::PolicyContractNotSet),
    };
    policy.require_auth();
}

fn require_positive(env: &Env, amount: i128) {
    if amount <= 0 {
        panic_with_error!(env, PoolError::InvalidAmount);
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

    /// Takes a policy premium from `from` into the pool, raising the value of
    /// every share. Policy contract only.
    pub fn receive_premium(env: Env, from: Address, amount: i128) {
        require_policy(&env);
        // The payer authorizes too; in production their signature on
        // `policy.buy_policy` covers this nested call.
        from.require_auth();
        if is_paused(&env) {
            panic_with_error!(&env, PoolError::Paused);
        }
        require_positive(&env, amount);
        let total_assets = read_i128(&env, &DataKey::TotalAssets)
            .checked_add(amount)
            .unwrap_or_else(|| panic_with_error!(&env, PoolError::InvalidAmount));
        token::TokenClient::new(&env, &read_address(&env, &DataKey::Asset)).transfer(
            &from,
            env.current_contract_address(),
            &amount,
        );
        env.storage()
            .instance()
            .set(&DataKey::TotalAssets, &total_assets);
        bump_instance(&env);
        PremiumReceived { from, amount }.publish(&env);
    }

    /// Sets aside `amount` of free liquidity for a policy's maximum payout.
    /// Policy contract only.
    pub fn reserve(env: Env, amount: i128) {
        require_policy(&env);
        require_positive(&env, amount);
        if amount > free_liquidity(&env) {
            panic_with_error!(&env, PoolError::InsufficientFreeLiquidity);
        }
        let total_reserved = read_i128(&env, &DataKey::Reserved) + amount;
        env.storage()
            .instance()
            .set(&DataKey::Reserved, &total_reserved);
        bump_instance(&env);
        Reserved {
            amount,
            total_reserved,
        }
        .publish(&env);
    }

    /// Returns `amount` of reserved liquidity to free liquidity. Policy
    /// contract only.
    pub fn release(env: Env, amount: i128) {
        require_policy(&env);
        require_positive(&env, amount);
        let reserved = read_i128(&env, &DataKey::Reserved);
        if amount > reserved {
            panic_with_error!(&env, PoolError::ExceedsReserved);
        }
        let total_reserved = reserved - amount;
        env.storage()
            .instance()
            .set(&DataKey::Reserved, &total_reserved);
        bump_instance(&env);
        Released {
            amount,
            total_reserved,
        }
        .publish(&env);
    }

    /// Pays `amount` of reserved liquidity to `to`, lowering the pool's
    /// assets. Policy contract only.
    pub fn pay(env: Env, to: Address, amount: i128) {
        require_policy(&env);
        require_positive(&env, amount);
        let reserved = read_i128(&env, &DataKey::Reserved);
        if amount > reserved {
            panic_with_error!(&env, PoolError::ExceedsReserved);
        }
        let storage = env.storage().instance();
        storage.set(&DataKey::Reserved, &(reserved - amount));
        storage.set(
            &DataKey::TotalAssets,
            &(read_i128(&env, &DataKey::TotalAssets) - amount),
        );
        bump_instance(&env);
        token::TokenClient::new(&env, &read_address(&env, &DataKey::Asset)).transfer(
            &env.current_contract_address(),
            &to,
            &amount,
        );
        Paid { to, amount }.publish(&env);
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
            None => panic_with_error!(&env, PoolError::UpgradeNotProposed),
        };
        if env.ledger().sequence() < pending.executable_at_ledger {
            panic_with_error!(&env, PoolError::UpgradeDelayNotElapsed);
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
            None => panic_with_error!(&env, PoolError::UpgradeNotProposed),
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
