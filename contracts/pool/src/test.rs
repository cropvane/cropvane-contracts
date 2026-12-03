extern crate std;

use super::*;
use soroban_sdk::{
    testutils::{Address as _, Events as _, Ledger as _, MockAuth, MockAuthInvoke},
    token::{StellarAssetClient, TokenClient},
    xdr::ScErrorType,
    Bytes, BytesN, Env, Error, Event as _, IntoVal,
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

/// A pool with a linked policy address and `liquidity` deposited by one LP.
fn with_policy(liquidity: i128) -> (Setup, Address, Address) {
    let s = setup();
    let policy = Address::generate(&s.env);
    s.pool.set_policy_contract(&policy);
    let lp = funded(&s, liquidity);
    if liquidity > 0 {
        s.pool.deposit(&lp, &liquidity);
    }
    (s, policy, lp)
}

#[test]
fn a_premium_raises_the_value_of_every_share() {
    let (s, _policy, lp) = with_policy(1_000 * USDC);
    let farmer = funded(&s, 100 * USDC);

    s.pool.receive_premium(&farmer, &(100 * USDC));

    assert_eq!(
        s.env.events().all().filter_by_contract(&s.pool.address),
        std::vec![PremiumReceived {
            from: farmer.clone(),
            amount: 100 * USDC,
        }
        .to_xdr(&s.env, &s.pool.address)]
    );
    assert_eq!(s.token.balance(&farmer), 0);
    assert_eq!(s.pool.total_assets(), 1_100 * USDC);
    // A newcomer pays the higher share price...
    let late = funded(&s, 1_100 * USDC);
    assert_eq!(s.pool.deposit(&late, &(1_100 * USDC)), 1_000 * USDC);
    // ...and the first provider takes the premium out with their shares.
    assert_eq!(s.pool.withdraw(&lp, &(1_000 * USDC)), 1_100 * USDC);
}

#[test]
fn receive_premium_needs_a_linked_policy_contract() {
    let s = setup();
    let farmer = funded(&s, USDC);
    assert_eq!(
        s.pool.try_receive_premium(&farmer, &USDC),
        Err(Ok(PoolError::PolicyContractNotSet.into()))
    );
}

#[test]
fn receive_premium_rejects_bad_amounts_and_a_paused_pool() {
    let (s, _policy, _lp) = with_policy(10 * USDC);
    let farmer = funded(&s, USDC);
    assert_eq!(
        s.pool.try_receive_premium(&farmer, &0),
        Err(Ok(PoolError::InvalidAmount.into()))
    );
    s.pool.pause();
    assert_eq!(
        s.pool.try_receive_premium(&farmer, &USDC),
        Err(Ok(PoolError::Paused.into()))
    );
}

#[test]
fn only_the_policy_contract_can_move_reserves() {
    let (s, _policy, _lp) = with_policy(10 * USDC);
    let stranger = Address::generate(&s.env);
    let result = s
        .pool
        .mock_auths(&[MockAuth {
            address: &stranger,
            invoke: &MockAuthInvoke {
                contract: &s.pool.address,
                fn_name: "reserve",
                args: (USDC,).into_val(&s.env),
                sub_invokes: &[],
            },
        }])
        .try_reserve(&USDC);
    assert_auth_failure(result);
    assert_eq!(s.pool.reserved(), 0);
}

#[test]
fn reserve_locks_free_liquidity() {
    let (s, _policy, lp) = with_policy(100 * USDC);

    s.pool.reserve(&(60 * USDC));

    assert_eq!(
        s.env.events().all().filter_by_contract(&s.pool.address),
        std::vec![Reserved {
            amount: 60 * USDC,
            total_reserved: 60 * USDC,
        }
        .to_xdr(&s.env, &s.pool.address)]
    );
    assert_eq!(s.pool.free_liquidity(), 40 * USDC);
    // Reserved liquidity cannot be withdrawn.
    assert_eq!(
        s.pool.try_withdraw(&lp, &(50 * USDC)),
        Err(Ok(PoolError::InsufficientFreeLiquidity.into()))
    );
    assert_eq!(s.pool.withdraw(&lp, &(40 * USDC)), 40 * USDC);
}

#[test]
fn reserve_rejects_more_than_free_liquidity_and_bad_amounts() {
    let (s, _policy, _lp) = with_policy(100 * USDC);
    assert_eq!(
        s.pool.try_reserve(&(100 * USDC + 1)),
        Err(Ok(PoolError::InsufficientFreeLiquidity.into()))
    );
    assert_eq!(
        s.pool.try_reserve(&-1),
        Err(Ok(PoolError::InvalidAmount.into()))
    );
}

#[test]
fn release_returns_liquidity_and_refuses_more_than_reserved() {
    let (s, _policy, _lp) = with_policy(100 * USDC);
    s.pool.reserve(&(60 * USDC));

    s.pool.release(&(20 * USDC));
    assert_eq!(
        s.env.events().all().filter_by_contract(&s.pool.address),
        std::vec![Released {
            amount: 20 * USDC,
            total_reserved: 40 * USDC,
        }
        .to_xdr(&s.env, &s.pool.address)]
    );
    assert_eq!(s.pool.free_liquidity(), 60 * USDC);

    assert_eq!(
        s.pool.try_release(&(40 * USDC + 1)),
        Err(Ok(PoolError::ExceedsReserved.into()))
    );
    assert_eq!(
        s.pool.try_release(&0),
        Err(Ok(PoolError::InvalidAmount.into()))
    );
}

#[test]
fn pay_sends_reserved_funds_and_lowers_assets() {
    let (s, _policy, _lp) = with_policy(100 * USDC);
    let farmer = Address::generate(&s.env);
    s.pool.reserve(&(50 * USDC));

    s.pool.pay(&farmer, &(30 * USDC));

    assert_eq!(
        s.env.events().all().filter_by_contract(&s.pool.address),
        std::vec![Paid {
            to: farmer.clone(),
            amount: 30 * USDC,
        }
        .to_xdr(&s.env, &s.pool.address)]
    );
    assert_eq!(s.token.balance(&farmer), 30 * USDC);
    assert_eq!(s.pool.total_assets(), 70 * USDC);
    assert_eq!(s.pool.reserved(), 20 * USDC);
    assert_eq!(s.token.balance(&s.pool.address), s.pool.total_assets());

    assert_eq!(
        s.pool.try_pay(&farmer, &(20 * USDC + 1)),
        Err(Ok(PoolError::ExceedsReserved.into()))
    );
    assert_eq!(
        s.pool.try_pay(&farmer, &0),
        Err(Ok(PoolError::InvalidAmount.into()))
    );
}

#[test]
fn a_fully_paid_out_pool_refuses_new_deposits() {
    let (s, _policy, lp) = with_policy(100 * USDC);
    s.pool.reserve(&(100 * USDC));
    s.pool.pay(&Address::generate(&s.env), &(100 * USDC));
    assert_eq!(s.pool.total_assets(), 0);
    assert_eq!(s.pool.shares_of(&lp), 100 * USDC);

    let newcomer = funded(&s, USDC);
    assert_eq!(
        s.pool.try_deposit(&newcomer, &USDC),
        Err(Ok(PoolError::PoolDepleted.into()))
    );
}

#[test]
fn tracked_assets_match_the_token_balance_through_a_full_cycle() {
    let (s, _policy, lp) = with_policy(500 * USDC);
    let farmer = funded(&s, 25 * USDC);
    s.pool.receive_premium(&farmer, &(25 * USDC));
    s.pool.reserve(&(200 * USDC));
    s.pool.pay(&farmer, &(120 * USDC));
    s.pool.release(&(80 * USDC));
    let shares = s.pool.shares_of(&lp);
    s.pool.withdraw(&lp, &shares);

    assert_eq!(s.pool.total_assets(), 0);
    assert_eq!(s.token.balance(&s.pool.address), 0);
    // Nothing was created or lost: everything minted ended with the two parties.
    assert_eq!(
        s.token.balance(&lp) + s.token.balance(&farmer),
        500 * USDC + 25 * USDC
    );
}

#[test]
fn receive_premium_requires_the_payer_as_well_as_the_policy() {
    let (s, policy, _lp) = with_policy(10 * USDC);
    let farmer = funded(&s, USDC);
    // Only the policy contract signs; the farmer did not authorize the payment.
    let result = s
        .pool
        .mock_auths(&[MockAuth {
            address: &policy,
            invoke: &MockAuthInvoke {
                contract: &s.pool.address,
                fn_name: "receive_premium",
                args: (farmer.clone(), USDC).into_val(&s.env),
                sub_invokes: &[],
            },
        }])
        .try_receive_premium(&farmer, &USDC);
    assert_auth_failure(result);
    assert_eq!(s.token.balance(&farmer), USDC);
}

/// The pool wasm as built at M0, used as an upgrade target.
const M0_WASM: &[u8] = include_bytes!("../../../testdata/m0_pool.wasm");

#[test]
fn transfer_admin_needs_both_admins_and_moves_the_role() {
    let s = setup();
    let new_admin = Address::generate(&s.env);

    s.pool.transfer_admin(&new_admin);

    let signers: std::vec::Vec<Address> = s.env.auths().into_iter().map(|auth| auth.0).collect();
    assert!(signers.contains(&s.admin) && signers.contains(&new_admin));
    assert_eq!(s.pool.admin(), new_admin);
}

#[test]
fn an_upgrade_runs_only_after_its_delay() {
    let s = setup();
    s.env.ledger().set_sequence_number(1_000);
    let hash = s
        .env
        .deployer()
        .upload_contract_wasm(Bytes::from_slice(&s.env, M0_WASM));

    s.pool.propose_upgrade(&hash);
    let pending = s.pool.pending_upgrade().unwrap();
    assert_eq!(pending.wasm_hash, hash);
    assert_eq!(pending.executable_at_ledger, 1_000 + UPGRADE_DELAY_LEDGERS);

    s.env
        .ledger()
        .set_sequence_number(1_000 + UPGRADE_DELAY_LEDGERS - 1);
    assert_eq!(
        s.pool.try_execute_upgrade(),
        Err(Ok(PoolError::UpgradeDelayNotElapsed.into()))
    );

    s.env
        .ledger()
        .set_sequence_number(1_000 + UPGRADE_DELAY_LEDGERS);
    s.pool.execute_upgrade();
    // The upgraded (M0) code still serves the stored configuration.
    assert_eq!(s.pool.admin(), s.admin);
    assert_eq!(s.pool.asset(), s.token.address);
}

#[test]
fn execute_and_cancel_without_a_proposal_fail() {
    let s = setup();
    assert_eq!(
        s.pool.try_execute_upgrade(),
        Err(Ok(PoolError::UpgradeNotProposed.into()))
    );
    assert_eq!(
        s.pool.try_cancel_upgrade(),
        Err(Ok(PoolError::UpgradeNotProposed.into()))
    );
}

#[test]
fn cancel_upgrade_clears_the_proposal() {
    let s = setup();
    let hash = BytesN::from_array(&s.env, &[7; 32]);
    s.pool.propose_upgrade(&hash);

    s.pool.cancel_upgrade();

    assert_eq!(
        s.env.events().all().filter_by_contract(&s.pool.address),
        std::vec![UpgradeCancelled { wasm_hash: hash }.to_xdr(&s.env, &s.pool.address)]
    );
    assert_eq!(s.pool.pending_upgrade(), None);
}

#[test]
fn propose_upgrade_requires_the_admin() {
    let s = setup();
    let stranger = Address::generate(&s.env);
    let hash = BytesN::from_array(&s.env, &[7; 32]);
    let result = s
        .pool
        .mock_auths(&[MockAuth {
            address: &stranger,
            invoke: &MockAuthInvoke {
                contract: &s.pool.address,
                fn_name: "propose_upgrade",
                args: (hash.clone(),).into_val(&s.env),
                sub_invokes: &[],
            },
        }])
        .try_propose_upgrade(&hash);
    assert_auth_failure(result);
    assert_eq!(s.pool.pending_upgrade(), None);
}
