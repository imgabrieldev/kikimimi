//! An app as a folder: which one it is, whether it can be replaced, and how the new one is made ready.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{broken, other, run, GithubUpdates, BUNDLE};
use crate::domain::update::{Fault, Release, Version};

const IDENTIFIER: &str = "dev.imgabriel.meeting-recorder";
/// `scripts/sign-mac.sh`
const SIGNS: &str = "Contents/Resources/sign-mac.sh";

/// The app that a program is the inside of: `Kikimimi.app` for `Kikimimi.app/Contents/MacOS/Kikimimi`.
pub(super) fn around(program: &Path) -> Option<PathBuf> {
    let app = program.parent().filter(|folder| folder.ends_with("Contents/MacOS"))?.parent()?.parent()?;
    (app.extension()? == "app").then(|| app.to_path_buf())
}

/// A line of an app's `Info.plist`, which is written as text by whoever builds this app.
fn told(app: &Path, key: &str) -> Option<String> {
    let plist = fs::read_to_string(app.join("Contents/Info.plist")).ok()?;
    let (_, after) = plist.split_once(&format!("<key>{key}</key>"))?;
    let (value, _) = after.trim_start().strip_prefix("<string>")?.split_once("</string>")?;
    Some(value.trim().to_string())
}

pub(super) fn version_of(app: &Path) -> Option<Version> {
    Version::parse(&told(app, "CFBundleShortVersionString")?)
}

/// Whether its user may put something else where it is. Its folder and it itself have to be theirs to change.
pub(super) fn can_be_replaced(app: &Path) -> bool {
    app.parent().is_some_and(may_write) && may_write(app)
}

#[cfg(unix)]
fn may_write(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return false };
    // SAFETY: the path ends with a zero and outlives the call.
    unsafe { libc::access(path.as_ptr(), libc::W_OK) == 0 }
}

#[cfg(not(unix))]
fn may_write(_path: &Path) -> bool {
    false
}

/// Whether it is this app, in the version that was promised, and has a program in it.
fn is_the_one(app: &Path, release: &Release) -> bool {
    let program = told(app, "CFBundleExecutable").filter(|name| !name.is_empty() && !name.contains('/'));
    let is_there = |name: &String| app.join("Contents/MacOS").join(name).is_file();
    told(app, "CFBundleIdentifier").as_deref() == Some(IDENTIFIER)
        && version_of(app) == Some(release.version)
        && program.as_ref().is_some_and(is_there)
}

impl GithubUpdates {
    /// Takes the new one out of its archive, looks at it and signs it.
    pub(super) fn make_ready(&self, release: &Release) -> Result<(), Fault> {
        let new = self.new_one();
        let folder = self.home.join("new");
        clear(&folder).map_err(broken)?;
        run(Command::new(&self.tools.ditto).arg("-xk").arg(self.home.join(&release.file)).arg(&folder))?;
        let names: Vec<_> = fs::read_dir(&folder).map_err(broken)?.flatten().map(|entry| entry.file_name()).collect();
        // A link would lead to something that nobody looked at.
        let is_folder = fs::symlink_metadata(&new).is_ok_and(|there| there.is_dir());
        let done = if names == [BUNDLE] && is_folder && is_the_one(&new, release) {
            self.sign(&new)
        } else {
            Err(Fault::WrongFile)
        };
        if done.is_err() {
            let _ = fs::remove_dir_all(&folder);
        }
        done
    }

    /// Signs the new one as this one is, with the script of this one: nothing of the new one runs before it is in place.
    fn sign(&self, new: &Path) -> Result<(), Fault> {
        let app = self.app()?;
        let mine = self.lasting_requirement(app);
        let signed = run(Command::new(&self.tools.bash).arg(app.join(SIGNS)).arg(new));
        match (signed, mine) {
            // Another certificate is another app to the system, which keeps what the user allows under who signed it.
            (Ok(_), Some(mine)) if self.lasting_requirement(new) != Some(mine.clone()) => Err(Fault::NotSigned),
            (Ok(_), _) => Ok(()),
            (Err(Fault::DiskFull), _) => Err(Fault::DiskFull),
            (Err(_), Some(_)) => Err(Fault::NotSigned),
            // This one asks for everything again after each update as it is, and an app without any signature does not
            // even start on every Mac.
            (Err(_), None) => self.sign_for_this_build(new).map_err(|_| Fault::NotSigned),
        }
    }

    fn sign_for_this_build(&self, app: &Path) -> Result<(), Fault> {
        run(Command::new(&self.tools.codesign).args(["--force", "-s", "-"]).arg(app))?;
        run(Command::new(&self.tools.codesign).args(["--verify", "--strict"]).arg(app)).map(drop)
    }

    /// What the system knows an app by from one version to the next. `None` for one that is signed for a single build, by
    /// the checksum of its code, or not at all.
    fn lasting_requirement(&self, app: &Path) -> Option<String> {
        let said = run(Command::new(&self.tools.codesign).args(["-d", "-r-"]).arg(app)).ok()?;
        let requirement =
            said.lines().find_map(|line| Some(line.split_once("designated => ")?.1.trim().to_string()))?;
        (!requirement.contains("cdhash")).then_some(requirement)
    }

    pub(super) fn is_ready(&self, release: &Release) -> Result<PathBuf, Fault> {
        let new = self.new_one();
        is_the_one(&new, release).then_some(new).ok_or_else(|| other("it is not here"))
    }
}

/// A folder with nothing in it.
pub(super) fn clear(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => fs::create_dir_all(folder),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_program_inside_an_app_has_an_app_around_it() {
        let app = |program: &str| around(Path::new(program));
        assert_eq!(app("/Applications/Kiki 2.app/Contents/MacOS/Kikimimi"), Some("/Applications/Kiki 2.app".into()));
        for program in ["/target/debug/kikimimi", "/a/Contents/MacOS/kikimimi", "/a.app/b/c/kikimimi", "kikimimi", "/"]
        {
            assert_eq!(app(program), None, "{program}");
        }
    }
}
