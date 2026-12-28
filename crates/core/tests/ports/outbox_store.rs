use std::fs;

use recorder_core::adapters::driven::outbox_store::{FileOutbox, MemoryOutbox};
use recorder_core::domain::outbox::{Channel, ChannelId, Outbox, Progress, Secret, Service, Trouble};
use recorder_core::ports::driven::outbox_store::OutboxStore;
use recorder_core::ports::driven::StorageError;

use super::{recording, START};

fn full() -> Outbox {
    let mut outbox = Outbox::default();
    let id = ChannelId("slack-T1-C1".into());
    outbox.add(Channel {
        id: id.clone(),
        service: Service::Slack,
        name: "#daily".into(),
        team: "Time".into(),
        private: true,
        place: "C1".into(),
        key: Secret::new("xoxb-hush"),
        limit: 1000,
    });
    let (one, two) = (recording("aaa-aaaa-aaa", 0), recording("aaa-aaaa-aaa", 60));
    assert!(outbox.choose(one.code.clone(), Some((id.clone(), true)), START));
    assert!(outbox.ask(&one.id, &id, true, START) && outbox.ask(&two.id, &id, false, START));
    outbox.progress(&one.id, &id, Progress { limit: 500, parts: 3, posted: 1, until: 60_000, transcript: true });
    outbox.failed(&one.id, &id, Trouble::Busy, Some(5000), START);
    outbox.failed(&two.id, &id, Trouble::Other { said: "no".into() }, None, START);
    outbox
}

fn contract(store: &dyn OutboxStore) {
    assert_eq!(store.load().unwrap(), Outbox::default());
    store.save(&full()).unwrap();
    assert_eq!(store.load().unwrap(), full());
    assert_eq!(store.load().unwrap().channels[0].key.reveal(), "xoxb-hush", "without it nothing can be sent");
}

#[test]
fn memory() {
    let store = MemoryOutbox::default();
    contract(&store);
    store.is_full(true);
    assert_eq!(store.save(&Outbox::default()), Err(StorageError::Full));
    assert_eq!(store.load().unwrap(), full(), "what was there stays");
}

#[test]
fn file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sending.json");
    contract(&FileOutbox(path.clone()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600, "it has keys in it");
    }
}

#[test]
fn a_file_that_cannot_be_read_is_put_aside_before_it_is_written_over() {
    let dir = tempfile::tempdir().unwrap();
    let store = FileOutbox(dir.path().join("sending.json"));
    fs::write(&store.0, "{ half").unwrap();
    assert!(matches!(store.load(), Err(StorageError::Broken(_))));
    store.save(&Outbox::default()).unwrap();
    assert_eq!(fs::read_to_string(dir.path().join("sending.broken.json")).unwrap(), "{ half");
}
