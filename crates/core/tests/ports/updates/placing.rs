use std::fs::{self, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};

use recorder_core::domain::update::{Came, Fault, Release, Sight};
use recorder_core::ports::driven::updates::Updates;

use super::bench::{Bench, Made};
use super::{in_front, seen, version, Computer};

/// With 0.3.0 fetched, looked at and signed.
fn ready() -> (Bench, Release) {
    let bench = Bench::new();
    let release = with(&bench, bench.made("0.3.0"));
    (bench, release)
}

fn with(bench: &Bench, made: Made) -> Release {
    let release = bench.publish(made, "0.3.0");
    bench.updates().fetch(&release, &|_| true).unwrap();
    release
}

/// The version that is in the folder of the programs, and there is nothing else in it.
fn in_place(bench: &Bench) -> String {
    let names: Vec<_> = fs::read_dir(bench.programs()).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    assert_eq!(names, ["Kikimimi.app"]);
    bench.updates().mine().to_string()
}

fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, Permissions::from_mode(mode)).unwrap();
}

#[test]
fn the_new_one_opens_when_the_old_one_has_ended_and_not_before() {
    let (bench, release) = ready();
    bench.updates().put_in_place(&release, &in_front()).unwrap();
    assert_eq!(in_place(&bench), "0.3.0");
    std::thread::sleep(std::time::Duration::from_millis(600));
    assert_eq!(bench.opened(), [""; 0], "two of them would write to the same folder");
    bench.app();
    assert_eq!(bench.opened(), ["the app"]);
    assert_eq!(bench.here(), ["log", "scene", "update"], "nothing else is needed any more");
    // SAFETY: it has nothing to go wrong.
    let ours = unsafe { libc::getpgrp() };
    assert_ne!(bench.group_of_the_helper(), ours, "what is left in the group of an app ends with it");
}

#[test]
fn only_an_app_that_had_the_keyboard_opens_in_front() {
    for (sight, opened) in
        [(Sight::Behind, "-g the app --args --behind"), (Sight::Out, "-g the app --args --out-of-sight")]
    {
        let (bench, release) = ready();
        bench.updates().put_in_place(&release, &seen(sight)).unwrap();
        bench.app();
        assert_eq!(bench.opened(), [opened]);
    }
}

/// The system takes an app for open that has just ended.
#[test]
fn an_app_that_is_not_opened_at_once_is_opened_a_little_later() {
    let (bench, release) = ready();
    bench.refuses_to_open(3);
    bench.updates().put_in_place(&release, &in_front()).unwrap();
    bench.end_the_app();
    bench.until("it opens at the fourth time", || bench.opened().len() == 4);
    bench.updates().has_opened();
    bench.until("the helper is done", || !bench.home.join("helper.sh").exists());
    assert_eq!(in_place(&bench), "0.3.0");
}

#[test]
fn an_app_that_does_not_end_is_ended() {
    let (bench, release) = ready();
    bench.updates().put_in_place(&release, &in_front()).unwrap();
    bench.until("the old one ends", || bench.has_the_app_ended());
    bench.until("the new one opens", || !bench.opened().is_empty());
}

/// One that ends at once, one that stands there and says nothing, and one that does not even hear that it should end.
#[test]
fn a_new_one_that_does_not_open_is_ended_and_the_old_one_comes_back() {
    for does in ["exit 1", "trap 'echo > \"$hears\"; exit' TERM", "trap '' TERM"] {
        let bench = Bench::new();
        let mut made = bench.made("0.3.0");
        let [process, hears] = ["process", "hears"].map(|name| bench.programs().with_file_name(name));
        let (id, heard) = (process.display(), hears.display());
        made.program = format!("echo $$ > '{id}'\nhears='{heard}'\n{does}\n{}", made.program);
        let release = with(&bench, made);
        // Of another time.
        fs::write(bench.home.join("opened"), "0.3.0").unwrap();
        bench.updates().put_in_place(&release, &in_front()).unwrap();
        *bench.does_the_next_open.lock().unwrap() = false;
        bench.end_the_app();
        bench.until("the old one is back", || bench.home.join("fell-back").exists() && in_place_is(&bench, "0.2.0"));
        // The one that ended at once was started twice.
        let times = if does == "exit 1" { 3 } else { 2 };
        bench.until("it opens", || bench.opened().len() >= times);
        assert_eq!(bench.opened().len(), times);
        let last = bench.opened().pop();
        assert_eq!(last.unwrap(), "-g the app --args --behind", "somebody may be at something else after a minute");
        bench.until("nothing of it is kept", || !bench.home.join("Kikimimi-0.3.0.zip").exists());
        let process = fs::read_to_string(process).unwrap();
        let is_there =
            Command::new("kill").args(["-0", process.trim()]).stderr(Stdio::null()).status().unwrap().success();
        assert!(!is_there, "two of them would write to the same folder");
        assert_eq!(hears.exists(), does.contains("hears"), "it is told first, and has the time to put things in order");
        let updates = bench.updates();
        assert_eq!(updates.came_of_the_last(), Some(Came::FellBack { version: version("0.3.0") }));
        assert_eq!(in_place(&bench), "0.2.0");
    }
}

fn in_place_is(bench: &Bench, name: &str) -> bool {
    bench.app_folder().exists() && bench.updates().mine() == version(name)
}

#[test]
fn an_app_that_ends_in_the_middle_of_the_change_finds_the_old_one_in_its_place() {
    let (bench, release) = ready();
    let mut updates = bench.updates();
    // As it is until the two change places.
    updates.tools.swap = |_, _| Ok(());
    updates.put_in_place(&release, &in_front()).unwrap();
    bench.end_the_app();
    bench.until("the old one opens", || !bench.opened().is_empty());
    std::thread::sleep(updates.patience + std::time::Duration::from_secs(1));
    assert_eq!((bench.opened().len(), in_place(&bench)), (1, "0.2.0".into()), "it is not taken for the new one");
    assert_eq!(updates.fell_back(), None);
    assert_eq!(bench.updates().came_of_the_last(), None, "nothing is known of the new one");
}

#[test]
fn a_system_that_refuses_the_change_leaves_everything_where_it_was() {
    let (bench, release) = ready();
    // Of another time, when this version did not start.
    fs::write(bench.home.join("fell-back"), "0.3.0").unwrap();
    let mut updates = bench.updates();
    updates.tools.swap = |_, _| Err(io::ErrorKind::PermissionDenied.into());
    assert_eq!(updates.put_in_place(&release, &in_front()), Err(Fault::NotAllowed));
    assert_eq!(in_place(&bench), "0.2.0");
    assert_eq!((updates.came_of_the_last(), updates.take_scene()), (None, None), "nothing came of this one");
    bench.end_the_app();
    std::thread::sleep(std::time::Duration::from_millis(600));
    assert_eq!(bench.opened(), [""; 0], "whoever would open it is gone too");
    assert_eq!(bench.updates().put_in_place(&release, &in_front()), Ok(()), "it is still here for another time");
}

#[test]
fn a_folder_that_the_user_may_not_change_is_left_alone() {
    let (bench, release) = ready();
    mode(&bench.programs(), 0o555);
    assert_eq!(bench.updates().put_in_place(&release, &in_front()), Err(Fault::NotAllowed));
    mode(&bench.programs(), 0o755);
    assert_eq!(in_place(&bench), "0.2.0");
    assert_eq!(bench.here(), ["Kikimimi-0.3.0.zip", "new"], "nothing was begun");
}

#[test]
fn only_the_version_that_was_fetched_is_put_in_place() {
    let (bench, release) = ready();
    let another = Release { version: version("0.4.0"), ..release };
    assert!(bench.updates().put_in_place(&another, &in_front()).is_err());
    assert_eq!(in_place(&bench), "0.2.0");
}

#[test]
fn only_the_new_one_says_that_it_has_opened() {
    let (bench, release) = ready();
    bench.updates().has_opened();
    assert!(!bench.home.join("opened").exists(), "nobody waits for it");
    bench.updates().put_in_place(&release, &in_front()).unwrap();
    bench.updates().has_opened();
    assert_eq!(fs::read_to_string(bench.home.join("opened")).unwrap(), "0.3.0");
}

/// `/dev/shm` is another disk than the one the tests write to, and no app can be moved from one to another in one step.
/// Only Linux has it.
#[cfg(target_os = "linux")]
mod from_another_disk {
    use super::*;

    fn ready() -> (Bench, Release, tempfile::TempDir) {
        let elsewhere = tempfile::tempdir_in("/dev/shm").unwrap();
        let bench = Bench::with_home(tempfile::tempdir().unwrap(), elsewhere.path().join("home"));
        let release = with(&bench, bench.made("0.3.0"));
        (bench, release, elsewhere)
    }

    #[test]
    fn the_new_one_is_copied() {
        let (bench, release, _elsewhere) = ready();
        bench.updates().put_in_place(&release, &in_front()).unwrap();
        assert_eq!(in_place(&bench), "0.3.0");
        assert!(bench.home.join("before/Kikimimi.app").exists() && !bench.home.join("new/Kikimimi.app").exists());
        bench.app();
        assert_eq!(bench.opened(), ["the app"]);
    }

    #[test]
    fn a_copy_that_does_not_work_leaves_the_old_one_where_it_was() {
        let (bench, release, _elsewhere) = ready();
        let mut updates = bench.updates();
        updates.tools.ditto = "/bin/false".into();
        assert!(updates.put_in_place(&release, &in_front()).is_err());
        assert_eq!(in_place(&bench), "0.2.0");
    }
}
