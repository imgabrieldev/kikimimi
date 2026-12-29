use recorder_core::adapters::driving::cli::{run, USAGE};

fn kept(name: &str) -> String {
    format!("{}/../../fixtures/{name}.jsonl", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn two_people_at_once_come_out_whole_from_a_kept_call() {
    let printed = run(&["replay".into(), kept("two-at-once"), "Davi".into()]).unwrap();
    assert_eq!(
        printed,
        "    1.0 Ana: So the budget for March is closed.\n    2.0 Bia: Wait, which one?\n    6.0 Davi: The second one.\n"
    );
    assert_eq!(run(&["else".into()]), Err(USAGE.into()));
}

#[test]
fn a_kept_huddle_says_who_said_what() {
    let others =
        "    1.0 Ana Lima: Bom dia, gente.\n    2.3 Ana Lima: Fechamos o painel?\n    4.6 Caio Reis: Sim, ontem.\n";
    let replay = ["replay".to_string(), kept("a-huddle")];
    assert_eq!(run(&replay), Ok(format!("{others}    6.5 Davi: Boa.\n")));
    let by_name = [&replay[..], &["Davi Dias".to_string()]].concat();
    assert_eq!(run(&by_name), Ok(format!("{others}    6.5 Davi Dias: Boa.\n")));
}

#[test]
fn a_kept_call_has_the_words_of_its_sound_and_the_names_of_its_captions() {
    let printed = run(&["replay".into(), kept("a-call"), "Davi Melo".into()]).unwrap();
    let lines = [
        "    1.0 Ana Lima: Bom dia, gente.",
        "    2.0 Ana Lima: Fechou o painel?",
        "    3.4 Caio Reis: Fechou.",
        "    4.0 Caio Reis: Ontem à noite.",
        "    6.0 Davi Melo: Que bom, eu aviso o cliente.",
    ];
    assert_eq!(printed.lines().collect::<Vec<_>>(), lines);
}
