//! One pair on supplied time. Each socket has a fresh tag, even if the OS
//! recycles a descriptor while a completion for the old path is outstanding.
use super::{BLOCK, Channels};
use hgl_net::link::Attempt;
use hgl_net::session::{Event, Session, Settings};
use hgl_net::{Error, ProcessId, Time};
use std::collections::BTreeMap;
use std::ops::Range;
use std::time::Duration;

// Two process starts, the dial number and the last session (link::Attempt).
const PREFIX: usize = 2 * 16 + 2 * 8;

pub(super) enum Request {
    Dial(u64),
    Read(u64, Vec<u8>),
    Write(u64, Vec<u8>, Range<usize>),
}

struct Path {
    started: Time,
    attempt: Option<Attempt>,
    opened: bool,
    prefix: Vec<u8>,
    input: Option<Vec<u8>>,
    output: Option<Vec<u8>>,
    // A short write returns the same block, with this suffix still due.
    due: Range<usize>,
    sending_prefix: bool,
}

impl Path {
    fn new(started: Time, dial: Option<Attempt>) -> Self {
        Self {
            started,
            attempt: dial,
            opened: false,
            prefix: Vec::new(),
            input: Some(vec![0; BLOCK]),
            output: Some(vec![0; BLOCK]),
            due: 0..0,
            sending_prefix: dial.is_some(),
        }
    }
}

pub(super) struct State {
    session: Session,
    settings: Settings,
    remote: ProcessId,
    next: u64,
    paths: BTreeMap<u64, Path>,
    // Open completions in a single batch are simultaneous (#3528).
    opens: Vec<(Attempt, u64)>,
    dials: Vec<u64>,
}

impl State {
    pub(super) fn new(
        local: ProcessId,
        remote: ProcessId,
        settings: Settings,
    ) -> Result<Self, Error> {
        if settings.mux.block_bytes > BLOCK {
            return Err(Error::Malformed("TCP block size"));
        }
        Ok(Self {
            session: Session::new(local, remote, settings)?,
            settings,
            remote,
            next: 1,
            paths: BTreeMap::new(),
            opens: Vec::new(),
            dials: Vec::new(),
        })
    }

    pub(super) fn active(&self, tag: u64) -> bool {
        self.paths.contains_key(&tag)
    }

    fn add(&mut self, now: Time, dial: Option<Attempt>) -> Result<u64, Error> {
        let tag = self.next;
        self.next = tag
            .checked_add(1)
            .ok_or(Error::Unexpected("socket tag exhaustion"))?;
        self.paths.insert(tag, Path::new(now, dial));
        Ok(tag)
    }

    pub(super) fn accepted(&mut self, now: Time) -> Result<Option<u64>, Error> {
        // Bound incomplete prefixes independently of the link's admitted set.
        if self.paths.values().filter(|p| p.attempt.is_none()).count()
            >= self.settings.link.max_connections
        {
            return Ok(None);
        }
        self.add(now, None).map(Some)
    }

    pub(super) fn connected(&mut self, tag: u64) {
        if let Some(a) = self.paths.get(&tag).and_then(|p| p.attempt) {
            self.opens.push((a, tag));
        }
    }

    fn events(&mut self, now: Time, app: &mut impl Channels) -> Result<(), Error> {
        while let Some(event) = self.session.poll() {
            match event {
                Event::Dial(a) => {
                    let tag = self.add(now, Some(a))?;
                    self.dials.push(tag);
                }
                Event::Close(a) => self.paths.retain(|_, p| p.attempt != Some(a)),
                _ => {}
            }
            app.event(now, event)?;
        }
        Ok(())
    }

    pub(super) fn broken(
        &mut self,
        now: Time,
        tag: u64,
        app: &mut impl Channels,
    ) -> Result<(), Error> {
        if let Some(a) = self.paths.remove(&tag).and_then(|p| p.attempt) {
            self.session.broken(now, a)?;
            self.events(now, app)?;
        }
        Ok(())
    }

    pub(super) fn received(
        &mut self,
        now: Time,
        tag: u64,
        buf: Vec<u8>,
        n: usize,
        app: &mut impl Channels,
    ) -> Result<(), Error> {
        let Some(p) = self.paths.get_mut(&tag) else {
            return Ok(());
        };
        if n == 0 {
            return self.broken(now, tag, app);
        }
        let Some(a) = p.attempt else {
            // Read exactly the missing prefix. A frame already in the TCP
            // stream stays there until the sorted admission pass.
            p.prefix.extend_from_slice(&buf[..n]);
            p.input = Some(buf);
            if p.prefix.len() == PREFIX {
                match Attempt::decode(&p.prefix) {
                    Ok(a) if a.from == self.remote => self.opens.push((a, tag)),
                    _ => {
                        self.paths.remove(&tag);
                    }
                }
            }
            return Ok(());
        };
        let mut bytes = &buf[..n];
        while !bytes.is_empty() {
            let mut result = Ok(());
            let read = self.session.read(now, a, bytes, |event| {
                result = app.receive(now, event);
            });
            self.events(now, app)?;
            result?;
            // Session has already retired a protocol error. Never apply
            // the rest of that socket's bytes to a replacement.
            let Ok(used) = read else { return Ok(()) };
            if !self.active(tag) {
                return Ok(());
            }
            if self.session.live().is_some_and(|(path, _)| path == a) {
                app.drive(now, &mut self.session)?;
            }
            bytes = &bytes[used..];
        }
        self.paths.get_mut(&tag).unwrap().input = Some(buf);
        Ok(())
    }

    pub(super) fn sent(
        &mut self,
        now: Time,
        tag: u64,
        buf: Vec<u8>,
        n: usize,
        app: &mut impl Channels,
    ) -> Result<(), Error> {
        let Some(p) = self.paths.get_mut(&tag) else {
            return Ok(());
        };
        if n == 0 {
            return self.broken(now, tag, app);
        }
        p.due.start += n;
        p.output = Some(buf);
        if p.sending_prefix {
            p.sending_prefix = !p.due.is_empty();
        } else {
            self.session.written(now, p.attempt.unwrap(), n)?;
            self.events(now, app)?;
        }
        Ok(())
    }

    pub(super) fn deadline(&self) -> Option<Time> {
        self.paths
            .values()
            .filter(|p| p.attempt.is_none())
            .map(|p| p.started.after(self.settings.link.handshake))
            .chain(self.session.deadline())
            .min()
    }

    // A completion at equality precedes the timer. A late one cannot save
    // an expired connection or complete an expired dial.
    pub(super) fn begin(
        &mut self,
        now: Time,
        sample: u32,
        app: &mut impl Channels,
    ) -> Result<(), Error> {
        // One tick can expire several timers. Exclude the entire current
        // instant even if an earlier heartbeat or prefix timer was missed.
        if let Some(before) = now.0.checked_sub(Duration::from_nanos(1)) {
            self.tick(Time(before), sample, app)?;
        }
        Ok(())
    }

    fn tick(&mut self, now: Time, sample: u32, app: &mut impl Channels) -> Result<(), Error> {
        self.paths.retain(|_, p| {
            p.attempt.is_some() || p.started.after(self.settings.link.handshake) > now
        });
        if self.session.deadline().is_some_and(|t| t <= now) {
            self.session.tick(now, sample)?;
            self.events(now, app)?;
        }
        Ok(())
    }

    pub(super) fn finish(
        &mut self,
        now: Time,
        sample: u32,
        app: &mut impl Channels,
    ) -> Result<Vec<Request>, Error> {
        self.opens.sort_by_key(|(a, _)| (a.from, a.number));
        for (a, tag) in std::mem::take(&mut self.opens) {
            let Some(p) = self.paths.get_mut(&tag) else {
                continue;
            };
            if self.session.opened(now, a, p.started).is_err() {
                // Never close the original path on a duplicate prefix.
                self.paths.remove(&tag);
                continue;
            }
            p.attempt = Some(a);
            p.opened = true;
            if p.sending_prefix {
                p.output.as_mut().unwrap()[..PREFIX].copy_from_slice(&a.encode());
                p.due = 0..PREFIX;
            }
            self.events(now, app)?;
        }
        self.tick(now, sample, app)?;
        if self.session.live().is_some() {
            app.drive(now, &mut self.session)?;
        }
        let mut requests = Vec::new();
        for tag in self.dials.drain(..) {
            if self.paths.contains_key(&tag) {
                requests.push(Request::Dial(tag));
            }
        }
        for (&tag, p) in &mut self.paths {
            if !p.opened && p.attempt.is_some() {
                continue;
            }
            if let (Some(a), Some(buf)) = (p.attempt, &mut p.output) {
                if p.due.is_empty() {
                    p.due = 0..self
                        .session
                        .prepare(now, a, buf, |id, out| app.fill(now, id, out))?;
                }
                if !p.due.is_empty() {
                    requests.push(Request::Write(tag, p.output.take().unwrap(), p.due.clone()));
                }
            }
            // During negotiation the next response may race the completion
            // of Confirmed. Only live paths need full duplex operation.
            if (p.output.is_some()
                || self
                    .session
                    .live()
                    .is_some_and(|(a, _)| Some(a) == p.attempt))
                && let Some(mut buf) = p.input.take()
            {
                buf.resize(
                    if p.opened {
                        BLOCK
                    } else {
                        PREFIX - p.prefix.len()
                    },
                    0,
                );
                requests.push(Request::Read(tag, buf));
            }
        }
        Ok(requests)
    }
}

#[cfg(test)]
mod tests;
