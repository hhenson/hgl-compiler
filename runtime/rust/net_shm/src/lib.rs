//! Shared memory below the network protocol (#3548, hgl_std#134 §4).
//! Only the engine interprets bytes. Report successful sends and new
//! reads to link, never a wake, a full ring or a repeated look.
//! No clocks, wait loops, threads or spill queues in the data path.
#![cfg(any(target_os = "linux", target_os = "macos"))]

mod launch;
mod mapping;
#[cfg(test)]
mod tests;
pub use launch::{Carrier, Launch};
use mapping::Mapping;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{
    AtomicU64 as Word,
    Ordering::{Acquire, Relaxed, SeqCst},
};

/// Largest carrier block, including any framing.
pub const BLOCK: usize = 16 * 1024;
const SLOTS: usize = 5; // Four bulk turns plus one reserved for control.
const VERSION: u64 = u64::from_be_bytes(*b"HGLring2");

#[repr(C, align(128))]
struct Slot {
    commit: Word,
    length: Word,
    body: [Word; BLOCK / 8],
}

// One wait per endpoint, on the incoming ring. The same descriptor
// signals incoming commits and, on request, newly available space.
const DATA: u64 = 1;
const DATA_OR_SPACE: u64 = 2;

#[repr(C, align(128))]
struct Ring {
    consumed: Word,
    sleeping: Word,
    slots: [Slot; SLOTS],
}

impl Ring {
    fn slot(&self, cursor: u64) -> &Slot {
        &self.slots[(cursor % SLOTS as u64) as usize]
    }
}

#[repr(C)]
struct Layout {
    version: Word,
    generation: Word,
    rings: [Ring; 2],
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid shared ring")
}

/// One writer and one reader per ring. Each process keeps the two
/// cursors and the last accepted acknowledgement private.
pub struct Endpoint {
    map: Mapping,
    signal: UnixStream,
    generation: u64,
    side: usize,
    sent: u64,
    ack: u64,
    read: u64,
}

impl Endpoint {
    fn open(map: Mapping, signal: UnixStream, generation: u64, side: usize) -> io::Result<Self> {
        signal.set_nonblocking(true)?;
        let this = Self {
            map,
            signal,
            generation,
            side,
            sent: 0,
            ack: 0,
            read: 0,
        };
        this.check()?;
        Ok(this)
    }

    fn check(&self) -> io::Result<()> {
        let layout = self.map.layout();
        if self.generation == 0
            || layout.generation.load(Acquire) != self.generation
            || layout.version.load(Relaxed) != VERSION
        {
            return Err(invalid());
        }
        Ok(())
    }

    fn incoming(&self) -> &Ring {
        &self.map.layout().rings[1 - self.side]
    }

    /// Offer a whole block. False is back-pressure. Only control may
    /// take the final slot. An error ends this attempt, never replay it.
    pub fn send(&mut self, bytes: &[u8], control: bool) -> io::Result<bool> {
        self.offer(bytes, control, || {})
    }

    // The test observes every possible cut before publication. In an
    // ordinary send the empty callback compiles away.
    fn offer(
        &mut self,
        bytes: &[u8],
        control: bool,
        mut checkpoint: impl FnMut(),
    ) -> io::Result<bool> {
        self.check()?;
        if bytes.is_empty() || bytes.len() > BLOCK {
            return Err(invalid());
        }
        if !self.writable(control)? {
            return Ok(false);
        }
        let ring = &self.map.layout().rings[self.side];
        let next = self.sent.checked_add(1).ok_or_else(invalid)?;
        let slot = ring.slot(self.sent);
        let (whole, tail) = bytes.as_chunks::<8>();
        for (word, part) in slot.body.iter().zip(whole) {
            word.store(u64::from_ne_bytes(*part), Relaxed);
            checkpoint();
        }
        if !tail.is_empty() {
            let mut last = [0; 8];
            last[..tail.len()].copy_from_slice(tail);
            slot.body[whole.len()].store(u64::from_ne_bytes(last), Relaxed);
            checkpoint();
        }
        slot.length.store(bytes.len() as u64, Relaxed);
        checkpoint();
        // SeqCst includes release and orders publication against arming.
        slot.commit.store(next, SeqCst);
        self.sent = next;
        if ring.sleeping.swap(0, SeqCst) != 0 {
            self.notify()?;
        }
        Ok(true)
    }

    fn writable(&mut self, control: bool) -> io::Result<bool> {
        let ack = self.map.layout().rings[self.side].consumed.load(SeqCst);
        if !(self.ack..=self.sent).contains(&ack) {
            return Err(invalid());
        }
        self.ack = ack;
        Ok(self.sent - ack < (SLOTS - usize::from(!control)) as u64)
    }

    fn notify(&self) -> io::Result<()> {
        match (&self.signal).write(&[1]) {
            Ok(1) => Ok(()),
            // A full socket already has a readable notification.
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(()),
            Err(e) => Err(e),
            _ => Err(io::ErrorKind::WriteZero.into()),
        }
    }

    fn pending(&self) -> io::Result<bool> {
        self.check()?;
        // SeqCst includes acquire. Keep the previous lap's commit
        // until its entire replacement is in place.
        let seen = self.incoming().slot(self.read).commit.load(SeqCst);
        let next = self.read.checked_add(1).ok_or_else(invalid)?;
        if seen == next.saturating_sub(SLOTS as u64) {
            return Ok(false);
        }
        if seen != next {
            return Err(invalid());
        }
        Ok(true)
    }

    /// Copy into private scratch. Only a returned slice may be decoded.
    /// The protocol checks its fields and values on that copy.
    pub fn receive<'a>(&mut self, out: &'a mut [u8; BLOCK]) -> io::Result<Option<&'a [u8]>> {
        if !self.pending()? {
            return Ok(None);
        }
        let ring = self.incoming();
        let slot = ring.slot(self.read);
        let len = usize::try_from(slot.length.load(Relaxed)).map_err(|_| invalid())?;
        if !(1..=BLOCK).contains(&len) {
            return Err(invalid());
        }
        let (whole, tail) = out[..len].as_chunks_mut::<8>();
        for (part, word) in whole.iter_mut().zip(&slot.body) {
            *part = word.load(Relaxed).to_ne_bytes();
        }
        if !tail.is_empty() {
            let last = slot.body[whole.len()].load(Relaxed).to_ne_bytes();
            tail.copy_from_slice(&last[..tail.len()]);
        }
        self.check()?;
        if slot.commit.load(Acquire) != self.read + 1 {
            return Err(invalid());
        }
        // #3548.2. Publish space before checking the peer's interest,
        // exactly as for a data commit. A data-only wait stays armed.
        ring.consumed.store(self.read + 1, SeqCst);
        self.read += 1;
        let peer = &self.map.layout().rings[self.side].sleeping;
        if peer
            .compare_exchange(DATA_OR_SPACE, 0, SeqCst, SeqCst)
            .is_ok()
            && self.notify().is_err()
        {
            // A committed last block survives peer death. On any other
            // wake failure, make closure observable to both loops too.
            let _ = self.signal.shutdown(std::net::Shutdown::Both);
        }
        Ok(Some(&out[..len]))
    }

    /// Arm for input and space to retry the held block. Pass the same
    /// control flag as to [Self::send]. On None retry both directions.
    pub fn arm_for_space(&mut self, control: bool) -> io::Result<Option<BorrowedFd<'_>>> {
        self.arm_for(Some(control))
    }

    /// Arm for input only. On Some, poll for readability alongside
    /// the link deadline. On None retry receive. EOF also wakes the loop.
    pub fn arm(&mut self) -> io::Result<Option<BorrowedFd<'_>>> {
        self.arm_for(None)
    }

    fn arm_for(&mut self, space: Option<bool>) -> io::Result<Option<BorrowedFd<'_>>> {
        let closed = match self.signal.read(&mut [0; 64]) {
            Ok(n) => n == 0,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => false,
            Err(e) => return Err(e),
        };
        // Drain stale hints before arming. The SC order puts each
        // publication before its recheck or the arm before its wake.
        let interest = if space.is_some() { DATA_OR_SPACE } else { DATA };
        self.incoming().sleeping.store(interest, SeqCst);
        let pending = self.pending()?;
        if closed && !pending {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let writable = match space {
            Some(control) => self.writable(control)?,
            None => false,
        };
        if pending || writable {
            self.incoming().sleeping.store(0, SeqCst);
            return Ok(None);
        }
        Ok(Some(self.signal.as_fd()))
    }
}
