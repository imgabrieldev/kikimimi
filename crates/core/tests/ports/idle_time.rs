use recorder_core::adapters::driven::idle_time::MemoryIdle;
use recorder_core::ports::driven::idle_time::IdleTime;

fn contract(idle: &dyn IdleTime) {
    assert!(idle.untouched().is_none_or(|time| time >= 0));
}

#[test]
fn memory() {
    let idle = MemoryIdle::default();
    contract(&idle);
    assert_eq!(idle.untouched(), None, "nobody can tell until somebody says it");
    idle.set(Some(130_000));
    contract(&idle);
    assert_eq!(idle.untouched(), Some(130_000));
}

#[cfg(target_os = "macos")]
#[test]
fn mac() {
    use recorder_core::adapters::driven::idle_time::MacIdle;
    contract(&MacIdle);
    assert!(MacIdle.untouched().is_some());
}
