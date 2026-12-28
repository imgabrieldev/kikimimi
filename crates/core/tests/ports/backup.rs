use std::fs;

use recorder_core::adapters::driven::backup::folder::FolderBackup;
use recorder_core::adapters::driven::backup::memory::MemoryBackup;
use recorder_core::ports::driven::backup::Backup;
use recorder_core::ports::driven::StorageError;

use super::recording;

fn contract(backup: &dyn Backup, set_away: &dyn Fn(bool)) {
    let one = recording("aaa-aaaa-aaa", 0);
    assert!(!backup.has(&one.id).unwrap());
    set_away(true);
    assert_eq!(backup.copy(&one.id), Err(StorageError::Missing));
    assert_eq!(backup.has(&one.id), Err(StorageError::Missing));
    set_away(false);
    backup.copy(&one.id).unwrap();
    assert!(backup.has(&one.id).unwrap());
    backup.copy(&one.id).unwrap();
}

#[test]
fn memory() {
    let backup = MemoryBackup::default();
    contract(&backup, &|away| backup.set_away(away));
}

#[test]
fn folder() {
    let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let one = recording("aaa-aaaa-aaa", 0);
    fs::create_dir(from.path().join(one.id.as_str())).unwrap();
    for name in ["sound.mp4", "video.mp4"] {
        fs::write(from.path().join(one.id.as_str()).join(name), b"sound").unwrap();
    }
    let drive = to.path().join("My Drive");
    let away = |away: bool| {
        if away { fs::remove_dir(&drive) } else { fs::create_dir(&drive) }.unwrap();
    };
    away(false);
    contract(&FolderBackup::new(from.path(), &drive), &away);
    let copy = drive.join("Meeting Recorder").join(one.id.as_str());
    assert_eq!(fs::read(copy.join("sound.mp4")).unwrap(), b"sound");
    assert!(!copy.join("video.mp4").exists(), "it can be made again out of the rest");
}

#[test]
fn a_copy_cut_in_the_middle_does_not_count() {
    let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let one = recording("aaa-aaaa-aaa", 0);
    fs::create_dir_all(to.path().join("Meeting Recorder").join(format!(".{}.partial", one.id.as_str()))).unwrap();
    assert!(!FolderBackup::new(from.path(), to.path()).has(&one.id).unwrap());
}
