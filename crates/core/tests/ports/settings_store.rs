use recorder_core::adapters::driven::settings_store::{FileSettings, MemorySettings};
use recorder_core::domain::language::Language;
use recorder_core::domain::settings::{Look, Scribe, Settings};
use recorder_core::ports::driven::settings_store::SettingsStore;

fn contract(store: &dyn SettingsStore) {
    assert_eq!(store.load().unwrap(), None);
    let mine = Settings {
        own_name: "Ana".into(),
        record_automatically: false,
        huddles: false,
        backup_folder: "/x".into(),
        caption_language: String::new(),
        transcription: Scribe::Parakeet,
        look: Look::Dark,
        language: Some(Language::English),
        update_by_itself: false,
    };
    store.save(&mine).unwrap();
    assert_eq!(store.load().unwrap(), Some(mine));
}

#[test]
fn memory() {
    contract(&MemorySettings::default());
}

#[test]
fn file() {
    let dir = tempfile::tempdir().unwrap();
    contract(&FileSettings(dir.path().join("settings.json")));
    std::fs::write(dir.path().join("settings.json"), r#"{"own_name":"Bia"}"#).unwrap();
    let short = FileSettings(dir.path().join("settings.json")).load().unwrap().unwrap();
    assert!(
        short.record_automatically && short.huddles && short.update_by_itself,
        "what a file does not say is the default"
    );
    assert_eq!((short.caption_language.as_str(), short.look, short.language), ("pt-BR", Look::System, None));
}
