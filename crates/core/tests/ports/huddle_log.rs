use std::collections::BTreeSet;

use recorder_core::adapters::driven::huddle_log::{FileHuddleLog, MemoryHuddleLog};
use recorder_core::domain::huddle::HuddleKey;
use recorder_core::ports::driven::huddle_log::HuddleLog;

fn contract(log: &dyn HuddleLog) {
    assert_eq!(log.load().unwrap(), BTreeSet::new());
    let [one, other] = ["1798036200000-431", "1798122600000-77"].map(|key| HuddleKey(key.into()));
    let both = BTreeSet::from([one.clone(), other]);
    log.save(&both).unwrap();
    assert_eq!(log.load().unwrap(), both);
    log.save(&BTreeSet::from([one.clone()])).unwrap();
    assert_eq!(log.load().unwrap(), BTreeSet::from([one]), "it is what was saved last");
}

#[test]
fn memory() {
    contract(&MemoryHuddleLog::default());
}

#[test]
fn file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("huddles.json");
    contract(&FileHuddleLog(path.clone()));
    std::fs::write(&path, r#"["17980362"#).unwrap();
    assert_eq!(FileHuddleLog(path).load(), Ok(BTreeSet::new()), "a broken file keeps no huddle out");
}
