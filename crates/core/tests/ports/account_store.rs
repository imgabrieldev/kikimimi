use recorder_core::adapters::driven::account_store::{FileAccounts, MemoryAccounts};
use recorder_core::domain::account::{AccountId, Accounts, Service};
use recorder_core::ports::driven::account_store::AccountStore;
use recorder_core::ports::driven::StorageError;

fn contract(store: &dyn AccountStore) {
    assert_eq!(store.load().unwrap(), None, "nobody was ever asked, which is not the same as nobody there");
    let mut accounts = Accounts::first("Ana");
    accounts.signed_in(AccountId(2), Service::Google, "Ana Lima", "ana@work.example", None);
    accounts.signed_out(AccountId(2));
    store.save(&accounts).unwrap();
    assert_eq!(store.load().unwrap(), Some(accounts.clone()));
    accounts.remove(AccountId(1));
    accounts.remove(AccountId(2));
    store.save(&accounts).unwrap();
    assert_eq!(store.load().unwrap().unwrap().next(), AccountId(3), "a number is not given twice");
}

#[test]
fn memory() {
    contract(&MemoryAccounts::default());
}

#[test]
fn file() {
    let dir = tempfile::tempdir().unwrap();
    let store = FileAccounts(dir.path().join("accounts.json"));
    contract(&store);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&store.0).unwrap().permissions().mode() & 0o777, 0o600, "it says who the user is");
    }
    std::fs::write(&store.0, "{ half").unwrap();
    assert!(matches!(store.load(), Err(StorageError::Broken(_))));
}
