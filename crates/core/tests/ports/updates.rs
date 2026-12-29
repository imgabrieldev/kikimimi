//! A newer version comes and takes the place of the one that runs. What only a Mac has is stood in for by small scripts,
//! so the moves, their undoing and the helper that opens the app are the real ones.

mod bench;
mod fetching;
mod placing;

use std::cell::RefCell;
use std::sync::Arc;

use recorder_core::adapters::driven::updates::memory::MemoryUpdates;
use recorder_core::domain::update::{Came, Frame, May, Release, Scene, Sight, Version};
use recorder_core::ports::driven::updates::{UpdateError, Updates};

use bench::Bench;

fn version(text: &str) -> Version {
    Version::parse(text).unwrap()
}

fn seen(sight: Sight) -> Scene {
    let frame = Some(Frame { x: -900.5, y: 40.0, width: 1180.0, height: 780.0 });
    Scene { sight, frame, full_screen: true, tab: "library".into(), recording: Some("20261223T143000Z".into()) }
}

fn in_front() -> Scene {
    seen(Sight::InFront)
}

/// A computer with the app on it, and somebody who makes releases.
trait Computer {
    /// The app that runs. After one was put in place, it is the one that opens next.
    fn app(&self) -> Arc<dyn Updates>;
    fn release(&self, version: &str, does_it_open: bool) -> Release;
}

fn contract(computer: &dyn Computer) {
    let app = computer.app();
    assert_eq!((app.may(), app.take_scene()), (May::Replace, None));
    assert_eq!((app.mine(), app.newest()), (version("0.2.0"), Ok(None)), "nothing is out yet");
    assert_eq!((app.came_of_the_last(), app.fell_back()), (None, None));

    let release = computer.release("0.3.0", true);
    assert_eq!(app.newest(), Ok(Some(release.clone())));
    assert!(app.page_of(release.version).ends_with("/tag/v0.3.0"));
    assert!(app.put_in_place(&release, &in_front()).is_err(), "it is not here yet");
    assert_eq!(app.take_scene(), None);
    assert_eq!(app.mine(), version("0.2.0"));

    assert_eq!(app.fetch(&release, &|_| false), Err(UpdateError::Stopped));
    let heard = RefCell::new(Vec::new());
    let hear = |share| {
        heard.borrow_mut().push(share);
        true
    };
    assert_eq!(app.fetch(&release, &hear), Ok(()));
    let heard = heard.into_inner();
    assert!(heard.windows(2).all(|two| two[0] <= two[1]) && heard.iter().all(|share| *share <= 100), "{heard:?}");
    assert_eq!(app.put_in_place(&release, &in_front()), Ok(()));

    let app = computer.app();
    assert_eq!(app.mine(), version("0.3.0"));
    assert_eq!((app.take_scene(), app.take_scene()), (Some(in_front()), None), "whoever opens it later opens it anew");
    let updated = Some(Came::Updated { version: version("0.3.0") });
    assert_eq!((app.came_of_the_last(), app.came_of_the_last()), (updated, updated), "until somebody was told");
    app.forget_the_last();
    assert_eq!((app.came_of_the_last(), app.fell_back()), (None, None));

    let broken = computer.release("0.4.0", false);
    assert_eq!(app.fetch(&broken, &|_| true), Ok(()));
    assert_eq!(app.put_in_place(&broken, &seen(Sight::Behind)), Ok(()));
    let app = computer.app();
    assert_eq!(app.mine(), version("0.3.0"), "the one before it is back");
    assert_eq!(app.take_scene(), Some(seen(Sight::Behind)), "as it was");
    assert_eq!(app.came_of_the_last(), Some(Came::FellBack { version: broken.version }));
    app.forget_the_last();
    assert_eq!((app.came_of_the_last(), app.fell_back()), (None, Some(broken.version)), "it is not taken again");
}

struct InMemory(Arc<MemoryUpdates>);

impl Computer for InMemory {
    fn app(&self) -> Arc<dyn Updates> {
        self.0.clone()
    }

    fn release(&self, name: &str, does_it_open: bool) -> Release {
        let release =
            Release { version: version(name), file: format!("Kikimimi-{name}.zip"), bytes: 9, sha256: "0".repeat(64) };
        self.0.publish(Some(release.clone()));
        if !does_it_open {
            self.0.break_next();
        }
        release
    }
}

#[test]
fn memory() {
    contract(&InMemory(Arc::new(MemoryUpdates::at(version("0.2.0")))));
}

#[test]
fn github() {
    contract(&Bench::new());
}
