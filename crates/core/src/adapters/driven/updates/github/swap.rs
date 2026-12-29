//! Two folders change places in one step. Between two steps there would be no app where the user has it, and whatever
//! refuses the second can refuse to undo the first.

use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

pub(super) fn swap(one: &Path, other: &Path) -> io::Result<()> {
    let of = |path: &Path| CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other);
    let (one, other) = (of(one)?, of(other)?);
    // SAFETY: both paths end with a zero and outlive the call.
    #[cfg(target_os = "macos")]
    let done = unsafe { libc::renamex_np(one.as_ptr(), other.as_ptr(), libc::RENAME_SWAP) };
    // SAFETY: the same.
    #[cfg(target_os = "linux")]
    let done =
        unsafe { libc::renameat2(libc::AT_FDCWD, one.as_ptr(), libc::AT_FDCWD, other.as_ptr(), libc::RENAME_EXCHANGE) };
    if done == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
