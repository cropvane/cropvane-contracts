extern crate std;

use super::*;
use cropvane_index::{RainfallIndex, RainfallIndexClient};
use cropvane_pool::{LiquidityPool, LiquidityPoolClient};
use soroban_sdk::{
    testutils::{Address as _, Events as _, Ledger as _, MockAuth, MockAuthInvoke},
    token::{StellarAssetClient, TokenClient},
    xdr::ScErrorType,
    Bytes, BytesN, Env, Error, Event as _, IntoVal, Symbol,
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
    index: RainfallIndexClient<'static>,
    pool: LiquidityPoolClient<'static>,
    token: TokenClient<'static>,
    minter: StellarAssetClient<'static>,
    oracles: [Address; 2],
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
        index,
        pool,
        minter,
        oracles,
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

    /// Moves to the end of the season and has both oracles report
    /// `rainfall_mm_x10`, which finalizes the index at that value.
    fn end_season_with_rainfall(&self, rainfall_mm_x10: u32) {
        let product = machakos(&self.env);
        self.env.ledger().set_timestamp(product.season_end);
        for oracle in &self.oracles {
            self.index.submit_reading(
                oracle,
                &product.region,
                &product.period,
                &rainfall_mm_x10,
                &product.season_end,
            );
        }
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
fn buy_policy_rejects_a_product_whose_index_is_already_final() {
    let w = world(1_000 * USDC);
    let farmer = w.farmer(100 * USDC);
    let product = machakos(&w.env);
    // Both oracles report before the season starts, which finalizes the index.
    for oracle in &w.oracles {
        w.index
            .submit_reading(oracle, &product.region, &product.period, &2_000, &NOW);
    }
    assert_eq!(
        w.index.finalized(&product.region, &product.period),
        Some(2_000)
    );
    assert_eq!(
        w.book.try_buy_policy(&farmer, &w.product(), &(10 * USDC)),
        Err(Ok(PolicyError::IndexAlreadyFinal.into()))
    );
    // Nothing was charged or reserved.
    assert_eq!(w.token.balance(&farmer), 100 * USDC);
    assert_eq!(w.pool.reserved(), 0);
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

/// A farmer with 100 USDC who bought 1,000 USDC of cover (premium 50,
/// maximum payout 500) in a pool that started with 10,000 USDC.
fn insured_world() -> (World, Address, u64) {
    let w = world(10_000 * USDC);
    let farmer = w.farmer(100 * USDC);
    let id = w.book.buy_policy(&farmer, &w.product(), &(1_000 * USDC));
    (w, farmer, id)
}

#[test]
fn settle_pays_the_drought_rate_below_the_drought_trigger() {
    let (w, farmer, id) = insured_world();
    w.end_season_with_rainfall(2_999);

    w.book.settle(&id);

    assert_eq!(
        w.env.events().all().filter_by_contract(&w.book.address),
        std::vec![PolicySettled {
            policy_id: id,
            farmer: farmer.clone(),
            rainfall_mm_x10: 2_999,
            payout: 500 * USDC,
        }
        .to_xdr(&w.env, &w.book.address)]
    );
    let policy = w.book.get_policy(&id).unwrap();
    assert!(policy.settled);
    assert_eq!(policy.payout, 500 * USDC);
    assert_eq!(w.token.balance(&farmer), 550 * USDC);
    assert_eq!(w.pool.total_assets(), 9_550 * USDC);
    assert_eq!(w.pool.reserved(), 0);
}

#[test]
fn settle_pays_the_flood_rate_above_the_flood_trigger_and_releases_the_rest() {
    let (w, farmer, id) = insured_world();
    w.end_season_with_rainfall(9_001);

    w.book.settle(&id);

    assert_eq!(w.book.get_policy(&id).unwrap().payout, 300 * USDC);
    assert_eq!(w.token.balance(&farmer), 350 * USDC);
    assert_eq!(w.pool.total_assets(), 9_750 * USDC);
    assert_eq!(w.pool.reserved(), 0);
}

#[test]
fn settle_pays_nothing_between_the_triggers_inclusive() {
    for rainfall in [3_000, 6_000, 9_000] {
        let (w, farmer, id) = insured_world();
        w.end_season_with_rainfall(rainfall);

        w.book.settle(&id);

        let policy = w.book.get_policy(&id).unwrap();
        assert!(policy.settled, "{rainfall}");
        assert_eq!(policy.payout, 0, "{rainfall}");
        assert_eq!(w.token.balance(&farmer), 50 * USDC, "{rainfall}");
        assert_eq!(w.pool.total_assets(), 10_050 * USDC, "{rainfall}");
        assert_eq!(w.pool.reserved(), 0, "{rainfall}");
    }
}

#[test]
fn settle_needs_no_signature() {
    let (w, farmer, id) = insured_world();
    w.end_season_with_rainfall(1_000);
    w.env.set_auths(&[]);

    w.book.settle(&id);

    assert_eq!(w.env.auths(), std::vec![]);
    assert_eq!(w.token.balance(&farmer), 550 * USDC);
}

#[test]
fn settle_rejects_an_unknown_policy() {
    let (w, _farmer, _id) = insured_world();
    w.end_season_with_rainfall(1_000);
    assert_eq!(
        w.book.try_settle(&99),
        Err(Ok(PolicyError::PolicyNotFound.into()))
    );
}

#[test]
fn settle_waits_for_the_season_to_end() {
    let (w, _farmer, id) = insured_world();
    w.end_season_with_rainfall(1_000);
    w.env.ledger().set_timestamp(NOW + 122 * DAY - 1);
    assert_eq!(
        w.book.try_settle(&id),
        Err(Ok(PolicyError::SeasonNotEnded.into()))
    );
}

#[test]
fn settle_waits_for_the_index_to_be_final() {
    let (w, _farmer, id) = insured_world();
    let product = machakos(&w.env);
    w.env.ledger().set_timestamp(product.season_end);
    // One reading is below the quorum of two.
    w.index.submit_reading(
        &w.oracles[0],
        &product.region,
        &product.period,
        &1_000,
        &product.season_end,
    );
    assert_eq!(
        w.book.try_settle(&id),
        Err(Ok(PolicyError::IndexNotFinal.into()))
    );
}

#[test]
fn settle_runs_once_per_policy() {
    let (w, farmer, id) = insured_world();
    w.end_season_with_rainfall(1_000);
    w.book.settle(&id);
    assert_eq!(
        w.book.try_settle(&id),
        Err(Ok(PolicyError::AlreadySettled.into()))
    );
    assert_eq!(w.token.balance(&farmer), 550 * USDC);
}

/// A policy book with placeholder index and pool, for admin tests.
struct Setup {
    env: Env,
    admin: Address,
    book: PolicyBookClient<'static>,
}

fn setup() -> Setup {
    let (env, admin, book) = product_book();
    Setup { env, admin, book }
}

#[test]
fn transfer_admin_needs_both_admins_and_moves_the_role() {
    let s = setup();
    let new_admin = Address::generate(&s.env);

    s.book.transfer_admin(&new_admin);

    let signers: std::vec::Vec<Address> = s.env.auths().into_iter().map(|auth| auth.0).collect();
    assert!(signers.contains(&s.admin) && signers.contains(&new_admin));
    assert_eq!(
        s.env.events().all().filter_by_contract(&s.book.address),
        std::vec![AdminTransferred {
            new_admin: new_admin.clone()
        }
        .to_xdr(&s.env, &s.book.address)]
    );
    assert_eq!(s.book.admin(), new_admin);
}

#[test]
fn transfer_admin_requires_the_current_admin() {
    let s = setup();
    let stranger = Address::generate(&s.env);
    let result = s
        .book
        .mock_auths(&[MockAuth {
            address: &stranger,
            invoke: &MockAuthInvoke {
                contract: &s.book.address,
                fn_name: "transfer_admin",
                args: (stranger.clone(),).into_val(&s.env),
                sub_invokes: &[],
            },
        }])
        .try_transfer_admin(&stranger);
    assert_auth_failure(result);
    assert_eq!(s.book.admin(), s.admin);
}

/// The policy wasm as built at M0, used as an upgrade target.
const M0_WASM: &[u8] = include_bytes!("../../../testdata/m0_policy.wasm");

#[test]
fn an_upgrade_runs_only_after_its_delay() {
    let s = setup();
    s.env.ledger().set_sequence_number(1_000);
    let hash = s
        .env
        .deployer()
        .upload_contract_wasm(Bytes::from_slice(&s.env, M0_WASM));

    s.book.propose_upgrade(&hash);
    let pending = s.book.pending_upgrade().unwrap();
    assert_eq!(pending.wasm_hash, hash);
    assert_eq!(pending.executable_at_ledger, 1_000 + UPGRADE_DELAY_LEDGERS);

    s.env
        .ledger()
        .set_sequence_number(1_000 + UPGRADE_DELAY_LEDGERS - 1);
    assert_eq!(
        s.book.try_execute_upgrade(),
        Err(Ok(PolicyError::UpgradeDelayNotElapsed.into()))
    );

    s.env
        .ledger()
        .set_sequence_number(1_000 + UPGRADE_DELAY_LEDGERS);
    s.book.execute_upgrade();
    // The upgraded (M0) code still serves the stored configuration.
    assert_eq!(s.book.admin(), s.admin);
    assert_ne!(s.book.index(), s.book.pool());
}

#[test]
fn execute_and_cancel_without_a_proposal_fail() {
    let s = setup();
    assert_eq!(
        s.book.try_execute_upgrade(),
        Err(Ok(PolicyError::UpgradeNotProposed.into()))
    );
    assert_eq!(
        s.book.try_cancel_upgrade(),
        Err(Ok(PolicyError::UpgradeNotProposed.into()))
    );
}

#[test]
fn cancel_upgrade_clears_the_proposal() {
    let s = setup();
    let hash = BytesN::from_array(&s.env, &[7; 32]);
    s.book.propose_upgrade(&hash);

    s.book.cancel_upgrade();

    assert_eq!(
        s.env.events().all().filter_by_contract(&s.book.address),
        std::vec![UpgradeCancelled { wasm_hash: hash }.to_xdr(&s.env, &s.book.address)]
    );
    assert_eq!(s.book.pending_upgrade(), None);
}

#[test]
fn propose_upgrade_requires_the_admin() {
    let s = setup();
    let stranger = Address::generate(&s.env);
    let hash = BytesN::from_array(&s.env, &[7; 32]);
    let result = s
        .book
        .mock_auths(&[MockAuth {
            address: &stranger,
            invoke: &MockAuthInvoke {
                contract: &s.book.address,
                fn_name: "propose_upgrade",
                args: (hash.clone(),).into_val(&s.env),
                sub_invokes: &[],
            },
        }])
        .try_propose_upgrade(&hash);
    assert_auth_failure(result);
    assert_eq!(s.book.pending_upgrade(), None);
}

/// One season end to end: two providers fund the pool, three farmers buy
/// cover, a drought finalizes the index, every policy is settled and the
/// providers withdraw. No token is created or lost along the way.
#[test]
fn a_full_season_conserves_every_token() {
    let w = world(0);
    let lps = [Address::generate(&w.env), Address::generate(&w.env)];
    for (lp, amount) in lps.iter().zip([6_000 * USDC, 4_000 * USDC]) {
        w.minter.mint(lp, &amount);
        w.pool.deposit(lp, &amount);
    }
    let farmers = [
        w.farmer(100 * USDC),
        w.farmer(100 * USDC),
        w.farmer(100 * USDC),
    ];
    let covers = [1_000 * USDC, 2_000 * USDC, 500 * USDC];
    let ids: std::vec::Vec<u64> = farmers
        .iter()
        .zip(covers)
        .map(|(farmer, cover)| w.book.buy_policy(farmer, &w.product(), &cover))
        .collect();
    let minted = 10_000 * USDC + 300 * USDC;
    let everyone: std::vec::Vec<Address> = lps
        .iter()
        .chain(farmers.iter())
        .cloned()
        .chain([w.pool.address.clone()])
        .collect();
    let total = |w: &World| -> i128 { everyone.iter().map(|a| w.token.balance(a)).sum() };
    assert_eq!(total(&w), minted);
    // Premiums 5%: 50 + 100 + 25. Reserves 50%: 500 + 1,000 + 250.
    assert_eq!(w.pool.total_assets(), 10_175 * USDC);
    assert_eq!(w.pool.reserved(), 1_750 * USDC);

    w.end_season_with_rainfall(2_000);
    for id in &ids {
        w.book.settle(id);
    }

    assert_eq!(total(&w), minted);
    assert_eq!(w.pool.reserved(), 0);
    assert_eq!(w.pool.total_assets(), 8_425 * USDC);
    assert_eq!(w.token.balance(&w.pool.address), w.pool.total_assets());
    for ((farmer, cover), premium) in farmers.iter().zip(covers).zip([50, 100, 25]) {
        assert_eq!(
            w.token.balance(farmer),
            100 * USDC - premium * USDC + cover / 2
        );
    }

    for lp in &lps {
        w.pool.withdraw(lp, &w.pool.shares_of(lp));
    }
    assert_eq!(total(&w), minted);
    assert_eq!(w.pool.total_assets(), 0);
    assert_eq!(w.token.balance(&w.pool.address), 0);
    // The loss is shared 60/40, as the deposits were.
    assert_eq!(w.token.balance(&lps[0]), 5_055 * USDC);
    assert_eq!(w.token.balance(&lps[1]), 3_370 * USDC);
}
