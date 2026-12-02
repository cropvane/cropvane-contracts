extern crate std;

use super::*;
use soroban_sdk::{testutils::Address as _, Env};

#[test]
fn constructor_stores_admin_and_asset() {
    let env = Env::default();
    let admin = Address::generate(&env);
    let issuer = Address::generate(&env);
    let usdc = env.register_stellar_asset_contract_v2(issuer);

    let id = env.register(LiquidityPool, (admin.clone(), usdc.address()));
    let pool = LiquidityPoolClient::new(&env, &id);

    assert_eq!(pool.admin(), admin);
    assert_eq!(pool.asset(), usdc.address());
}
