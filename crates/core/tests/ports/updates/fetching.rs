use std::fs;
use std::path::Path;

use recorder_core::domain::update::{Fault, May, Release};
use recorder_core::ports::driven::updates::{UpdateError, Updates};

use super::bench::{address, Bench, Made, Mood, LASTING};
use super::{in_front, version};

const PART: usize = 3000;

fn failed(why: Fault) -> Result<(), UpdateError> {
    Err(UpdateError::Failed(why))
}

fn fetch(bench: &Bench, release: &Release) -> Result<(), UpdateError> {
    bench.updates().fetch(release, &|_| true)
}

/// With 0.3.0 out and nothing wrong.
fn ready() -> (Bench, Release) {
    let bench = Bench::new();
    let release = bench.publish(bench.made("0.3.0"), "0.3.0");
    (bench, release)
}

/// How the new one is signed.
fn signature(bench: &Bench) -> String {
    fs::read_to_string(bench.home.join("new/Kikimimi.app/Contents/signature")).unwrap().trim().into()
}

#[test]
fn the_newest_one_is_told_as_it_is_even_when_it_is_this_one_or_older() {
    for name in ["0.3.0", "0.2.0", "0.1.9"] {
        let bench = Bench::new();
        let release = bench.publish(bench.made(name), name);
        assert_eq!(bench.updates().newest(), Ok(Some(release)));
        assert_eq!(bench.server.asked(), ["/latest/download/latest.json"]);
    }
}

#[test]
fn whoever_looks_hears_why_nothing_is_known() {
    let (bench, _) = ready();
    for (mood, why) in [
        (Mood::Says("429 Too Many Requests"), Fault::Busy),
        (Mood::Says("502 Bad Gateway"), Fault::Busy),
        (Mood::Says("403 Forbidden"), Fault::Other { said: "HTTP 403".into() }),
    ] {
        bench.server.is(mood);
        assert_eq!(bench.updates().newest(), Err(why));
    }
    bench.server.is(Mood::Well);
    for wrong in
        ["<html>Sign in to this network</html>", r#"{"version":"0.3.0","file":"../x.zip","bytes":1,"sha256":""}"#]
    {
        bench.server.has("/latest/download/latest.json", wrong.as_bytes());
        let said = bench.updates().newest();
        assert!(matches!(&said, Err(Fault::Other { said }) if said.starts_with("latest.json: ")), "{said:?}");
    }
    let mut updates = bench.updates();
    updates.releases = "http://127.0.0.1:1".into();
    assert_eq!(updates.newest(), Err(Fault::Offline));
}

#[test]
fn a_download_that_was_cut_goes_on_from_where_it_was() {
    for mood in [Mood::Cuts(PART), Mood::CutsUnnoticed(PART)] {
        let (bench, release) = ready();
        bench.server.is(mood);
        assert_eq!(fetch(&bench, &release), failed(Fault::Offline));
        assert_eq!(bench.here(), ["Kikimimi-0.3.0.zip.partial"], "it has its name when it is the right one");
        bench.server.is(Mood::Well);
        assert_eq!(fetch(&bench, &release), Ok(()));
        assert_eq!(bench.here(), ["Kikimimi-0.3.0.zip", "new"]);
        assert_eq!(bench.server.asked(), [address(&release), format!("{} from {PART}", address(&release))]);
    }
}

#[test]
fn what_is_here_and_cannot_be_the_beginning_of_it_is_fetched_from_the_beginning() {
    for (mood, asked) in [(Mood::KnowsNoParts, 1), (Mood::HasNoSuchPart, 2)] {
        let (bench, release) = ready();
        fs::create_dir(&bench.home).unwrap();
        fs::write(bench.home.join("Kikimimi-0.3.0.zip.partial"), [1; PART]).unwrap();
        bench.server.is(mood);
        assert_eq!(fetch(&bench, &release), Ok(()));
        assert_eq!(bench.server.asked().len(), asked);
    }
    let (bench, release) = ready();
    fs::create_dir(&bench.home).unwrap();
    fs::write(bench.home.join("Kikimimi-0.3.0.zip.partial"), vec![1; release.bytes as usize + 1]).unwrap();
    assert_eq!(fetch(&bench, &release), Ok(()));
    assert_eq!(bench.server.asked(), [address(&release)], "it is longer than all of it");
}

#[test]
fn what_is_not_the_archive_that_was_promised_is_thrown_away() {
    let (bench, release) = ready();
    let right = bench.server.files.lock().unwrap()[&address(&release)].clone();
    let mut damaged = right.clone();
    damaged[PART] ^= 1;
    for (what, wrong) in
        [("damaged", damaged), ("shorter", right[..PART].to_vec()), ("longer", [&right[..], &right[..]].concat())]
    {
        bench.server.has(&address(&release), &wrong);
        assert_eq!(fetch(&bench, &release), failed(Fault::WrongFile), "{what}");
        assert_eq!(bench.here(), [""; 0], "{what}");
    }
}

#[test]
fn what_never_ends_is_not_read_to_its_end() {
    let (bench, release) = ready();
    bench.server.has(&address(&release), &vec![0; 20_000_000]);
    let told = std::cell::Cell::new(0);
    let go_on = |share| {
        assert!(share < 100, "the last hundredth is for making it ready");
        told.set(told.get() + 1);
        true
    };
    assert_eq!(bench.updates().fetch(&release, &go_on), failed(Fault::WrongFile));
    assert!(told.get() < 50, "{} pieces were read", told.get());
}

#[test]
fn an_archive_that_is_here_is_not_fetched_again_and_is_looked_at_again() {
    let (bench, release) = ready();
    assert_eq!(fetch(&bench, &release), Ok(()));
    bench.server.asked();
    assert_eq!(fetch(&bench, &release), Ok(()));
    assert_eq!(bench.server.asked(), [""; 0]);
    fs::write(bench.home.join(&release.file), vec![0; release.bytes as usize]).unwrap();
    assert_eq!(fetch(&bench, &release), failed(Fault::WrongFile));
    assert_eq!(fetch(&bench, &release), Ok(()));
    fs::write(bench.home.join(&release.file), [0; PART]).unwrap();
    assert_eq!(fetch(&bench, &release), Ok(()), "a part under the name of the whole is no beginning");
}

#[test]
fn stopping_leaves_what_is_here_for_another_time() {
    let bench = Bench::new();
    // Large enough to come in many pieces. A computer can have all of a small one at once.
    let mut made = bench.made("0.3.0");
    made.program += &format!("\n# {}", "x".repeat(300_000));
    let release = bench.publish(made, "0.3.0");
    assert_eq!(bench.updates().fetch(&release, &|share| share < 30), Err(UpdateError::Stopped));
    assert_eq!(bench.here(), ["Kikimimi-0.3.0.zip.partial"]);
    assert_eq!(fetch(&bench, &release), Ok(()));
    assert!(bench.server.asked()[1].contains(" from "));
}

#[test]
fn whoever_waits_hears_why_nothing_comes() {
    let (bench, release) = ready();
    bench.server.is(Mood::Says("503 Service Unavailable"));
    assert_eq!(fetch(&bench, &release), failed(Fault::Busy));
    let mut updates = bench.updates();
    updates.releases = "http://127.0.0.1:1".into();
    assert_eq!(updates.fetch(&release, &|_| true), failed(Fault::Offline));
}

#[test]
fn nothing_is_begun_when_the_disk_has_no_room_for_it() {
    let (bench, mut release) = ready();
    release.bytes = u64::MAX / 8;
    assert_eq!(fetch(&bench, &release), failed(Fault::DiskFull));
    assert_eq!(bench.server.asked(), [""; 0]);
}

/// Whatever is written to `/dev/full` finds no room, and only Linux has it.
#[cfg(target_os = "linux")]
#[test]
fn a_disk_that_somebody_else_fills_meanwhile_is_told_as_full() {
    let (bench, release) = ready();
    fs::create_dir(&bench.home).unwrap();
    std::os::unix::fs::symlink("/dev/full", bench.home.join("Kikimimi-0.3.0.zip.partial")).unwrap();
    assert_eq!(fetch(&bench, &release), failed(Fault::DiskFull));
}

#[test]
fn what_an_update_before_this_one_left_is_erased_and_its_notes_stay() {
    let (bench, release) = ready();
    fs::create_dir_all(bench.home.join("before/Kikimimi.app")).unwrap();
    for name in ["Kikimimi-0.2.9.zip", "Kikimimi-0.2.9.zip.partial", "log", "update", "fell-back"] {
        fs::write(bench.home.join(name), "0.2.9").unwrap();
    }
    assert_eq!(fetch(&bench, &release), Ok(()));
    assert_eq!(bench.here(), ["Kikimimi-0.3.0.zip", "fell-back", "new", "update"]);
}

#[test]
fn the_only_app_there_is_left_is_not_erased() {
    let (bench, release) = ready();
    let before = bench.home.join("before/Kikimimi.app");
    fs::create_dir_all(before.parent().unwrap()).unwrap();
    fs::rename(bench.app_folder(), &before).unwrap();
    let _ = fetch(&bench, &release);
    assert!(before.join("Contents/MacOS/Kikimimi").exists());
}

#[test]
fn an_archive_with_anything_but_the_promised_app_in_it_is_refused() {
    let app = |change: &dyn Fn(&Bench, &mut Made)| {
        let bench = Bench::new();
        let mut made = bench.made("0.3.0");
        change(&bench, &mut made);
        let release = bench.publish(made, "0.3.0");
        (bench, release)
    };
    let folder = |make: &dyn Fn(&Bench, &Path)| {
        let bench = Bench::new();
        let folder = tempfile::tempdir().unwrap();
        make(&bench, folder.path());
        let release = bench.publish_folder(folder.path(), "0.3.0");
        (bench, release)
    };
    for (what, (bench, release)) in [
        ("another app", app(&|_, made| made.identifier = "com.example.other")),
        ("another version", app(&|_, made| made.version = "0.2.9".into())),
        ("no version", app(&|_, made| made.version = "new".into())),
        (
            "two things",
            folder(&|bench, folder| {
                bench.made("0.3.0").at(&folder.join("Kikimimi.app"));
                fs::write(folder.join("Read me"), "").unwrap();
            }),
        ),
        ("another name", folder(&|bench, folder| bench.made("0.3.0").at(&folder.join("Other.app")))),
        (
            "a link",
            folder(&|bench, folder| {
                let elsewhere = bench.programs().join("Elsewhere.app");
                bench.made("0.3.0").at(&elsewhere);
                std::os::unix::fs::symlink(elsewhere, folder.join("Kikimimi.app")).unwrap();
            }),
        ),
        (
            "no program",
            folder(&|bench, folder| {
                bench.made("0.3.0").at(&folder.join("Kikimimi.app"));
                fs::remove_file(folder.join("Kikimimi.app/Contents/MacOS/Kikimimi")).unwrap();
            }),
        ),
    ] {
        assert_eq!(fetch(&bench, &release), failed(Fault::WrongFile), "{what}");
        assert!(!bench.home.join("new").exists(), "{what}");
        assert!(bench.updates().put_in_place(&release, &in_front()).is_err(), "{what}");
    }
}

#[test]
fn the_app_that_runs_signs_the_new_one_and_nothing_of_the_new_one_runs() {
    let bench = Bench::new();
    let mut made = bench.made("0.3.0");
    made.signs = "echo 'designated => somebody else' > \"$1/Contents/signature\"".into();
    let release = bench.publish(made, "0.3.0");
    assert_eq!(fetch(&bench, &release), Ok(()));
    assert_eq!(signature(&bench), LASTING);
}

/// This app, with what its script does with a new one.
fn signs(bench: &Bench, does: &str) {
    let mut made = bench.made("0.2.0");
    made.signs = does.into();
    made.at(&bench.app_folder());
}

#[test]
fn a_new_one_that_the_system_would_not_know_again_is_not_taken() {
    let another = "echo 'designated => certificate leaf = H\"9\"' > \"$1/Contents/signature\"";
    for does in ["exit 1", another, "exit 0"] {
        let (bench, release) = ready();
        signs(&bench, does);
        assert_eq!(fetch(&bench, &release), failed(Fault::NotSigned), "{does}");
        assert_eq!(bench.here(), ["Kikimimi-0.3.0.zip"], "it does not have to come again");
    }
    let (bench, release) = ready();
    signs(&bench, "echo 'Kikimimi: No space left on device' >&2; exit 1");
    assert_eq!(fetch(&bench, &release), failed(Fault::DiskFull), "there is something to do about that");
}

#[test]
fn an_app_that_is_signed_for_one_build_takes_a_new_one_that_is_signed_the_same_way() {
    for mine in [Some("# designated => cdhash H\"77\""), None] {
        let (bench, release) = ready();
        let signature_of_mine = bench.app_folder().join("Contents/signature");
        fs::remove_file(&signature_of_mine).unwrap();
        if let Some(mine) = mine {
            fs::write(&signature_of_mine, mine).unwrap();
        }
        assert_eq!(fetch(&bench, &release), Ok(()));
        assert_eq!(signature(&bench), LASTING, "a lasting one is better, where it can be had");
        signs(&bench, "exit 1");
        assert_eq!(fetch(&bench, &release), Ok(()));
        assert_eq!(signature(&bench), "# designated => cdhash H\"0123\"");
    }
}

#[test]
fn an_app_that_is_not_installed_or_not_its_users_has_no_updates() {
    use std::os::unix::fs::PermissionsExt;
    let (bench, release) = ready();
    let mut updates = bench.updates();
    updates.app = None;
    assert_eq!(updates.may(), May::Nothing);
    assert_eq!(updates.mine(), version(env!("CARGO_PKG_VERSION")));
    assert!(updates.put_in_place(&release, &in_front()).is_err());
    let updates = bench.updates();
    assert_eq!(updates.may(), May::Replace);
    for folder in [bench.programs(), bench.app_folder()] {
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        assert_eq!(updates.may(), May::Tell, "{folder:?}");
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    }
}
