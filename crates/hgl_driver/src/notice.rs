//! What a target's driver says on standard error while it works, in every form
//! of the progress and with none: that it waits for another command, or that
//! it has counted a stop.
//!
//! A notice is a best effort and holds nothing up: it is written on a thread
//! of its own, and takes no lock that a write to a stalled reader could keep.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};

use crate::progress;

/// The notice that another command holds the workspace `directory`.
pub fn waiting(directory: &Path) -> String {
    format!(
        "hgl: waiting for another command that uses {}",
        directory.display()
    )
}

/// Says `text` on standard error, as [`say_apart`] does, in place of the line
/// that the progress draws, if it draws one. It is written to a descriptor of
/// its own, and not through `io::stderr()`: that has one lock for the process,
/// which a write to a stalled reader would keep from all others.
pub fn say(text: String) -> Receiver<()> {
    #[cfg(unix)]
    let own = std::os::fd::AsFd::as_fd(&io::stderr()).try_clone_to_owned();
    #[cfg(windows)]
    let own = std::os::windows::io::AsHandle::as_handle(&io::stderr()).try_clone_to_owned();
    match own {
        Ok(own) => say_apart(
            fs::File::from(own),
            format!("{}{text}", progress::line_start()),
        ),
        // Nothing is said, and the receiver has ended.
        Err(_) => channel().1,
    }
}

/// Writes `text` and a line end to `to` on a thread of its own, as a reader
/// that has stalled blocks the write. The receiver ends once it is written, or
/// could not be.
pub fn say_apart(mut to: impl io::Write + Send + 'static, text: String) -> Receiver<()> {
    let (written, ends) = channel();
    // Where no thread can be made, nothing is said, and `written` is dropped.
    let _ = std::thread::Builder::new().spawn(move || {
        // The line and its end are one buffer. Other writers can still come in
        // between, as `write_all` may need several writes.
        let _ = to.write_all(format!("{text}\n").as_bytes());
        drop(written);
    });
    ends
}
