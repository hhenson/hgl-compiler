//! Bidirectional traffic. The small transfers must all arrive inside
//! the large one, even though the bulk sender remains ready throughout.
use hgl_net::session::{Event, Session};
use hgl_net::{ChannelId, Error, Time, mux};
use hgl_net_tcp::peer::Channels;

const LARGE: usize = 4 << 20;
const SMALL: usize = 32;
const COUNT: usize = 17;
const BULK: ChannelId = ChannelId(1);

fn byte(lower: bool, id: ChannelId, offset: usize) -> u8 {
    (offset ^ (offset >> 8) ^ (offset >> 16) ^ id.0 as usize ^ usize::from(lower)) as u8
}

#[derive(Default)]
pub(super) struct Exchange {
    lower: bool,
    pub(super) winner: Option<String>,
    pub(super) done: bool,
    dialled: bool,
    opened: bool,
    channels: usize,
    started: bool,
    sent: usize,
    received: usize,
    small: [bool; COUNT],
    credit: Option<(ChannelId, usize)>,
    closing: bool,
    closed: bool,
}

impl Exchange {
    pub(super) fn new(lower: bool) -> Self {
        Self {
            lower,
            ..Self::default()
        }
    }
}

impl Channels for Exchange {
    fn event(&mut self, _: Time, event: Event) -> Result<(), Error> {
        match event {
            Event::Dial(_) if !self.dialled => self.dialled = true,
            Event::Live(a, s) if self.dialled && self.winner.is_none() => {
                self.winner = Some(format!("{a:?} {s:?}"));
            }
            Event::Close(_) => {}
            // The lower end drops the socket only after the close reply.
            Event::End(..) if self.closed => {}
            Event::Dead(..) if self.closed => self.done = true,
            _ => return Err(Error::Unexpected("extra dial, session or premature loss")),
        }
        Ok(())
    }

    fn receive(&mut self, _: Time, event: mux::Event<'_>) -> Result<(), Error> {
        match event {
            mux::Event::Opened(_) | mux::Event::Accepted(_) => self.channels += 1,
            mux::Event::Data(id, bytes) => {
                let start = if id == BULK {
                    let start = self.received;
                    self.received += bytes.len();
                    assert!(self.received <= LARGE);
                    start
                } else {
                    assert!((1..LARGE).contains(&self.received));
                    assert_eq!(bytes.len(), SMALL);
                    assert_eq!(id.0 % 2, 1);
                    let slot = &mut self.small[id.0 as usize / 2];
                    assert!(!*slot);
                    *slot = true;
                    0
                };
                for (i, &b) in bytes.iter().enumerate() {
                    assert_eq!(b, byte(!self.lower, id, start + i));
                }
                self.credit = Some((id, bytes.len()));
            }
            mux::Event::Closed(BULK) => {
                assert_eq!((self.sent, self.received), (LARGE, LARGE));
                assert_eq!(self.channels, COUNT);
                assert!(self.small[1..].iter().all(|&s| s));
                self.closed = true;
                self.done = self.lower;
            }
            mux::Event::Credit(_) | mux::Event::Heartbeat => {}
            _ => return Err(Error::Unexpected("channel event")),
        }
        Ok(())
    }

    fn drive(&mut self, now: Time, session: &mut Session) -> Result<(), Error> {
        if self.lower && !self.opened {
            for index in 0..COUNT {
                assert_eq!(session.open(now)?, ChannelId(1 + 2 * index as u64));
            }
            self.opened = true;
        }
        if let Some((id, n)) = self.credit.take() {
            session.taken(now, id, n)?;
        }
        // The first data proves all accepts have crossed the wire.
        if !self.started && self.channels == COUNT && (self.lower || self.received > 0) {
            for index in 0..COUNT {
                session.ready(now, ChannelId(1 + 2 * index as u64))?;
            }
            self.started = true;
        }
        if self.lower && !self.closing && self.sent == LARGE && self.received == LARGE {
            session.close(now, BULK)?;
            self.closing = true;
        }
        Ok(())
    }

    fn fill(&mut self, _: Time, id: ChannelId, out: &mut [u8]) -> mux::Fill {
        let (start, n) = if id == BULK {
            let start = self.sent;
            self.sent += out.len().min(LARGE - start);
            (start, self.sent - start)
        } else {
            (0, SMALL)
        };
        for (i, b) in out[..n].iter_mut().enumerate() {
            *b = byte(self.lower, id, start + i);
        }
        mux::Fill {
            written: n,
            more: id == BULK && self.sent < LARGE,
        }
    }
}
