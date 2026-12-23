use recorder_core::adapters::driving::cli::{run, USAGE};

#[test]
fn two_people_at_once_come_out_whole_from_a_kept_call() {
    let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/two-at-once.jsonl");
    let printed = run(&["replay".into(), fixture.into(), "Davi".into()]).unwrap();
    assert_eq!(
        printed,
        "    1.0 Ana: So the budget for March is closed.\n    2.0 Bia: Wait, which one?\n    6.0 Davi: The second one.\n"
    );
    assert_eq!(run(&["else".into()]), Err(USAGE.into()));
}
