extern crate std;

use super::*;
use cropvane_index::{RainfallIndex, RainfallIndexClient};
use cropvane_pool::{LiquidityPool, LiquidityPoolClient};
use soroban_sdk::{
    testutils::{Address as _, Events as _, Ledger as _, MockAuth, MockAuthInvoke},
    token::{StellarAssetClient, TokenClient},
    xdr::ScErrorType,
    Env, Error, Event as _, IntoVal, Symbol,
};

/// "Now" in every test: 1 February 2026, 00:00 UTC.
const NOW: u64 = 1_769_904_000;
const DAY: u64 = 86_400;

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

/// The Machakos long-rains example from the home page: season in 30 days,
/// 92 days long; pays 50% under 300 mm and 30% over 900 mm; 5% premium.
fn machakos(env: &Env) -> Product {
    Product {
        id: Symbol::new(env, "MACHAK_LR26"),
        region: Symbol::new(env, "KE_MACHAK"),
        period: 202601,
        season_start: NOW + 30 * DAY,
        season_end: NOW + 122 * DAY,
        drought_trigger_mm_x10: 3000,
        drought_payout_bps: 5000,
        flood_trigger_mm_x10: 9000,
        flood_payout_bps: 3000,
        premium_bps: 500,
    }
}

#[test]
fn constructor_stores_admin_index_and_pool() {
    let env = Env::default();
    let admin = Address::generate(&env);
    let index = Address::generate(&env);
    let pool = Address::generate(&env);

    let id = env.register(PolicyBook, (admin.clone(), index.clone(), pool.clone()));
    let book = PolicyBookClient::new(&env, &id);

    assert_eq!(book.admin(), admin);
    assert_eq!(book.index(), index);
    assert_eq!(book.pool(), pool);
}

/// A policy book with placeholder index and pool addresses, for product tests.
fn product_book() -> (Env, Address, PolicyBookClient<'static>) {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(NOW);
    let admin = Address::generate(&env);
    let id = env.register(
        PolicyBook,
        (
            admin.clone(),
            Address::generate(&env),
            Address::generate(&env),
        ),
    );
    (env.clone(), admin, PolicyBookClient::new(&env, &id))
}

#[test]
fn create_product_stores_it_and_emits_product_created() {
    let (env, admin, book) = product_book();
    let product = machakos(&env);

    book.create_product(&product);

    assert_eq!(env.auths()[0].0, admin);
    assert_eq!(
        env.events().all().filter_by_contract(&book.address),
        std::vec![ProductCreated {
            id: product.id.clone(),
            region: product.region.clone(),
            period: product.period,
            season_start: product.season_start,
            season_end: product.season_end,
        }
        .to_xdr(&env, &book.address)]
    );
    assert_eq!(book.get_product(&product.id), Some(product));
    assert_eq!(book.get_product(&Symbol::new(&env, "NONE")), None);
}

#[test]
fn create_product_rejects_a_duplicate_id() {
    let (env, _admin, book) = product_book();
    book.create_product(&machakos(&env));
    assert_eq!(
        book.try_create_product(&machakos(&env)),
        Err(Ok(PolicyError::ProductExists.into()))
    );
}

#[test]
fn create_product_rejects_each_invalid_field() {
    let (env, _admin, book) = product_book();
    let base = machakos(&env);
    let cases: std::vec::Vec<(&str, Product)> = std::vec![
        (
            "season already started",
            Product {
                season_start: NOW,
                ..base.clone()
            }
        ),
        (
            "season ends before it starts",
            Product {
                season_end: base.season_start,
                ..base.clone()
            }
        ),
        (
            "drought trigger not below flood",
            Product {
                drought_trigger_mm_x10: 9000,
                ..base.clone()
            }
        ),
        (
            "zero drought payout",
            Product {
                drought_payout_bps: 0,
                ..base.clone()
            }
        ),
        (
            "flood payout above 100%",
            Product {
                flood_payout_bps: 10_001,
                ..base.clone()
            }
        ),
        (
            "zero premium",
            Product {
                premium_bps: 0,
                ..base.clone()
            }
        ),
    ];
    for (why, product) in cases {
        assert_eq!(
            book.try_create_product(&product),
            Err(Ok(PolicyError::InvalidProduct.into())),
            "{why}"
        );
    }
}

#[test]
fn create_product_accepts_rates_at_the_edges() {
    let (env, _admin, book) = product_book();
    let product = Product {
        drought_payout_bps: 10_000,
        flood_payout_bps: 1,
        premium_bps: 1,
        season_start: NOW + 1,
        ..machakos(&env)
    };
    book.create_product(&product);
    assert_eq!(book.get_product(&product.id), Some(product));
}

#[test]
fn create_product_requires_the_admin() {
    let (env, _admin, book) = product_book();
    let stranger = Address::generate(&env);
    let product = machakos(&env);
    let result = book
        .mock_auths(&[MockAuth {
            address: &stranger,
            invoke: &MockAuthInvoke {
                contract: &book.address,
                fn_name: "create_product",
                args: (product.clone(),).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .try_create_product(&product);
    assert_auth_failure(result);
}

const USDC: i128 = 10_000_000;

/// The three real contracts wired together, the Machakos product listed and
/// `liquidity` USDC in the pool.
struct World {
    env: Env,
    book: PolicyBookClient<'static>,
    pool: LiquidityPoolClient<'static>,
    token: TokenClient<'static>,
    minter: StellarAssetClient<'static>,
}

fn world(liquidity: i128) -> World {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(NOW);
    let admin = Address::generate(&env);
    let usdc = env.register_stellar_asset_contract_v2(Address::generate(&env));
    let index_id = env.register(RainfallIndex, (admin.clone(), 2u32, 7 * DAY));
    let pool_id = env.register(LiquidityPool, (admin.clone(), usdc.address()));
    let book_id = env.register(
        PolicyBook,
        (admin.clone(), index_id.clone(), pool_id.clone()),
    );

    let index = RainfallIndexClient::new(&env, &index_id);
    let pool = LiquidityPoolClient::new(&env, &pool_id);
    let book = PolicyBookClient::new(&env, &book_id);
    let minter = StellarAssetClient::new(&env, &usdc.address());
    pool.set_policy_contract(&book_id);
    let oracles = [Address::generate(&env), Address::generate(&env)];
    for oracle in &oracles {
        index.add_oracle(oracle);
    }
    book.create_product(&machakos(&env));
    if liquidity > 0 {
        let lp = Address::generate(&env);
        minter.mint(&lp, &liquidity);
        pool.deposit(&lp, &liquidity);
    }
    World {
        token: TokenClient::new(&env, &usdc.address()),
        env,
        book,
        pool,
        minter,
    }
}

impl World {
    fn farmer(&self, balance: i128) -> Address {
        let farmer = Address::generate(&self.env);
        self.minter.mint(&farmer, &balance);
        farmer
    }

    fn product(&self) -> Symbol {
        machakos(&self.env).id
    }
}

#[test]
fn buy_policy_charges_the_premium_and_reserves_the_maximum_payout() {
    let w = world(10_000 * USDC);
    let farmer = w.farmer(100 * USDC);

    // 1,000 USDC cover: 5% premium = 50; max payout = 50% (drought) = 500.
    let id = w.book.buy_policy(&farmer, &w.product(), &(1_000 * USDC));

    let events = w.env.events().all().filter_by_contract(&w.book.address);
    assert_eq!(
        events,
        std::vec![PolicyBought {
            policy_id: id,
            farmer: farmer.clone(),
            product: w.product(),
            sum_insured: 1_000 * USDC,
            premium: 50 * USDC,
        }
        .to_xdr(&w.env, &w.book.address)]
    );
    assert_eq!(id, 1);
    assert_eq!(
        w.book.get_policy(&id),
        Some(Policy {
            id,
            farmer: farmer.clone(),
            product: w.product(),
            sum_insured: 1_000 * USDC,
            premium: 50 * USDC,
            max_payout: 500 * USDC,
            bought_at: NOW,
            settled: false,
            payout: 0,
        })
    );
    assert_eq!(w.token.balance(&farmer), 50 * USDC);
    assert_eq!(w.pool.total_assets(), 10_050 * USDC);
    assert_eq!(w.pool.reserved(), 500 * USDC);
    assert_eq!(w.book.buy_policy(&farmer, &w.product(), &USDC), 2);
}

#[test]
fn buy_policy_rejects_an_unknown_product() {
    let w = world(1_000 * USDC);
    let farmer = w.farmer(USDC);
    assert_eq!(
        w.book
            .try_buy_policy(&farmer, &Symbol::new(&w.env, "NONE"), &USDC),
        Err(Ok(PolicyError::ProductNotFound.into()))
    );
}

#[test]
fn buy_policy_closes_when_the_season_starts() {
    let w = world(1_000 * USDC);
    let farmer = w.farmer(100 * USDC);
    w.env.ledger().set_timestamp(NOW + 30 * DAY - 1);
    w.book.buy_policy(&farmer, &w.product(), &(10 * USDC));

    w.env.ledger().set_timestamp(NOW + 30 * DAY);
    assert_eq!(
        w.book.try_buy_policy(&farmer, &w.product(), &(10 * USDC)),
        Err(Ok(PolicyError::SaleClosed.into()))
    );
}

#[test]
fn buy_policy_rejects_amounts_too_small_to_price() {
    let w = world(1_000 * USDC);
    let farmer = w.farmer(USDC);
    for sum in [0, -5] {
        assert_eq!(
            w.book.try_buy_policy(&farmer, &w.product(), &sum),
            Err(Ok(PolicyError::InvalidAmount.into()))
        );
    }
    // 19 units at 5% rounds the premium down to 0.
    assert_eq!(
        w.book.try_buy_policy(&farmer, &w.product(), &19),
        Err(Ok(PolicyError::InvalidAmount.into()))
    );
}

#[test]
fn buy_policy_needs_free_liquidity_for_the_maximum_payout() {
    let w = world(499 * USDC);
    let farmer = w.farmer(100 * USDC);
    assert_eq!(
        w.book
            .try_buy_policy(&farmer, &w.product(), &(1_000 * USDC)),
        Err(Ok(PolicyError::InsufficientFreeLiquidity.into()))
    );
    assert_eq!(w.token.balance(&farmer), 100 * USDC);
}

#[test]
fn buy_policy_requires_the_farmer() {
    let w = world(1_000 * USDC);
    let farmer = w.farmer(100 * USDC);
    let stranger = Address::generate(&w.env);
    let result = w
        .book
        .mock_auths(&[MockAuth {
            address: &stranger,
            invoke: &MockAuthInvoke {
                contract: &w.book.address,
                fn_name: "buy_policy",
                args: (farmer.clone(), w.product(), 10 * USDC).into_val(&w.env),
                sub_invokes: &[],
            },
        }])
        .try_buy_policy(&farmer, &w.product(), &(10 * USDC));
    assert_auth_failure(result);
    assert_eq!(w.token.balance(&farmer), 100 * USDC);
}
