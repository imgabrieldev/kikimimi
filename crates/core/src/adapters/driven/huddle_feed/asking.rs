//! How the user comes to allow something.

use crate::ports::driven::huddle_feed::Leave;

/// What the system's own list says of an app.
pub fn answer(answer: i32) -> Leave {
    match answer {
        0 => Leave::Given,
        1 => Leave::Refused,
        _ => Leave::Unknown,
    }
}

/// What is put in front of the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Way {
    /// The system asks them.
    pub question: bool,
    /// The page of the system's settings where they can allow it themselves.
    pub page: bool,
}

/// `can_ask` is whether there is a question for it at all, and `was_in_vain` whether the user was asked before and
/// nobody knows what they said. The system can keep a question to itself that it has asked once.
pub fn way(leave: Leave, can_ask: bool, was_in_vain: bool) -> Way {
    match leave {
        Leave::Given | Leave::AfterReopening => Way { question: false, page: false },
        Leave::Refused => Way { question: false, page: true },
        Leave::Unknown => Way { question: can_ask, page: !can_ask || was_in_vain },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_answer_is_one() {
        assert_eq!([0, 1, 2, -1].map(answer), [Leave::Given, Leave::Refused, Leave::Unknown, Leave::Unknown]);
    }

    #[test]
    fn whoever_was_never_asked_is_asked_and_whoever_refused_is_shown_where_to_allow_it() {
        let shown = |leave, can_ask, was_in_vain| {
            let way = way(leave, can_ask, was_in_vain);
            (way.question, way.page)
        };
        assert_eq!(shown(Leave::Unknown, true, false), (true, false));
        assert_eq!(shown(Leave::Unknown, true, true), (true, true), "the question may not come a second time");
        assert_eq!(shown(Leave::Unknown, false, false), (false, true), "there is no question");
        for (can_ask, was_in_vain) in [(true, true), (true, false), (false, true), (false, false)] {
            assert_eq!(shown(Leave::Refused, can_ask, was_in_vain), (false, true));
            assert_eq!(shown(Leave::Given, can_ask, was_in_vain), (false, false));
            assert_eq!(shown(Leave::AfterReopening, can_ask, was_in_vain), (false, false));
        }
    }
}
