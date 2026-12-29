mod fetching;
mod listening;
mod real;

use std::cell::{Cell, RefCell};

use recorder_core::adapters::driven::transcriber::memory::MemoryTranscriber;
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::outbox::Trouble;
use recorder_core::domain::recording::Recording;
use recorder_core::domain::speech::Speech;
use recorder_core::ports::driven::transcriber::{Transcriber, TranscriberError};

use super::START;

/// One that has nothing yet of what it needs.
fn contract(transcriber: &dyn Transcriber) {
    let missing = transcriber.missing();
    assert!(missing > 0);
    let stop_at = |calls: u32| {
        let count = Cell::new(0);
        transcriber.fetch(&|_| {
            count.set(count.get() + 1);
            count.get() <= calls
        })
    };
    assert_eq!(stop_at(0), Err(TranscriberError::Stopped));
    assert!(transcriber.missing() > 0);
    let heard = RefCell::new(Vec::new());
    let done = transcriber.fetch(&|share| {
        heard.borrow_mut().push(share);
        true
    });
    assert_eq!(done, Ok(()));
    let heard = heard.into_inner();
    assert!(heard.windows(2).all(|two| two[0] <= two[1]) && heard.iter().all(|share| *share <= 100), "{heard:?}");
    assert_eq!(transcriber.missing(), 0);
    assert_eq!(transcriber.fetch(&|_| true), Ok(()), "it is all here");

    // A huddle that nothing was heard in has no sound.
    let mut empty = Recording::begin(MeetingCode::huddle(), String::new(), START);
    empty.duration = 5000;
    assert_eq!(transcriber.words(&empty, &|_| true), Ok(Speech::default()));
    assert_eq!(transcriber.words(&empty, &|_| false), Err(TranscriberError::Stopped));
}

#[test]
fn memory() {
    let transcriber = MemoryTranscriber::default();
    transcriber.lack(5);
    contract(&transcriber);
    transcriber.fail_next(Trouble::DiskFull);
    let failed = Err(TranscriberError::Failed(Trouble::DiskFull));
    let empty = Recording::begin(MeetingCode::huddle(), String::new(), START);
    assert_eq!(transcriber.words(&empty, &|_| true), failed);
    assert!(transcriber.words(&empty, &|_| true).is_ok(), "after it everything works again");
}
