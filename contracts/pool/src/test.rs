extern crate std;

use super::*;
use soroban_sdk::{
    testutils::{Address as _, Events as _, MockAuth, MockAuthInvoke},
    token::{StellarAssetClient, TokenClient},
    xdr::ScErrorType,
    Env, Error, Event as _, IntoVal,
};

const USDC: i128 = 10_000_000; // one unit with 7 decimals

struct Setup {
    env: Env,
    admin: Address,
    pool: LiquidityPoolClient<'static>,
    token: TokenClient<'static>,
    minter: StellarAssetClient<'static>,
}

fn setup() -> Setup {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let usdc = env.register_stellar_asset_contract_v2(Address::generate(&env));
    let id = env.register(LiquidityPool, (admin.clone(), usdc.address()));
    Setup {
        pool: LiquidityPoolClient::new(&env, &id),
        token: TokenClient::new(&env, &usdc.address()),
        minter: StellarAssetClient::new(&env, &usdc.address()),
        admin,
        env,
    }
}

fn funded(s: &Setup, amount: i128) -> Address {
    let who = Address::generate(&s.env);
    s.minter.mint(&who, &amount);
    who
}

fn assert_auth_failure<T: core::fmt::Debug, C: core::fmt::Debug>(
    result: Result<T, Result<Error, C>>,
) {
    match result {
        Err(Ok(error)) => assert!(
            !error.is_type(ScErrorType::Contract),
            "expected an auth failure, got {error:?}"
        ),
        other => panic!("expected an auth failure, got {other:?}"),
    }
}

#[test]
fn constructor_stores_admin_and_asset() {
    let s = setup();
    assert_eq!(s.pool.admin(), s.admin);
    assert_eq!(s.pool.asset(), s.token.address);
    assert_eq!(s.pool.policy_contract(), None);
    assert!(!s.pool.is_paused());
}

#[test]
fn set_policy_contract_links_once() {
    let s = setup();
    let policy = Address::generate(&s.env);

    s.pool.set_policy_contract(&policy);
    assert_eq!(
        s.env.events().all().filter_by_contract(&s.pool.address),
        std::vec![PolicyContractSet {
            policy: policy.clone()
        }
        .to_xdr(&s.env, &s.pool.address)]
    );
    assert_eq!(s.pool.policy_contract(), Some(policy));

    assert_eq!(
        s.pool.try_set_policy_contract(&Address::generate(&s.env)),
        Err(Ok(PoolError::PolicyContractAlreadySet.into()))
    );
}

#[test]
fn set_policy_contract_requires_the_admin() {
    let s = setup();
    let stranger = Address::generate(&s.env);
    let policy = Address::generate(&s.env);
    let result = s
        .pool
        .mock_auths(&[MockAuth {
            address: &stranger,
            invoke: &MockAuthInvoke {
                contract: &s.pool.address,
                fn_name: "set_policy_contract",
                args: (policy.clone(),).into_val(&s.env),
                sub_invokes: &[],
            },
        }])
        .try_set_policy_contract(&policy);
    assert_auth_failure(result);
}

#[test]
fn the_first_deposit_mints_one_share_per_unit() {
    let s = setup();
    let lp = funded(&s, 1_000 * USDC);

    let shares = s.pool.deposit(&lp, &(1_000 * USDC));

    assert_eq!(shares, 1_000 * USDC);
    assert_eq!(
        s.env.events().all().filter_by_contract(&s.pool.address),
        std::vec![Deposited {
            provider: lp.clone(),
            amount: 1_000 * USDC,
            shares,
        }
        .to_xdr(&s.env, &s.pool.address)]
    );
    assert_eq!(s.pool.shares_of(&lp), shares);
    assert_eq!(s.pool.total_assets(), 1_000 * USDC);
    assert_eq!(s.pool.total_shares(), shares);
    assert_eq!(s.pool.free_liquidity(), 1_000 * USDC);
    assert_eq!(s.token.balance(&lp), 0);
    assert_eq!(s.token.balance(&s.pool.address), 1_000 * USDC);
}

#[test]
fn later_deposits_mint_pro_rata() {
    let s = setup();
    let a = funded(&s, 600 * USDC);
    let b = funded(&s, 300 * USDC);
    s.pool.deposit(&a, &(600 * USDC));

    let shares = s.pool.deposit(&b, &(300 * USDC));

    assert_eq!(shares, 300 * USDC);
    assert_eq!(s.pool.total_shares(), 900 * USDC);
}

#[test]
fn tokens_sent_directly_do_not_change_the_share_price() {
    let s = setup();
    let a = funded(&s, 100 * USDC);
    s.pool.deposit(&a, &(100 * USDC));
    // A donation straight to the contract is not counted as pool assets.
    s.minter.mint(&s.pool.address, &(1_000_000 * USDC));

    let b = funded(&s, 100 * USDC);
    assert_eq!(s.pool.deposit(&b, &(100 * USDC)), 100 * USDC);
    assert_eq!(s.pool.total_assets(), 200 * USDC);
}

#[test]
fn deposit_rejects_zero_and_negative_amounts() {
    let s = setup();
    let lp = funded(&s, USDC);
    for amount in [0, -1] {
        assert_eq!(
            s.pool.try_deposit(&lp, &amount),
            Err(Ok(PoolError::InvalidAmount.into()))
        );
    }
}

#[test]
fn deposit_is_refused_while_paused() {
    let s = setup();
    let lp = funded(&s, USDC);
    s.pool.pause();
    assert_eq!(
        s.pool.try_deposit(&lp, &USDC),
        Err(Ok(PoolError::Paused.into()))
    );
}

#[test]
fn deposit_requires_the_provider() {
    let s = setup();
    let lp = funded(&s, USDC);
    let stranger = Address::generate(&s.env);
    let result = s
        .pool
        .mock_auths(&[MockAuth {
            address: &stranger,
            invoke: &MockAuthInvoke {
                contract: &s.pool.address,
                fn_name: "deposit",
                args: (lp.clone(), USDC).into_val(&s.env),
                sub_invokes: &[],
            },
        }])
        .try_deposit(&lp, &USDC);
    assert_auth_failure(result);
}

#[test]
fn withdraw_returns_the_value_of_the_shares() {
    let s = setup();
    let lp = funded(&s, 500 * USDC);
    let shares = s.pool.deposit(&lp, &(500 * USDC));

    let paid = s.pool.withdraw(&lp, &shares);

    assert_eq!(paid, 500 * USDC);
    assert_eq!(
        s.env.events().all().filter_by_contract(&s.pool.address),
        std::vec![Withdrawn {
            provider: lp.clone(),
            amount: paid,
            shares,
        }
        .to_xdr(&s.env, &s.pool.address)]
    );
    assert_eq!(s.token.balance(&lp), 500 * USDC);
    assert_eq!(s.pool.shares_of(&lp), 0);
    assert_eq!(s.pool.total_assets(), 0);
    assert_eq!(s.pool.total_shares(), 0);
}

#[test]
fn withdraw_rejects_zero_shares_and_more_than_held() {
    let s = setup();
    let lp = funded(&s, 10 * USDC);
    s.pool.deposit(&lp, &(10 * USDC));

    assert_eq!(
        s.pool.try_withdraw(&lp, &0),
        Err(Ok(PoolError::InvalidAmount.into()))
    );
    assert_eq!(
        s.pool.try_withdraw(&lp, &(10 * USDC + 1)),
        Err(Ok(PoolError::InsufficientShares.into()))
    );
}

#[test]
fn withdraw_still_works_while_paused() {
    let s = setup();
    let lp = funded(&s, 10 * USDC);
    let shares = s.pool.deposit(&lp, &(10 * USDC));
    s.pool.pause();

    assert_eq!(s.pool.withdraw(&lp, &shares), 10 * USDC);
}

#[test]
fn pause_and_unpause_toggle_and_name_the_admin() {
    let s = setup();
    s.pool.pause();
    assert_eq!(
        s.env.events().all().filter_by_contract(&s.pool.address),
        std::vec![Paused {
            by: s.admin.clone()
        }
        .to_xdr(&s.env, &s.pool.address)]
    );
    assert!(s.pool.is_paused());

    s.pool.unpause();
    assert_eq!(
        s.env.events().all().filter_by_contract(&s.pool.address),
        std::vec![Unpaused {
            by: s.admin.clone()
        }
        .to_xdr(&s.env, &s.pool.address)]
    );
    assert!(!s.pool.is_paused());
}

#[test]
fn pause_requires_the_admin() {
    let s = setup();
    let stranger = Address::generate(&s.env);
    let result = s
        .pool
        .mock_auths(&[MockAuth {
            address: &stranger,
            invoke: &MockAuthInvoke {
                contract: &s.pool.address,
                fn_name: "pause",
                args: ().into_val(&s.env),
                sub_invokes: &[],
            },
        }])
        .try_pause();
    assert_auth_failure(result);
    assert!(!s.pool.is_paused());
}
