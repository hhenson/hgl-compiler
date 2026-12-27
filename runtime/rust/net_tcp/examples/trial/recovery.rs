//! Loopback-only faults. Keep the caller's session and clock across both.
//! The supervisor knows which process it launched and which one it killed.
use super::*;
use std::io::BufRead;
use std::process::Child;

fn retire(mut ep: Protocol) -> io::Result<Session> {
    ep.session
        .broken(Time(ep.epoch.elapsed()), ep.attempt)
        .map_err(invalid)?;
    let mut ended = 0;
    while let Some(event) = ep.session.poll() {
        match event {
            Event::End(..) => ended += 1,
            Event::Dead(..) | Event::Close(_) => {}
            _ => return Err(io::Error::other("unexpected action at disconnect")),
        }
    }
    if ended != 3 {
        return Err(io::Error::other("missing channel end"));
    }
    Ok(ep.session)
}

pub(super) fn serve(addr: SocketAddr, start: ProcessId) -> io::Result<()> {
    let listener = listen(addr)?;
    println!("{}", listener.local_addr()?);
    let epoch = Instant::now();
    let mut pair = session(false, start, HOLD)?;
    loop {
        let (stream, mut ep) = protocol(
            addr,
            Some(&listener),
            Traffic::new(false, Load::Orders, Orders::new(0, 1, 0), HOLD),
            pair,
            epoch,
        )?;
        let mut driver = Driver::new(stream)?;
        match drive(&mut driver, &mut ep, Instant::now() + SETUP, false) {
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::BrokenPipe
                ) =>
            {
                pair = retire(ep)?
            }
            Err(e) => return Err(e),
            Ok(_) => return Err(io::Error::other("expected disconnection")),
        }
    }
}

struct Server(Child);

impl Server {
    fn start(addr: SocketAddr, id: ProcessId) -> io::Result<(Self, SocketAddr)> {
        let mut server = Self(
            Command::new(env::current_exe()?)
                .arg("recovery-peer")
                .arg(addr.to_string())
                .arg(id.0.to_string())
                .stdout(Stdio::piped())
                .spawn()?,
        );
        let mut line = String::new();
        io::BufReader::new(server.0.stdout.take().unwrap()).read_line(&mut line)?;
        let bound = line
            .trim()
            .parse()
            .map_err(|_| io::Error::other("peer did not start"))?;
        Ok((server, bound))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn answer(addr: SocketAddr, pair: Session, epoch: Instant) -> io::Result<(Driver, Protocol)> {
    let (stream, mut ep) = protocol(
        addr,
        None,
        Traffic::new(true, Load::Orders, Orders::new(0, 1, 0), HOLD),
        pair,
        epoch,
    )?;
    let mut driver = Driver::new(stream)?;
    // The warm-up is itself a checked 32-byte request and answer.
    drive(&mut driver, &mut ep, Instant::now() + SETUP, true)?;
    Ok((driver, ep))
}

fn retry(pair: &mut Session, epoch: Instant) -> io::Result<()> {
    // A fixed midpoint sample makes the retry contribution reproducible.
    pair.tick(Time(epoch.elapsed()), 1 << 31).map_err(invalid)?;
    let due = pair
        .deadline()
        .ok_or_else(|| io::Error::other("no retry scheduled"))?;
    while let Some(wait) = due.0.checked_sub(epoch.elapsed()) {
        let timeout = wait.try_into().unwrap();
        rustix::event::poll(&mut [], Some(&timeout))?;
    }
    Ok(())
}

pub(super) fn run() -> io::Result<()> {
    let first = ProcessId(2);
    let second = ProcessId(3);
    let (mut server, addr) = Server::start(loopback(), first)?;
    let epoch = Instant::now();
    let (socket, ep) = answer(addr, session(true, first, HOLD)?, epoch)?;
    let cut = Instant::now();
    drop(socket);
    let mut pair = retire(ep)?;
    retry(&mut pair, epoch)?;
    let (socket, ep) = answer(addr, pair, epoch)?;
    let cut_us = cut.elapsed().as_micros();

    let killed = Instant::now();
    server.0.kill()?;
    server.0.wait()?;
    if !socket.wait(SETUP)? {
        return Err(io::ErrorKind::TimedOut.into());
    }
    drop(socket);
    let mut pair = retire(ep)?;
    let (_new_server, rebound) = Server::start(addr, second)?;
    pair.restarted(Time(epoch.elapsed()), second)
        .map_err(invalid)?;
    retry(&mut pair, epoch)?;
    let _live = answer(rebound, pair, epoch)?;
    let kill_us = killed.elapsed().as_micros();
    println!(
        "{}",
        serde_json::json!({"condition":"recovery","cut_to_answer_us":cut_us,"kill_to_answer_us":kill_us})
    );
    Ok(())
}
