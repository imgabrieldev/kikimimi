//! The core of Kikimimi. Dependencies point inward:
//! `bin -> adapters -> application -> ports -> domain`.

pub mod adapters;
pub mod application;
pub mod domain;
pub mod ports;
