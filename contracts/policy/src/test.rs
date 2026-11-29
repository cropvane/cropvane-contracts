extern crate std;

use super::*;
use soroban_sdk::{
    testutils::{Address as _, Events as _, Ledger as _, MockAuth, MockAuthInvoke},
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
