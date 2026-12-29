//! The new one goes where this one is, and somebody outside of both sees to it that one of them opens.

use std::fs;
use std::io;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use super::bundle::{can_be_replaced, clear};
use super::{broken, run, GithubUpdates, BUNDLE, FELL_BACK, OPENED, OUT_OF_SIGHT, UPDATE};
use crate::domain::update::{Fault, Release};

const HELPER: &str = "helper.sh";
/// The rest of it. What it has to know stands before that.
const HELPS: &str = include_str!("helper.sh");
/// Both apps are where they belong. Without it the helper takes the change for one that was cut.
const DONE: &str = "done";
/// How often the helper looks, in a second.
const LOOKS: u128 = 5;

pub(super) fn put_in_place(updates: &GithubUpdates, release: &Release, in_sight: bool) -> Result<(), Fault> {
    let app = updates.app()?;
    let new = updates.is_ready(release)?;
    if !can_be_replaced(app) {
        return Err(Fault::NotAllowed);
    }
    let before = updates.home.join("before").join(BUNDLE);
    clear(&updates.home.join("before")).map_err(broken)?;
    for note in [DONE, OPENED] {
        let _ = fs::remove_file(updates.home.join(note));
    }
    updates.note(UPDATE, release.version).map_err(broken)?;
    let done = change(updates, app, &new, &before, release, in_sight);
    if done.is_err() {
        updates.forget();
    }
    done
}

fn change(
    updates: &GithubUpdates,
    app: &Path,
    new: &Path,
    before: &Path,
    release: &Release,
    in_sight: bool,
) -> Result<(), Fault> {
    // Before anything is moved: if this app ends in the middle of it, the helper puts back what was there.
    let mut helper = updates.start_helper(app, before, release, in_sight).map_err(broken)?;
    let done = updates.exchange(app, new, before).and_then(|()| fs::write(updates.home.join(DONE), "").map_err(broken));
    if done.is_err() {
        let _ = helper.kill();
        let _ = helper.wait();
        updates.put_back(app, new, before);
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
    fn forget(&self) {
        let _ = fs::remove_file(self.home.join(UPDATE));
    }

    fn exchange(&self, app: &Path, new: &Path, before: &Path) -> Result<(), Fault> {
        self.carry(app, before)?;
        self.carry(new, app)
    }

    /// Undoes as much of it as was done.
    fn put_back(&self, app: &Path, new: &Path, before: &Path) {
        if !before.exists() {
            return;
        }
        if app.exists() && self.carry(app, new).is_err() {
            return;
        }
        let _ = self.carry(before, app);
    }

    /// Moves an app in one step. From one disk to another there is no such step: then it is copied, and has its name when
    /// it is whole.
    fn carry(&self, from: &Path, to: &Path) -> Result<(), Fault> {
        match fs::rename(from, to) {
            Err(error) if error.kind() == io::ErrorKind::CrossesDevices => self.copy(from, to),
            moved => moved.map_err(refused),
        }
    }

    fn copy(&self, from: &Path, to: &Path) -> Result<(), Fault> {
        let partial = to.with_extension("partial");
        let _ = fs::remove_dir_all(&partial);
        let copied = run(Command::new(&self.tools.ditto).arg(from).arg(&partial))
            .and_then(|_| fs::rename(&partial, to).map_err(refused));
        if copied.is_err() {
            let _ = fs::remove_dir_all(&partial);
            return copied;
        }
        fs::remove_dir_all(from).map_err(|error| {
            // Some of it may be gone. What is in the copy goes back into it.
            let _ = run(Command::new(&self.tools.ditto).arg(to).arg(from));
            let _ = fs::remove_dir_all(to);
            refused(error)
        })
    }

    /// ⚠️ In a group of its own: when an app ends, the system ends everything that is left in its group.
    fn start_helper(&self, app: &Path, before: &Path, release: &Release, in_sight: bool) -> io::Result<Child> {
        let script = self.home.join(HELPER);
        fs::write(&script, self.helper(app, before, release, in_sight))?;
        let log = fs::File::create(self.home.join("log"))?;
        let mut shell = Command::new("/bin/sh");
        shell.arg(&script).stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut shell, 0);
        shell.spawn()
    }

    fn helper(&self, app: &Path, before: &Path, release: &Release, in_sight: bool) -> String {
        let of = |path: &Path| quoted(&path.to_string_lossy());
        let looks = (self.patience.as_millis() * LOOKS / 1000).max(1);
        let programs = app.join("Contents/MacOS");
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
            format!("in_sight={}", if in_sight { "yes" } else { "no" }),
            format!("out_of_sight={OUT_OF_SIGHT}"),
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
