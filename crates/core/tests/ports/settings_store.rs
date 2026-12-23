use recorder_core::adapters::driven::settings_store::{FileSettings, MemorySettings};
use recorder_core::domain::settings::Settings;
use recorder_core::ports::driven::settings_store::SettingsStore;

fn contract(store: &dyn SettingsStore) {
    assert_eq!(store.load().unwrap(), Settings::default());
    assert!(store.load().unwrap().record_automatically);
    let mine = Settings {
        own_name: "Ana".into(),
        record_automatically: false,
        backup_folder: "/x".into(),
        caption_language: String::new(),
    };
    store.save(&mine).unwrap();
    assert_eq!(store.load().unwrap(), mine);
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
    let older = FileSettings(dir.path().join("settings.json")).load().unwrap();
    assert!(older.record_automatically, "what a file does not say is the default");
    assert_eq!(older.caption_language, "pt-BR");
}
