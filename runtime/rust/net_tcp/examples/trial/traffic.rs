//! The same application load and planned issue times on both carriers.
//! Channel numbers are assigned in order by the lower process.
use super::orders::Orders;
use super::probe::Probe;
use hgl_net::{ChannelId, frame, mux};
use hgl_net_tcp::BLOCK;
use std::io;
use std::time::{Duration, Instant};

pub(super) const ORDER: ChannelId = ChannelId(1);
pub(super) const DELTA: ChannelId = ChannelId(3);
pub(super) const IMAGE: ChannelId = ChannelId(5);
pub(super) const PIECE: usize = BLOCK - frame::HEADER_LEN - mux::HEADER;
// Two retained pieces are the reader hold, independent of transfer credit.
pub(super) const HOLD: usize = 2;
pub(super) const MS: Duration = Duration::from_millis(1);
const STEP: Duration = Duration::from_micros(100);
const FINISH: u64 = u64::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(super) enum Load {
    Orders,
    Deltas,
    Images,
    Held,
}

impl Load {
    pub fn bulk(self) -> bool {
        matches!(self, Self::Images | Self::Held)
    }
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
    control: Option<u64>,
    echoed: bool,
    pub orders: Orders,
    pub probe: Option<Probe>,
    pub deltas: u64,
    pub images: u64,
    // Whole image blocks in flight. The two retained slots stay fixed.
    pub image_window: usize,
    pub setup_rtt_us: Option<u64>,
    // Actual retained slots. Withhold byte credit for exactly these pieces.
    slots: Box<[u8]>,
    pub release: usize,
    pub held_replies: usize,
    released: bool,
    stopping: bool,
    pub done: bool,
}

impl Traffic {
    pub fn new(caller: bool, load: Load, orders: Orders) -> Self {
        Self {
            caller,
            load,
            start: None,
            control: caller.then_some(0),
            echoed: false,
            orders,
            probe: None,
            deltas: 0,
            images: 0,
            image_window: HOLD,
            setup_rtt_us: None,
            slots: vec![0; HOLD * PIECE].into_boxed_slice(),
            release: 0,
            held_replies: 0,
            released: load != Load::Held,
            stopping: false,
            done: false,
        }
    }

    pub fn warmed(&self) -> bool {
        self.start.is_some()
    }

    pub fn elapsed(&self) -> Duration {
        self.start.unwrap().elapsed()
    }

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
            self.release = self.slots.len();
        }
        if elapsed < self.orders.duration() {
            return start + self.orders.schedule(elapsed);
        }
        if self.orders.idle() && !self.stopping {
            self.stopping = true;
            self.control = Some(FINISH);
        }
        now + MS
    }

    pub fn check(&self) -> io::Result<()> {
        if self.caller
            && self.load == Load::Held
            && ((self.held_replies == 0 && self.orders.count > self.orders.suppressed)
                || self.images <= HOLD as u64)
        {
            return Err(io::Error::other("no progress during or after the hold"));
        }
        Ok(())
    }

    // Do not send credit after the final request. The responder can close
    // immediately after its answer without unread input causing a reset.
    pub fn waiting_for_finish(&self) -> bool {
        self.caller && self.stopping && self.control.is_none()
    }

    pub fn wants(&self, id: ChannelId, now: Instant) -> bool {
        match id {
            ORDER => self.control.is_some() || self.orders.pending(),
            _ if self.caller || self.stopping => false,
            DELTA => {
                self.load != Load::Orders
                    && self
                        .start
                        .is_some_and(|t| now >= t + STEP * self.deltas as u32)
            }
            // #3547, hgl_std#134. While the two slots are held, wait for
            // actual returned credit even if the transport permits more.
            IMAGE => {
                self.load.bulk()
                    && self.start.is_some()
                    && (self.released || self.images < HOLD as u64)
            }
            _ => false,
        }
    }

    pub fn image_credit(&mut self) {
        if !self.caller {
            self.released = true;
        }
    }

    pub fn defer_credit(&self, id: ChannelId) -> bool {
        id == ORDER
            && !self.caller
            && self.orders.pending()
            && self.probe.as_ref().is_some_and(|p| p.echo_first)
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
            ORDER => self.control.take().unwrap_or_else(|| self.orders.take()),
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
        if let Some(probe) = &mut self.probe
            && id == ORDER
            && seq != 0
            && seq != FINISH
        {
            let now = Instant::now();
            if self.caller {
                let planned = self.start.unwrap() + MS * (seq - 1) as u32;
                probe.request(planned, now);
            } else {
                probe.finish(now);
            }
        }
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
            if id != ORDER || self.stopping {
                return Err(io::ErrorKind::InvalidData.into());
            }
            match seq {
                0 if self.start.is_none() => {
                    self.start = Some(now);
                    self.control = Some(0);
                }
                FINISH if self.orders.idle() => {
                    self.stopping = true;
                    self.control = Some(FINISH);
                }
                _ if self.start.is_some() && seq != FINISH => {
                    self.orders.echo(seq)?;
                    if let Some(probe) = &mut self.probe {
                        probe.start(now);
                    }
                }
                _ => return Err(io::ErrorKind::InvalidData.into()),
            }
            return Ok(());
        }
        match id {
            ORDER if seq == 0 && !self.echoed => self.echoed = true,
            ORDER if seq == FINISH && self.stopping => {
                if bytes[9..17] != self.deltas.to_be_bytes()
                    || bytes[17..25] != self.images.to_be_bytes()
                {
                    return Err(io::Error::other("lost final revision"));
                }
                self.done = true;
            }
            ORDER if seq != 0 && seq != FINISH => {
                let start = self.start.ok_or(io::ErrorKind::InvalidData)?;
                if let Some(probe) = &mut self.probe {
                    probe.finish(now);
                }
                let elapsed = now - start;
                if self.orders.answer(seq, elapsed)?
                    && !self.released
                    && elapsed < Duration::from_secs(1)
                {
                    self.held_replies += 1;
                }
            }
            DELTA if seq == self.deltas + 1 => self.deltas = seq,
            IMAGE if seq == self.images + 1 => {
                if !self.released && seq > HOLD as u64 {
                    return Err(io::Error::other("image advanced while held"));
                }
                let offset = (self.images as usize % HOLD) * PIECE;
                self.slots[offset..offset + PIECE].copy_from_slice(bytes);
                self.images = seq;
                if self.released {
                    self.release += PIECE;
                }
            }
            _ => return Err(io::Error::other("missing, repeated or unexpected message")),
        }
        if self.echoed && (!self.load.bulk() || self.images >= HOLD as u64) {
            self.start.get_or_insert(now);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wider_window_keeps_the_third_piece_waiting_for_release() {
        // #3547 and hgl_std#134. A hold is a consumer limit, even with
        // enough transport credit to send another two pieces.
        let now = Instant::now();
        let mut sender = Traffic::new(false, Load::Held, Orders::new(0, 1, 0));
        sender.start = Some(now);
        sender.image_window = 4;
        let mut block = vec![0; PIECE];
        for _ in 0..2 {
            assert!(sender.wants(IMAGE, now));
            sender.fill(IMAGE, &mut block);
        }
        assert!(!sender.wants(IMAGE, now + Duration::from_secs(2)));
        assert!(sender.wants(DELTA, now));
        sender.image_credit();
        assert!(sender.wants(IMAGE, now + Duration::from_secs(2)));
    }
}
