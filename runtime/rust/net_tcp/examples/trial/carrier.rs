//! Adapt the trial traffic to a single confirmed session (#3546).
use super::traffic::{DELTA, IMAGE, MS, ORDER, PIECE, Traffic, size};
use hgl_net::{
    ChannelId, Time,
    link::Attempt,
    mux,
    session::{Event, Session},
};
use hgl_net_tcp::Endpoint;
use std::{io, time::Instant};

pub(super) struct Protocol {
    pub session: Session,
    pub attempt: Attempt,
    pub epoch: Instant,
    pub traffic: Traffic,
    // One ready_urgent per order, even if controls get several turns first.
    pub order_queued: bool,
    pub order_open: bool,
}

pub(super) fn invalid(e: hgl_net::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e)
}

impl Protocol {
    fn events(&mut self, now: Time) -> io::Result<()> {
        while let Some(event) = self.session.poll() {
            match event {
                Event::Live(..) => {
                    // #3652, hgl_std#134 §4. Model one slot turning over per
                    // scheduled millisecond. TCP need not meet this target.
                    let slots = mux::UrgentSlots {
                        drain: MS,
                        ..Default::default()
                    };
                    self.session
                        .admit_urgent(slots, 1, MS, size(ORDER)?)
                        .map_err(invalid)?;
                    if self.traffic.caller {
                        for id in [ORDER, DELTA, IMAGE] {
                            assert_eq!(self.session.open(now).map_err(invalid)?, id);
                        }
                    }
                }
                _ => return Err(io::Error::other(format!("unexpected {event:?}"))),
            }
        }
        Ok(())
    }

    pub fn timer(&mut self) -> io::Result<Instant> {
        let now = Time(self.traffic.now() - self.epoch);
        if self.session.deadline().is_some_and(|t| t <= now) {
            self.session.tick(now, 0).map_err(invalid)?;
            self.events(now)?;
        }
        Ok(self.epoch + self.session.deadline().unwrap().0)
    }
}

impl Endpoint for Protocol {
    fn finished(&self) -> bool {
        self.traffic.done
    }
    fn receive(&mut self, mut input: &[u8]) -> io::Result<()> {
        if let Some(probe) = &mut self.traffic.probe {
            probe.next_read();
        }
        while !input.is_empty() {
            let now = Time(self.traffic.now() - self.epoch);
            let mut taken = None;
            let mut result = Ok(());
            let n = self
                .session
                .read(now, self.attempt, input, |event| match event {
                    mux::Event::Data(id, bytes) => {
                        result = self.traffic.receive(id, bytes);
                        if id != IMAGE {
                            taken = Some((id, bytes.len()));
                        }
                    }
                    mux::Event::Accepted(ORDER) | mux::Event::Opened(ORDER) => {
                        self.order_open = true
                    }
                    mux::Event::Credit(ORDER) if self.traffic.caller && self.traffic.warmed() => {
                        if let Some(probe) = &mut self.traffic.probe
                            && !probe.echo_first
                        {
                            probe.start(Instant::now());
                        }
                    }
                    mux::Event::Credit(_)
                    | mux::Event::Accepted(_)
                    | mux::Event::Opened(_)
                    | mux::Event::Heartbeat => {}
                    _ => result = Err(io::ErrorKind::InvalidData.into()),
                })
                .map_err(invalid)?;
            result?;
            self.events(now)?;
            if let Some((id, n)) = taken {
                // In the isolated echo-first control, retain the request
                // until its echo is staged. Warm-up and finish stay unchanged.
                if !self.traffic.defer_credit(id) {
                    self.session.taken(now, id, n).map_err(invalid)?;
                }
            }
            input = &input[n..];
        }
        Ok(())
    }

    fn produce(&mut self, block: &mut [u8]) -> io::Result<usize> {
        if self.traffic.waiting_for_finish() {
            return Ok(0);
        }
        let now = self.traffic.now();
        let t = Time(now - self.epoch);
        if self.session.live().is_some() {
            if self.traffic.release >= PIECE {
                self.session
                    .taken(t, IMAGE, std::mem::take(&mut self.traffic.release))
                    .map_err(invalid)?;
            }
            if self.order_open && !self.order_queued && self.traffic.wants(ORDER, now) {
                match self.session.ready_urgent(t, ORDER) {
                    Ok(()) => self.order_queued = true,
                    // The channel is open and idle. Credit may still be
                    // short, e.g. after many suppressed orders in flight.
                    Err(hgl_net::Error::Unexpected("urgent channel unavailable")) => {}
                    Err(e) => return Err(invalid(e)),
                }
            }
            for id in [DELTA, IMAGE] {
                if self.traffic.wants(id, now) {
                    self.session.ready(t, id).map_err(invalid)?;
                }
            }
        }
        let mut release = 0;
        let n = self
            .session
            .prepare(t, self.attempt, block, |id: ChannelId, out| {
                if id == ORDER {
                    self.order_queued = false;
                }
                let deferred = self.traffic.defer_credit(id);
                let fill = self.traffic.fill(id, out);
                if deferred {
                    release = fill.written;
                }
                fill
            })
            .map_err(invalid)?;
        self.events(t)?;
        if release != 0 {
            self.session.taken(t, ORDER, release).map_err(invalid)?;
        }
        Ok(n)
    }

    fn sent(&mut self, bytes: usize) -> io::Result<()> {
        let now = Time(self.traffic.now() - self.epoch);
        self.session
            .written(now, self.attempt, bytes)
            .map_err(invalid)?;
        self.events(now)
    }
}

/// The plain echo has no session, framing or mux. Byte zero of each fixed
/// size payload selects its length. A single zero returns one image slot.
pub(super) struct Plain {
    pub traffic: Traffic,
    buffer: Box<[u8]>,
    used: usize,
    slots: usize,
}

impl Plain {
    pub fn new(traffic: Traffic) -> Self {
        Self {
            slots: traffic.image_window,
            traffic,
            buffer: vec![0; PIECE].into_boxed_slice(),
            used: 0,
        }
    }
}

impl Endpoint for Plain {
    fn finished(&self) -> bool {
        self.traffic.done
    }
    fn receive(&mut self, mut input: &[u8]) -> io::Result<()> {
        while !input.is_empty() {
            if self.used == 0 && input[0] == 0 {
                if self.traffic.caller || self.slots >= self.traffic.image_window {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                self.slots += 1;
                input = &input[1..];
                continue;
            }
            let tag = if self.used == 0 {
                input[0]
            } else {
                self.buffer[0]
            };
            let id = ChannelId(tag.into());
            let n = super::traffic::size(id)?;
            let count = (n - self.used).min(input.len());
            self.buffer[self.used..self.used + count].copy_from_slice(&input[..count]);
            self.used += count;
            input = &input[count..];
            if self.used == n {
                self.traffic.receive(id, &self.buffer[..n])?;
                self.used = 0;
            }
        }
        Ok(())
    }

    fn produce(&mut self, block: &mut [u8]) -> io::Result<usize> {
        if self.traffic.waiting_for_finish() {
            return Ok(0);
        }
        if self.traffic.release != 0 {
            self.traffic.release -= PIECE;
            block[0] = 0;
            return Ok(1);
        }
        let now = self.traffic.now();
        for id in [ORDER, DELTA, IMAGE] {
            if self.traffic.wants(id, now) {
                if id == IMAGE {
                    if self.slots == 0 {
                        break;
                    }
                    self.slots -= 1;
                }
                return Ok(self.traffic.fill(id, block).written);
            }
        }
        Ok(0)
    }

    fn sent(&mut self, _: usize) -> io::Result<()> {
        Ok(())
    }
}

pub(super) trait Trial: Endpoint {
    fn traffic(&mut self) -> &mut Traffic;
    fn deadline(&mut self) -> io::Result<Instant>;
}

impl Trial for Protocol {
    fn traffic(&mut self) -> &mut Traffic {
        &mut self.traffic
    }
    fn deadline(&mut self) -> io::Result<Instant> {
        self.timer()
    }
}

impl Trial for Plain {
    fn traffic(&mut self) -> &mut Traffic {
        &mut self.traffic
    }
    fn deadline(&mut self) -> io::Result<Instant> {
        Ok(self.traffic.now() + std::time::Duration::from_secs(1))
    }
}
