use std::fs;

use recorder_core::adapters::driven::downloads::{FolderDownloads, MemoryDownloads};
use recorder_core::ports::driven::downloads::Downloads;
use recorder_core::ports::driven::Content;

fn contract(downloads: &dyn Downloads, read: &dyn Fn(&str) -> Vec<u8>) {
    let put = |name: &str, bytes: &[u8]| {
        let place = downloads.put(name, &Content::Here(bytes.to_vec())).unwrap();
        place.file_name().unwrap().to_str().unwrap().to_string()
    };
    assert_eq!(put("daily.mp4", b"one"), "daily.mp4");
    assert_eq!([put("daily.mp4", b"two"), put("daily.mp4", b"three")], ["daily (2).mp4", "daily (3).mp4"]);
    assert_eq!([read("daily.mp4"), read("daily (2).mp4")], [b"one".to_vec(), b"two".to_vec()], "nothing is replaced");
    let missing = Content::OnDisk("/nowhere/video.mp4".into());
    assert!(downloads.put("other.mp4", &missing).is_err());

    // Two of one name at the same time: both are there, and each has only its own.
    for round in 0..5 {
        let name = format!("long-{round}.mp4");
        let long = |byte: u8| (byte, put(&name, &vec![byte; 4_000_000]));
        let both =
            std::thread::scope(|threads| [1, 2].map(|byte| threads.spawn(move || long(byte))).map(|one| one.join()));
        for one in both {
            let (byte, name) = one.unwrap();
            assert!(read(&name) == vec![byte; 4_000_000], "{name} is not whole");
        }
    }
}

#[test]
fn memory() {
    let downloads = MemoryDownloads::default();
    contract(&downloads, &|name| downloads.0.lock().unwrap()[name].clone());
}

#[test]
fn folder() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Downloads");
    let downloads = FolderDownloads::new(folder.clone());
    contract(&downloads, &|name| fs::read(folder.join(name)).unwrap());
    let video = dir.path().join("video.mp4");
    fs::write(&video, b"video").unwrap();
    let place = downloads.put("weekly.mp4", &Content::OnDisk(video.clone())).unwrap();
    assert_eq!((fs::read(&place).unwrap(), fs::read(&video).unwrap()), (b"video".to_vec(), b"video".to_vec()));
    assert_eq!(place, folder.join("weekly.mp4"));
    let names: Vec<_> = fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names.len(), 14, "nothing half done is left behind: {names:?}");
}
