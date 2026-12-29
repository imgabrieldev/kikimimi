//! The rules, with no I/O. Times are integer milliseconds: since 1970 when they come from a clock,
//! since the start of the recording when they are inside one.

pub mod account;
pub mod agenda;
pub mod call;
pub mod caption;
pub mod civil;
pub mod echo;
pub mod export;
pub mod faces;
pub mod feed;
pub mod fragments;
pub mod huddle;
pub mod huddle_watch;
pub mod language;
pub mod meeting;
pub mod message;
pub mod mosaic;
pub mod outbox;
pub mod pages;
pub mod portrait;
pub mod presence;
pub mod recording;
pub mod schedule;
pub mod search;
pub mod series;
pub mod settings;
pub mod sign;
pub mod speaker;
pub mod speech;
pub mod tape;
pub mod transcript;
pub mod turns;
pub mod update;
pub mod video;
pub mod voice;
pub mod watch;

/// Milliseconds since 1970, from the clock of the machine.
pub type EpochMs = i64;
/// Milliseconds since the recording started.
pub type OffsetMs = i64;
