extern crate std;

use super::*;
use soroban_sdk::{testutils::Address as _, Env};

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
