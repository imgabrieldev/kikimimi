use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::adapters::driven::storage_error;
use crate::ports::driven::downloads::Downloads;
use crate::ports::driven::{Content, StorageError};

/// What it has, by name.
#[derive(Default)]
pub struct MemoryDownloads(pub Mutex<BTreeMap<String, Vec<u8>>>);

impl Downloads for MemoryDownloads {
    fn put(&self, name: &str, file: &Content) -> Result<PathBuf, StorageError> {
        let mut bytes = Vec::new();
        file.read().and_then(|mut file| file.read_to_end(&mut bytes)).map_err(storage_error)?;
        let mut there = self.0.lock().expect("the downloads' lock");
        let name = free(name, |name| there.contains_key(name));
        there.insert(name.clone(), bytes);
        Ok(Path::new("/downloads").join(name))
    }
}

pub struct FolderDownloads {
    folder: PathBuf,
    /// One copy at a time. Two recordings of a meeting on one day have one name, and would be written into one another.
    turn: Mutex<()>,
}

impl FolderDownloads {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder, turn: Mutex::new(()) }
    }
}

impl Downloads for FolderDownloads {
    fn put(&self, name: &str, file: &Content) -> Result<PathBuf, StorageError> {
        let _turn = self.turn.lock().expect("the downloads' turn");
        fs::create_dir_all(&self.folder).map_err(storage_error)?;
        // Under a name that says so, until all of it is there.
        let partial = self.folder.join(format!(".{name}.partial"));
        let place = copy(file, &partial).and_then(|()| {
            let place = self.folder.join(free(name, |name| self.folder.join(name).exists()));
            fs::rename(&partial, &place).map(|()| place)
        });
        place.map_err(|error| {
            let _ = fs::remove_file(&partial);
            storage_error(error)
        })
    }
}

fn copy(file: &Content, to: &Path) -> io::Result<()> {
    match file {
        // The system's own copy. On a Mac it takes no more room until one of the two changes.
        Content::OnDisk(path) => fs::copy(path, to).map(|_| ()),
        Content::Here(bytes) => fs::write(to, bytes),
    }
}

/// `daily.mp4`, or `daily (2).mp4` when there is one.
fn free(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, ""));
    let numbered = (2..).map(|number| format!("{stem} ({number}).{extension}"));
    std::iter::once(name.to_string()).chain(numbered).find(|name| !taken(name)).expect("there is always another number")
}
