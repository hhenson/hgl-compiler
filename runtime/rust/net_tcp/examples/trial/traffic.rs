//! The same application load and planned issue times on both carriers.
//! Channel numbers are assigned in order by the lower process.
use hgl_net::{ChannelId, frame, mux};
use hgl_net_tcp::BLOCK;
use std::io;
use std::time::{Duration, Instant};

pub(super) const ORDER: ChannelId = ChannelId(1);
pub(super) const DELTA: ChannelId = ChannelId(3);
pub(super) const IMAGE: ChannelId = ChannelId(5);
pub(super) const PIECE: usize = BLOCK - frame::HEADER_LEN - mux::HEADER;
pub(super) const MS: Duration = Duration::from_millis(1);
const STEP: Duration = Duration::from_micros(100);
const FINISH: u64 = u64::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Load {
    Orders,
    Deltas,
    Images,
    Held,
}

pub(super) fn size(id: ChannelId) -> io::Result<usize> {
    match id {
        ORDER => Ok(32),
        DELTA => Ok(64),
        IMAGE => Ok(PIECE),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

fn number(bytes: &[u8]) -> u64 {
    u64::from_be_bytes(bytes[1..9].try_into().unwrap())
}

fn message(out: &mut [u8], id: ChannelId, sequence: u64) {
    out[0] = id.0 as u8;
    out[1..9].copy_from_slice(&sequence.to_be_bytes());
    out[9..].fill(sequence as u8);
}

pub(super) struct Traffic {
    pub caller: bool,
    load: Load,
    start: Option<Instant>,
    pending: Option<u64>,
    outstanding: Option<u64>,
    next: usize,
    pub samples: Vec<Duration>,
    pub deltas: u64,
    pub images: u64,
    // Actual retained slots. Withhold byte credit for exactly these pieces.
    slots: Box<[u8]>,
    pub release: usize,
    pub held_replies: usize,
    pub submitted: usize,
    released: bool,
    stopping: bool,
    pub done: bool,
}

impl Traffic {
    pub fn new(caller: bool, load: Load, count: usize) -> Self {
        Self {
            caller,
            load,
            start: None,
            pending: caller.then_some(0),
            outstanding: caller.then_some(0),
            next: 0,
            samples: vec![Duration::MAX; if caller { count } else { 0 }],
            deltas: 0,
            images: 0,
            slots: vec![0; 2 * PIECE].into_boxed_slice(),
            release: 0,
            held_replies: 0,
            submitted: 0,
            released: load != Load::Held,
            stopping: false,
            done: false,
        }
    }

    fn bulk(&self) -> bool {
        matches!(self.load, Load::Images | Load::Held)
    }

    pub fn warmed(&self) -> bool {
        self.start.is_some()
    }

    pub fn elapsed(&self) -> Duration {
        self.start.unwrap().elapsed()
    }

    /// One outstanding order. Never catch up by sending a burst. Every
    /// unused slot stays at infinity, including slots during a late reply.
    pub fn schedule(&mut self, now: Instant) -> Instant {
        let Some(start) = self.start else {
            return now + MS;
        };
        let elapsed = now - start;
        if !self.caller {
            return if self.load != Load::Orders && !self.stopping {
                start + STEP * self.deltas as u32
            } else {
                now + Duration::from_secs(1)
            };
        }
        if !self.released && elapsed >= Duration::from_secs(1) {
            self.released = true;
            self.release = 2 * PIECE;
        }
        let due = elapsed.as_millis() as usize;
        if due >= self.next && self.next < self.samples.len() {
            self.next = (due + 1).min(self.samples.len());
            if due < self.samples.len() && self.outstanding.is_none() {
                self.submit(due as u64 + 1);
                self.submitted += 1;
            }
        }
        let end = start + MS * self.samples.len() as u32;
        if now >= end && self.outstanding.is_none() && !self.stopping {
            self.stopping = true;
            self.submit(FINISH);
        }
        if now >= end {
            now + MS
        } else {
            start + MS * self.next as u32
        }
    }

    pub fn check(&self) -> io::Result<()> {
        if self.caller && self.load == Load::Held && (self.held_replies == 0 || self.images <= 2) {
            return Err(io::Error::other("no progress during or after the hold"));
        }
        Ok(())
    }

    // Do not send credit after the final request. The responder can close
    // immediately after its answer without unread input causing a reset.
    pub fn waiting_for_finish(&self) -> bool {
        self.caller && self.stopping && self.pending.is_none()
    }

    fn submit(&mut self, sequence: u64) {
        self.pending = Some(sequence);
        self.outstanding = Some(sequence);
    }

    pub fn wants(&self, id: ChannelId, now: Instant) -> bool {
        match id {
            ORDER => self.pending.is_some(),
            _ if self.caller || self.stopping => false,
            DELTA => {
                self.load != Load::Orders
                    && self
                        .start
                        .is_some_and(|t| now >= t + STEP * self.deltas as u32)
            }
            IMAGE => self.bulk() && self.start.is_some(),
            _ => false,
        }
    }

    pub fn fill(&mut self, id: ChannelId, out: &mut [u8]) -> mux::Fill {
        let n = size(id).unwrap();
        // The remaining window might be shorter than a single delta.
        if out.len() < n {
            return mux::Fill {
                written: 0,
                more: false,
            };
        }
        let seq = match id {
            ORDER => self.pending.take().unwrap(),
            DELTA => {
                self.deltas += 1;
                self.deltas
            }
            IMAGE => {
                self.images += 1;
                self.images
            }
            _ => unreachable!(),
        };
        message(&mut out[..n], id, seq);
        if seq == FINISH && !self.caller {
            out[9..17].copy_from_slice(&self.deltas.to_be_bytes());
            out[17..25].copy_from_slice(&self.images.to_be_bytes());
            self.done = true;
        }
        mux::Fill {
            written: n,
            more: false,
        }
    }

    pub fn receive(&mut self, id: ChannelId, bytes: &[u8]) -> io::Result<()> {
        if bytes.len() != size(id)? || bytes[0] != id.0 as u8 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let now = Instant::now();
        let seq = number(bytes);
        if seq != FINISH && bytes[9..].iter().any(|&b| b != seq as u8) {
            return Err(io::Error::other("payload mismatch"));
        }
        if !self.caller {
            if id != ORDER || self.pending.is_some() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            self.start.get_or_insert(now);
            self.pending = Some(seq);
            self.stopping = seq == FINISH;
            return Ok(());
        }
        match id {
            ORDER if self.outstanding.take() == Some(seq) => {
                if seq == FINISH {
                    if bytes[9..17] != self.deltas.to_be_bytes()
                        || bytes[17..25] != self.images.to_be_bytes()
                    {
                        return Err(io::Error::other("lost final revision"));
                    }
                    self.done = true;
                } else if seq != 0 {
                    let slot = (seq - 1) as usize;
                    let planned = self.start.unwrap() + MS * slot as u32;
                    self.samples[slot] = now - planned;
                    // An answer handled after a slot cannot free it retroactively.
                    let elapsed = now - self.start.unwrap();
                    self.next = self
                        .next
                        .max(elapsed.as_nanos().div_ceil(MS.as_nanos()) as usize)
                        .min(self.samples.len());
                    if !self.released && elapsed < Duration::from_secs(1) {
                        self.held_replies += 1;
                    }
                }
            }
            DELTA if seq == self.deltas + 1 => self.deltas = seq,
            IMAGE if seq == self.images + 1 => {
                if !self.released && seq > 2 {
                    return Err(io::Error::other("image advanced while held"));
                }
                let offset = (self.images as usize % 2) * PIECE;
                self.slots[offset..offset + PIECE].copy_from_slice(bytes);
                self.images = seq;
                if self.released {
                    self.release += PIECE;
                }
            }
            _ => return Err(io::Error::other("missing, repeated or unexpected message")),
        }
        if self.outstanding.is_none() && (!self.bulk() || self.images >= 2) {
            self.start.get_or_insert(now);
        }
        Ok(())
    }
}
