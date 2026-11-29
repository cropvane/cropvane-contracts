extern crate std;

use super::*;
use soroban_sdk::{
    testutils::{Address as _, Events as _, Ledger as _, MockAuth, MockAuthInvoke},
    xdr::ScErrorType,
    Bytes, BytesN, Env, Error, Event as _, IntoVal, Symbol,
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

const NOW: u64 = 1_780_000_000;

/// An index with the given quorum, a one-day maximum age, `oracles` oracles
/// registered and the ledger clock at `NOW`.
fn with_oracles(
    quorum: u32,
    oracles: u32,
) -> (Env, RainfallIndexClient<'static>, std::vec::Vec<Address>) {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(NOW);
    let admin = Address::generate(&env);
    let index = deploy(&env, &admin, quorum, 86_400);
    let list: std::vec::Vec<Address> = (0..oracles).map(|_| Address::generate(&env)).collect();
    for oracle in &list {
        index.add_oracle(oracle);
    }
    (env, index, list)
}

fn region(env: &Env) -> Symbol {
    Symbol::new(env, "KE_MACHAK")
}

#[test]
fn a_reading_below_the_quorum_is_stored_but_not_final() {
    let (env, index, oracles) = with_oracles(2, 2);
    index.submit_reading(&oracles[0], &region(&env), &202601, &3125, &(NOW - 60));

    assert_eq!(
        env.events().all().filter_by_contract(&index.address),
        std::vec![ReadingSubmitted {
            region: region(&env),
            period: 202601,
            oracle: oracles[0].clone(),
            rainfall_mm_x10: 3125,
            observed_at: NOW - 60,
        }
        .to_xdr(&env, &index.address)]
    );
    assert_eq!(index.finalized(&region(&env), &202601), None);
    let stored = index.readings(&region(&env), &202601);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored.get(0).unwrap().rainfall_mm_x10, 3125);
}

#[test]
fn the_reading_that_reaches_the_quorum_finalizes_the_median() {
    let (env, index, oracles) = with_oracles(2, 3);
    index.submit_reading(&oracles[0], &region(&env), &202601, &3000, &NOW);
    index.submit_reading(&oracles[1], &region(&env), &202601, &3125, &NOW);

    let events = env.events().all().filter_by_contract(&index.address);
    assert_eq!(events.events().len(), 2);
    assert_eq!(
        events.events()[1],
        ReadingFinalized {
            region: region(&env),
            period: 202601,
            rainfall_mm_x10: 3062,
            readings: 2,
        }
        .to_xdr(&env, &index.address)
    );
    // Even count: the mean of the two middle values, rounded down.
    assert_eq!(index.finalized(&region(&env), &202601), Some(3062));
}

#[test]
fn an_odd_quorum_takes_the_middle_reading() {
    let (env, index, oracles) = with_oracles(3, 3);
    for (oracle, value) in oracles.iter().zip([9000u32, 2000, 4000]) {
        index.submit_reading(oracle, &region(&env), &202601, &value, &NOW);
    }
    assert_eq!(index.finalized(&region(&env), &202601), Some(4000));
}

#[test]
fn the_median_of_two_huge_readings_does_not_overflow() {
    let (env, index, oracles) = with_oracles(2, 2);
    index.submit_reading(&oracles[0], &region(&env), &1, &u32::MAX, &NOW);
    index.submit_reading(&oracles[1], &region(&env), &1, &(u32::MAX - 1), &NOW);
    assert_eq!(index.finalized(&region(&env), &1), Some(u32::MAX - 1));
}

#[test]
fn regions_and_periods_are_independent() {
    let (env, index, oracles) = with_oracles(1, 1);
    index.submit_reading(&oracles[0], &region(&env), &202601, &100, &NOW);
    index.submit_reading(&oracles[0], &region(&env), &202602, &200, &NOW);
    index.submit_reading(
        &oracles[0],
        &Symbol::new(&env, "TZ_DODOMA"),
        &202601,
        &300,
        &NOW,
    );

    assert_eq!(index.finalized(&region(&env), &202601), Some(100));
    assert_eq!(index.finalized(&region(&env), &202602), Some(200));
    assert_eq!(
        index.finalized(&Symbol::new(&env, "TZ_DODOMA"), &202601),
        Some(300)
    );
}

#[test]
fn submit_reading_rejects_an_unregistered_address() {
    let (env, index, _oracles) = with_oracles(2, 2);
    assert_eq!(
        index.try_submit_reading(&Address::generate(&env), &region(&env), &1, &100, &NOW),
        Err(Ok(IndexError::NotOracle.into()))
    );
}

#[test]
fn submit_reading_rejects_a_reading_from_the_future() {
    let (env, index, oracles) = with_oracles(2, 2);
    assert_eq!(
        index.try_submit_reading(&oracles[0], &region(&env), &1, &100, &(NOW + 1)),
        Err(Ok(IndexError::FutureReading.into()))
    );
}

#[test]
fn submit_reading_accepts_the_maximum_age_and_rejects_older() {
    let (env, index, oracles) = with_oracles(2, 2);
    index.submit_reading(&oracles[0], &region(&env), &1, &100, &(NOW - 86_400));
    assert_eq!(
        index.try_submit_reading(&oracles[1], &region(&env), &1, &100, &(NOW - 86_401)),
        Err(Ok(IndexError::StaleReading.into()))
    );
}

#[test]
fn submit_reading_rejects_a_second_reading_from_the_same_oracle() {
    let (env, index, oracles) = with_oracles(2, 2);
    index.submit_reading(&oracles[0], &region(&env), &1, &100, &NOW);
    assert_eq!(
        index.try_submit_reading(&oracles[0], &region(&env), &1, &900, &NOW),
        Err(Ok(IndexError::DuplicateReading.into()))
    );
}

#[test]
fn submit_reading_rejects_readings_after_finalization() {
    let (env, index, oracles) = with_oracles(2, 3);
    index.submit_reading(&oracles[0], &region(&env), &1, &100, &NOW);
    index.submit_reading(&oracles[1], &region(&env), &1, &100, &NOW);
    assert_eq!(
        index.try_submit_reading(&oracles[2], &region(&env), &1, &5000, &NOW),
        Err(Ok(IndexError::AlreadyFinalized.into()))
    );
    assert_eq!(index.finalized(&region(&env), &1), Some(100));
}

#[test]
fn submit_reading_requires_the_oracle_itself() {
    let (env, index, oracles) = with_oracles(2, 2);
    let impostor = Address::generate(&env);
    let args = (oracles[0].clone(), region(&env), 1u32, 100u32, NOW).into_val(&env);
    let result = index
        .mock_auths(&[MockAuth {
            address: &impostor,
            invoke: &MockAuthInvoke {
                contract: &index.address,
                fn_name: "submit_reading",
                args,
                sub_invokes: &[],
            },
        }])
        .try_submit_reading(&oracles[0], &region(&env), &1, &100, &NOW);
    assert_auth_failure(result);
}

/// The index wasm as built at M0, used as an upgrade target.
const M0_INDEX_WASM: &[u8] = include_bytes!("../../../testdata/m0_index.wasm");

#[test]
fn transfer_admin_needs_both_admins_and_moves_the_role() {
    let (env, admin, index) = setup();
    let new_admin = Address::generate(&env);

    index.transfer_admin(&new_admin);

    let signers: std::vec::Vec<Address> = env.auths().into_iter().map(|auth| auth.0).collect();
    assert!(signers.contains(&admin) && signers.contains(&new_admin));
    assert_eq!(index.admin(), new_admin);
}

#[test]
fn transfer_admin_requires_the_current_admin() {
    let env = Env::default();
    let admin = Address::generate(&env);
    let index = deploy(&env, &admin, 1, 86_400);
    let new_admin = Address::generate(&env);
    let result = index
        .mock_auths(&[MockAuth {
            address: &new_admin,
            invoke: &MockAuthInvoke {
                contract: &index.address,
                fn_name: "transfer_admin",
                args: (new_admin.clone(),).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .try_transfer_admin(&new_admin);
    assert_auth_failure(result);
    assert_eq!(index.admin(), admin);
}

#[test]
fn an_upgrade_runs_only_after_its_delay() {
    let (env, admin, index) = setup();
    env.ledger().set_sequence_number(1_000);
    let hash = env
        .deployer()
        .upload_contract_wasm(Bytes::from_slice(&env, M0_INDEX_WASM));

    index.propose_upgrade(&hash);
    let pending = index.pending_upgrade().unwrap();
    assert_eq!(pending.wasm_hash, hash);
    assert_eq!(pending.executable_at_ledger, 1_000 + UPGRADE_DELAY_LEDGERS);

    env.ledger()
        .set_sequence_number(1_000 + UPGRADE_DELAY_LEDGERS - 1);
    assert_eq!(
        index.try_execute_upgrade(),
        Err(Ok(IndexError::UpgradeDelayNotElapsed.into()))
    );

    env.ledger()
        .set_sequence_number(1_000 + UPGRADE_DELAY_LEDGERS);
    index.execute_upgrade();
    // The upgraded (M0) code still serves the stored configuration.
    assert_eq!(index.admin(), admin);
    assert_eq!(index.quorum(), 2);
}

#[test]
fn execute_upgrade_without_a_proposal_fails() {
    let (_env, _admin, index) = setup();
    assert_eq!(
        index.try_execute_upgrade(),
        Err(Ok(IndexError::UpgradeNotProposed.into()))
    );
}

#[test]
fn cancel_upgrade_clears_the_proposal() {
    let (env, _admin, index) = setup();
    let hash = BytesN::from_array(&env, &[7; 32]);
    index.propose_upgrade(&hash);

    index.cancel_upgrade();

    assert_eq!(
        env.events().all().filter_by_contract(&index.address),
        std::vec![UpgradeCancelled { wasm_hash: hash }.to_xdr(&env, &index.address)]
    );
    assert_eq!(index.pending_upgrade(), None);
    assert_eq!(
        index.try_cancel_upgrade(),
        Err(Ok(IndexError::UpgradeNotProposed.into()))
    );
}

#[test]
fn propose_upgrade_requires_the_admin() {
    let env = Env::default();
    let admin = Address::generate(&env);
    let index = deploy(&env, &admin, 1, 86_400);
    let stranger = Address::generate(&env);
    let hash = BytesN::from_array(&env, &[7; 32]);
    let result = index
        .mock_auths(&[MockAuth {
            address: &stranger,
            invoke: &MockAuthInvoke {
                contract: &index.address,
                fn_name: "propose_upgrade",
                args: (hash.clone(),).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .try_propose_upgrade(&hash);
    assert_auth_failure(result);
    assert_eq!(index.pending_upgrade(), None);
}
