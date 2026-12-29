//! The new one goes where this one is, and somebody outside of both sees to it that one of them opens.

use std::fs;
use std::io;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use super::bundle::{can_be_replaced, clear};
use super::{broken, run, GithubUpdates, BEHIND, BUNDLE, FELL_BACK, OPENED, OUT_OF_SIGHT, SCENE, UPDATE};
use crate::domain::update::{Fault, Release, Scene, Sight};

const HELPER: &str = "helper.sh";
/// The rest of it. What it has to know stands before that.
const HELPS: &str = include_str!("helper.sh");
/// How often the helper looks, in a second.
const LOOKS: u128 = 5;

pub(super) fn put_in_place(updates: &GithubUpdates, release: &Release, scene: &Scene) -> Result<(), Fault> {
    let app = updates.app()?;
    let new = updates.is_ready(release)?;
    if !can_be_replaced(app) {
        return Err(Fault::NotAllowed);
    }
    let before = updates.home.join("before").join(BUNDLE);
    clear(&updates.home.join("before")).map_err(broken)?;
    let _ = fs::remove_file(updates.home.join(OPENED));
    let done = change(updates, app, &new, &before, release, scene);
    if done.is_err() {
        for note in [UPDATE, SCENE] {
            let _ = fs::remove_file(updates.home.join(note));
        }
    }
    done
}

fn change(
    updates: &GithubUpdates,
    app: &Path,
    new: &Path,
    before: &Path,
    release: &Release,
    scene: &Scene,
) -> Result<(), Fault> {
    updates.note(UPDATE, release.version).map_err(broken)?;
    let told = serde_json::to_vec(scene).map_err(io::Error::from).map_err(broken)?;
    fs::write(updates.home.join(SCENE), told).map_err(broken)?;
    // Before anything is moved: if this app ends in the middle of it, the helper opens whichever is in its place.
    let mut helper = updates.start_helper(app, before, release, scene.sight).map_err(broken)?;
    let done = updates.exchange(app, new, before);
    if done.is_err() {
        // The app is where it was, and goes on.
        let _ = helper.kill();
        let _ = helper.wait();
    }
    done
}

/// What did not work where the programs are.
fn refused(error: io::Error) -> Fault {
    if error.kind() == io::ErrorKind::PermissionDenied {
        return Fault::NotAllowed;
    }
    broken(error)
}

impl GithubUpdates {
    /// The new one goes where the old one is, and the old one where it can come back from. At every moment one of them
    /// is in the app's place, whole.
    fn exchange(&self, app: &Path, new: &Path, before: &Path) -> Result<(), Fault> {
        fs::rename(new, before).map_err(broken)?;
        let Err(error) = (self.tools.swap)(before, app) else { return Ok(()) };
        fs::rename(before, new).map_err(broken)?;
        if error.kind() == io::ErrorKind::CrossesDevices {
            return self.exchange_copies(app, new, before);
        }
        Err(refused(error))
    }

    /// Nothing moves from one disk to another in one step. So both are copied first, the new one to beside the app.
    fn exchange_copies(&self, app: &Path, new: &Path, before: &Path) -> Result<(), Fault> {
        let beside = app.with_extension("partial");
        let _ = fs::remove_dir_all(&beside);
        let done = self
            .copy(app, before)
            .and_then(|()| self.copy(new, &beside))
            .and_then(|()| (self.tools.swap)(&beside, app).map_err(refused));
        let _ = fs::remove_dir_all(&beside);
        if done.is_ok() {
            let _ = fs::remove_dir_all(new);
        }
        done
    }

    fn copy(&self, from: &Path, to: &Path) -> Result<(), Fault> {
        run(Command::new(&self.tools.ditto).arg(from).arg(to)).map(drop)
    }

    /// ⚠️ In a group of its own: when an app ends, the system ends everything that is left in its group.
    fn start_helper(&self, app: &Path, before: &Path, release: &Release, sight: Sight) -> io::Result<Child> {
        let script = self.home.join(HELPER);
        fs::write(&script, self.helper(app, before, release, sight))?;
        let log = fs::File::create(self.home.join("log"))?;
        let mut shell = Command::new("/bin/sh");
        shell.arg(&script).stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut shell, 0);
        shell.spawn()
    }

    fn helper(&self, app: &Path, before: &Path, release: &Release, sight: Sight) -> String {
        let of = |path: &Path| quoted(&path.to_string_lossy());
        let looks = (self.patience.as_millis() * LOOKS / 1000).max(1);
        let programs = app.join("Contents/MacOS");
        let as_it_was = match sight {
            Sight::InFront => "",
            Sight::Behind => BEHIND,
            Sight::Out => OUT_OF_SIGHT,
        };
        [
            format!("app={}", of(app)),
            format!("before={}", of(before)),
            format!("home={}", of(&self.home)),
            format!("open={}", of(&self.tools.open)),
            format!("pgrep={}", of(&self.tools.pgrep)),
            // Of the programs in it, by their paths.
            format!("programs={}", quoted(&format!("{}/", literally(&programs.to_string_lossy())))),
            format!("version={}", release.version),
            format!("old={}", self.process),
            format!("as_it_was={as_it_was}"),
            format!("behind={BEHIND}"),
            format!("looks={looks}"),
            format!("fell_back={}", of(&self.home.join(FELL_BACK))),
            HELPS.to_string(),
        ]
        .join("\n")
    }
}

/// A text as one word of a shell.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// A text as a pattern that only it matches.
fn literally(text: &str) -> String {
    text.chars().map(|c| if r"\.[](){}*+?^$|".contains(c) { format!("\\{c}") } else { c.to_string() }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_with_anything_in_it_reaches_the_helper_as_it_is() {
        let path = "/Users/bia's $HOME/`x` \"y\"/(a) [b]+*?.app";
        let said = Command::new("/bin/sh").arg("-c").arg(format!("printf %s {}", quoted(path))).output().unwrap();
        assert_eq!(String::from_utf8(said.stdout).unwrap(), path);
        let found = |text: &str| {
            let mut grep = Command::new("grep");
            let mut grep = grep.args(["-E", "-q", &literally(path)]).stdin(Stdio::piped()).spawn().unwrap();
            io::Write::write_all(grep.stdin.as_mut().unwrap(), text.as_bytes()).unwrap();
            grep.wait().unwrap().success()
        };
        assert!(found(path) && !found(&path.replace(".app", "xapp")));
    }
}
