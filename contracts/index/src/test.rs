extern crate std;

use super::*;
use soroban_sdk::{testutils::Address as _, Env};

fn deploy(
    env: &Env,
    admin: &Address,
    quorum: u32,
    max_age_secs: u64,
) -> RainfallIndexClient<'static> {
    let id = env.register(RainfallIndex, (admin.clone(), quorum, max_age_secs));
    RainfallIndexClient::new(env, &id)
}

#[test]
fn constructor_stores_admin_quorum_and_max_age() {
    let env = Env::default();
    let admin = Address::generate(&env);
    let index = deploy(&env, &admin, 2, 3_600);

    assert_eq!(index.admin(), admin);
    assert_eq!(index.quorum(), 2);
    assert_eq!(index.max_age_secs(), 3_600);
}

#[test]
fn constructor_accepts_a_quorum_of_every_oracle() {
    let env = Env::default();
    let admin = Address::generate(&env);
    let index = deploy(&env, &admin, MAX_ORACLES, 1);

    assert_eq!(index.quorum(), MAX_ORACLES);
}

#[test]
#[should_panic(expected = "Error(Contract, #1)")]
fn constructor_rejects_a_zero_quorum() {
    let env = Env::default();
    let admin = Address::generate(&env);
    deploy(&env, &admin, 0, 3_600);
}

#[test]
#[should_panic(expected = "Error(Contract, #1)")]
fn constructor_rejects_a_quorum_above_the_oracle_limit() {
    let env = Env::default();
    let admin = Address::generate(&env);
    deploy(&env, &admin, MAX_ORACLES + 1, 3_600);
}

#[test]
#[should_panic(expected = "Error(Contract, #1)")]
fn constructor_rejects_a_zero_maximum_age() {
    let env = Env::default();
    let admin = Address::generate(&env);
    deploy(&env, &admin, 2, 0);
}
