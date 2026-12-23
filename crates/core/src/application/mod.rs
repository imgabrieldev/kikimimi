//! What the app does. Each use case gets its ports; none makes an adapter, and only `finish` is called by others.

pub mod complete;
pub mod finish;
pub mod library;
pub mod live;
pub mod recover;
