// What the Mac's one decides stands apart from what it asks of macOS, so that it is tested on every computer.
#[cfg(any(target_os = "macos", test))]
mod asking;
#[cfg(any(target_os = "macos", test))]
mod film;
#[cfg(any(target_os = "macos", test))]
mod frame;
#[cfg(target_os = "macos")]
pub mod mac;
pub mod memory;
#[cfg(any(target_os = "macos", test))]
mod mixdown;
#[cfg(any(target_os = "macos", test))]
mod outline;
#[cfg(any(target_os = "macos", test))]
mod page;
#[cfg(any(target_os = "macos", test))]
mod ring;
#[cfg(any(target_os = "macos", test))]
mod runs;
#[cfg(any(target_os = "macos", test))]
mod slack;
#[cfg(any(target_os = "macos", test))]
mod threads;
#[cfg(any(target_os = "macos", test))]
mod upkeep;
