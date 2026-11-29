extern crate std;

use super::*;
use soroban_sdk::{
    testutils::{Address as _, Events as _, MockAuth, MockAuthInvoke},
    xdr::ScErrorType,
    Env, Error, Event as _, IntoVal,
};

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

/// An index with a quorum of 2 and a one-day maximum age, every auth mocked.
fn setup() -> (Env, Address, RainfallIndexClient<'static>) {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let index = deploy(&env, &admin, 2, 86_400);
    (env, admin, index)
}

/// Asserts a call failed on authorization, not on a contract error.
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
fn add_oracle_registers_and_counts_oracles() {
    let (env, admin, index) = setup();
    let oracle = Address::generate(&env);

    index.add_oracle(&oracle);

    assert_eq!(env.auths()[0].0, admin);
    assert!(index.is_oracle(&oracle));
    assert_eq!(index.oracle_count(), 1);
    assert!(!index.is_oracle(&Address::generate(&env)));
}

#[test]
fn add_oracle_emits_oracle_added() {
    let (env, _admin, index) = setup();
    let oracle = Address::generate(&env);
    index.add_oracle(&oracle);

    assert_eq!(
        env.events().all().filter_by_contract(&index.address),
        std::vec![OracleAdded { oracle }.to_xdr(&env, &index.address)]
    );
}

#[test]
fn add_oracle_rejects_a_duplicate() {
    let (env, _admin, index) = setup();
    let oracle = Address::generate(&env);
    index.add_oracle(&oracle);

    assert_eq!(
        index.try_add_oracle(&oracle),
        Err(Ok(IndexError::OracleExists.into()))
    );
}

#[test]
fn add_oracle_rejects_more_than_the_limit() {
    let (env, _admin, index) = setup();
    for _ in 0..MAX_ORACLES {
        index.add_oracle(&Address::generate(&env));
    }
    assert_eq!(
        index.try_add_oracle(&Address::generate(&env)),
        Err(Ok(IndexError::TooManyOracles.into()))
    );
}

#[test]
fn add_oracle_requires_the_admin() {
    let env = Env::default();
    let admin = Address::generate(&env);
    let index = deploy(&env, &admin, 2, 86_400);
    let stranger = Address::generate(&env);
    let oracle = Address::generate(&env);

    let result = index
        .mock_auths(&[MockAuth {
            address: &stranger,
            invoke: &MockAuthInvoke {
                contract: &index.address,
                fn_name: "add_oracle",
                args: (oracle.clone(),).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .try_add_oracle(&oracle);
    assert_auth_failure(result);
}

#[test]
fn remove_oracle_unregisters_when_the_quorum_stays_reachable() {
    let (env, _admin, index) = setup();
    let oracles: std::vec::Vec<Address> = (0..3).map(|_| Address::generate(&env)).collect();
    for oracle in &oracles {
        index.add_oracle(oracle);
    }

    index.remove_oracle(&oracles[0]);
    // events().all() holds only the latest call's events, so check them first.
    let removed = OracleRemoved {
        oracle: oracles[0].clone(),
    };
    assert_eq!(
        env.events().all().filter_by_contract(&index.address),
        std::vec![removed.to_xdr(&env, &index.address)]
    );

    assert!(!index.is_oracle(&oracles[0]));
    assert_eq!(index.oracle_count(), 2);
}

#[test]
fn remove_oracle_rejects_an_unknown_oracle() {
    let (env, _admin, index) = setup();
    assert_eq!(
        index.try_remove_oracle(&Address::generate(&env)),
        Err(Ok(IndexError::OracleNotFound.into()))
    );
}

#[test]
fn remove_oracle_refuses_to_break_the_quorum() {
    let (env, _admin, index) = setup();
    let a = Address::generate(&env);
    let b = Address::generate(&env);
    index.add_oracle(&a);
    index.add_oracle(&b);

    assert_eq!(
        index.try_remove_oracle(&a),
        Err(Ok(IndexError::QuorumUnreachable.into()))
    );
    assert_eq!(index.oracle_count(), 2);
}

#[test]
fn remove_oracle_requires_the_admin() {
    let env = Env::default();
    let admin = Address::generate(&env);
    let index = deploy(&env, &admin, 1, 86_400);
    let oracle = Address::generate(&env);
    index
        .mock_auths(&[MockAuth {
            address: &admin,
            invoke: &MockAuthInvoke {
                contract: &index.address,
                fn_name: "add_oracle",
                args: (oracle.clone(),).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .add_oracle(&oracle);
    index
        .mock_auths(&[MockAuth {
            address: &admin,
            invoke: &MockAuthInvoke {
                contract: &index.address,
                fn_name: "add_oracle",
                args: (admin.clone(),).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .add_oracle(&admin);

    let stranger = Address::generate(&env);
    let result = index
        .mock_auths(&[MockAuth {
            address: &stranger,
            invoke: &MockAuthInvoke {
                contract: &index.address,
                fn_name: "remove_oracle",
                args: (oracle.clone(),).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .try_remove_oracle(&oracle);
    assert_auth_failure(result);
}
