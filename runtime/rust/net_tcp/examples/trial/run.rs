//! Connect a real pair, warm it up, and measure each process independently.
use super::carrier::{Plain, Protocol, Trial, invalid};
use super::options::{Carrier, Cli, Options, Role};
use super::orders::Orders;
use super::probe::Probe;
use super::traffic::{HOLD, Load, MS, PIECE, Traffic};
use clap::Parser;
use hgl_net::{
    ProcessId, Time,
    link::Attempt,
    session::{Event, Session, Settings},
};
use hgl_net_tcp::{BLOCK, CONTROL, Driver, QUEUE, SOCKET_LIMIT, dial, listen, ready};
use rustix::time::{ClockId, clock_gettime};
use serde_json::{Value, json};
use std::env;
use std::io::{self, BufRead, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[path = "credit.rs"]
mod credit;
#[path = "recovery.rs"]
mod recovery;
#[cfg(test)]
#[path = "scripted.rs"]
mod scripted;

const SETUP: Duration = Duration::from_secs(3);

fn cpu() -> Duration {
    clock_gettime(ClockId::ProcessCPUTime).try_into().unwrap()
}

fn drive(
    driver: &mut Driver,
    endpoint: &mut impl Trial,
    stop: Instant,
    warm: bool,
) -> io::Result<usize> {
    let mut overruns = 0;
    loop {
        let now = Instant::now();
        if now >= stop {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let until = now + MS;
        let scheduled = endpoint.traffic().schedule(now);
        let deadline = endpoint.deadline()?.min(stop);
        let again = driver.turn(endpoint, until)?;
        if Instant::now() > until {
            overruns += 1;
        }
        if (warm && endpoint.traffic().warmed()) || (endpoint.traffic().done && !driver.pending()) {
            return Ok(overruns);
        }
        if !again {
            let wake = endpoint
                .traffic()
                .wake(now, scheduled, driver.pending(), deadline);
            let wait = wake.saturating_duration_since(Instant::now());
            // Darwin poll rounds a fractional millisecond up. Sample readiness
            // without sleeping for the last fraction of a timer interval.
            let wait = if cfg!(target_os = "macos") && wait < MS {
                Duration::ZERO
            } else {
                wait
            };
            if let Some(probe) = &mut endpoint.traffic().probe {
                probe.poll();
            }
            driver.wait(wait)?;
        }
    }
}

struct Measurement {
    stream: TcpStream,
    elapsed: Duration,
    used: Duration,
    allocations: u64,
    peak: usize,
    overruns: usize,
    sent: u64,
    received: u64,
}

fn measure(stream: TcpStream, endpoint: &mut impl Trial, seconds: u32) -> io::Result<Measurement> {
    let mut driver = Driver::new(stream)?;
    drive(&mut driver, endpoint, Instant::now() + SETUP, true)?;
    let start = cpu();
    let stop = Instant::now() + Duration::from_secs(u64::from(seconds) + 5);
    let (result, allocations, peak) =
        hgl_alloc_count::measure(|| drive(&mut driver, endpoint, stop, false));
    let used = cpu() - start;
    let elapsed = endpoint.traffic().elapsed();
    let (sent, received) = driver.byte_counts();
    Ok(Measurement {
        stream: driver.into_stream()?,
        elapsed,
        used,
        allocations,
        peak,
        overruns: result?,
        sent,
        received,
    })
}

fn wait(fd: &impl std::os::fd::AsFd, writing: bool, until: Instant) -> io::Result<()> {
    while Instant::now() < until {
        if ready(fd, writing, until.saturating_duration_since(Instant::now()))? {
            return Ok(());
        }
    }
    Err(io::ErrorKind::TimedOut.into())
}

fn connect(addr: SocketAddr) -> io::Result<TcpStream> {
    let stream = dial(addr)?;
    let until = Instant::now() + SETUP;
    finish_connect(
        || wait(&stream, true, until),
        || stream.take_error(),
        || stream.peer_addr(),
    )?;
    Ok(stream)
}

// A writable wake may be stale. SO_ERROR reports refusal, but a clear
// error alone does not establish a peer (#3652).
fn finish_connect(
    mut writable: impl FnMut() -> io::Result<()>,
    mut error: impl FnMut() -> io::Result<Option<io::Error>>,
    mut peer: impl FnMut() -> io::Result<SocketAddr>,
) -> io::Result<()> {
    loop {
        writable()?;
        if let Some(e) = error()? {
            return Err(e);
        }
        match peer() {
            Ok(_) => return Ok(()),
            Err(e)
                if e.kind() == io::ErrorKind::NotConnected
                    || e.raw_os_error() == Some(rustix::io::Errno::INPROGRESS.raw_os_error()) =>
            {
                continue;
            }
            Err(e) => return Err(e),
        }
    }
}

fn accept(listener: &TcpListener) -> io::Result<TcpStream> {
    let until = Instant::now() + Duration::from_secs(120);
    loop {
        wait(listener, false, until)?;
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(true)?;
                return Ok(stream);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e),
        }
    }
}

fn exchange(stream: &mut TcpStream, mut bytes: &mut [u8], send: bool) -> io::Result<()> {
    let until = Instant::now() + SETUP;
    while !bytes.is_empty() {
        wait(stream, send, until)?;
        match if send {
            stream.write(bytes)
        } else {
            stream.read(bytes)
        } {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => bytes = &mut bytes[n..],
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn session(caller: bool, server: ProcessId, blocks: usize) -> io::Result<Session> {
    let mut settings = Settings::default();
    settings.frame.max_pending_messages = 1;
    settings.frame.max_pending_bytes = BLOCK as u32;
    settings.frame.max_message_bytes = BLOCK as u32;
    settings.mux.channels = 3;
    settings.mux.queue_bytes = QUEUE - SOCKET_LIMIT;
    settings.mux.control_bytes = CONTROL;
    // hgl_std#134 §4. Even a burst of the largest controls (size offers)
    // must fit the allowance ahead of an admitted ORDER.
    settings.mux.control_burst = 8;
    assert!(settings.mux.control_burst * (BLOCK - PIECE + 12) <= CONTROL);
    settings.mux.window = (blocks * PIECE) as u32;
    let client = ProcessId(1);
    let (local, peer) = if caller {
        (client, server)
    } else {
        (server, client)
    };
    Session::new(local, peer, settings).map_err(invalid)
}

fn protocol(
    addr: SocketAddr,
    listener: Option<&TcpListener>,
    traffic: Traffic,
    mut session: Session,
    epoch: Instant,
) -> io::Result<(TcpStream, Protocol)> {
    let (stream, attempt, accepted_at) = if let Some(listener) = listener {
        let mut stream = accept(listener)?;
        let accepted_at = Time(epoch.elapsed());
        let mut bytes = [0; 48];
        exchange(&mut stream, &mut bytes, false)?;
        (
            stream,
            Attempt::decode(&bytes).map_err(invalid)?,
            accepted_at,
        )
    } else {
        session.tick(Time(epoch.elapsed()), 0).map_err(invalid)?;
        let Some(Event::Dial(a)) = session.poll() else {
            return Err(io::Error::other("dial not due"));
        };
        let mut stream = connect(addr)?;
        exchange(&mut stream, &mut a.encode(), true)?;
        (stream, a, Time(epoch.elapsed()))
    };
    session
        .opened(Time(epoch.elapsed()), attempt, accepted_at)
        .map_err(invalid)?;
    Ok((
        stream,
        Protocol {
            session,
            attempt,
            epoch,
            traffic,
            order_open: false,
            order_queued: false,
        },
    ))
}

// After the FINISH echo, the protocol has no pending application bytes.
// Use the same socket to forward the caller's results, outside measurement.
// A bounded record prevents peer-supplied lengths from sizing allocations.
fn round_trips(
    stream: &mut TcpStream,
    traffic: &mut Traffic,
    deadline: Duration,
) -> io::Result<Value> {
    let mut summary = [0u8; 1024];
    if traffic.caller {
        let stats = traffic.orders.summary(deadline);
        let mut cursor = &mut summary[..];
        serde_json::to_writer(&mut cursor, &stats)?;
        cursor.fill(b' ');
        exchange(stream, &mut summary, true)?;
        Ok(stats)
    } else {
        exchange(stream, &mut summary, false)?;
        let stats: Value = serde_json::from_slice(&summary)?;
        if stats["count"] != traffic.orders.count
            || stats["suppressed"] != traffic.orders.suppressed
        {
            return Err(io::Error::other("order counts disagree"));
        }
        Ok(stats)
    }
}

fn report(
    mut m: Measurement,
    mut t: Traffic,
    peak: usize,
    config: &Options,
    deadline: Duration,
    carrier: Carrier,
    load: Load,
) -> io::Result<()> {
    let stats = round_trips(&mut m.stream, &mut t, deadline)?;
    let mib = t.images as f64 * PIECE as f64 / 1048576.;
    let per = (mib != 0.).then(|| m.used.as_secs_f64() * 1e6 / mib);
    let condition = json!({
        "role":if t.caller {"dial"} else {"listen"},
        "carrier":if carrier==Carrier::Plain {"plain"} else {"session"},
        "echo_first": carrier==Carrier::EchoFirst,
        "probe": t.probe.as_mut().map(|p| p.report(t.caller)),
        "condition":format!("{load:?}").to_lowercase(),
        "seconds":config.seconds,"deadline_ms":deadline.as_millis(),"outstanding":config.order_window(),
        "loss":if config.loss_every==0 {"none"} else {"listener suppresses every Nth application echo"},
        "loss_every":config.loss_every,
        "image_window": load.bulk().then_some(t.image_window),
        "image_credit_bytes": load.bulk().then_some(t.image_window * PIECE),
        "setup_rtt_us": t.setup_rtt_us, "block_us": t.setup_rtt_us.map(|_| config.block_us),
        "orders":stats, "deltas":t.deltas,"pieces":t.images,"held_replies":t.held_replies,
        "bytes_sent":m.sent,"bytes_received":m.received,"image_bytes":t.images * PIECE as u64,
        "mib_per_s":mib/m.elapsed.as_secs_f64(),"cpu_us_per_mib":per,
        "allocations":m.allocations,"peak_extra":m.peak,"peak_heap":peak,"overruns":m.overruns,
    });
    println!("{condition}");
    t.check()
}

fn suite(
    addr: SocketAddr,
    listener: Option<&TcpListener>,
    config: &Options,
    mut child: Option<&mut dyn BufRead>,
) -> io::Result<()> {
    let caller = listener.is_none();
    let deadline = config.deadline(addr);
    let setup = match listener {
        Some(l) => accept(l)?,
        None => connect(addr)?,
    };
    let credit = credit::setup(setup, caller, config, deadline.as_millis() as u32)?;
    for (carrier, load) in config.conditions() {
        let (result, _, peak) = hgl_alloc_count::measure(|| -> io::Result<_> {
            let count = if caller {
                config.seconds as usize * 1000
            } else {
                0
            };
            let orders = Orders::new(
                count,
                config.order_window() as usize,
                config.loss_every as usize,
            );
            let window = if load.bulk() { credit.blocks } else { HOLD };
            let mut traffic = Traffic::new(caller, load, orders, window);
            if load.bulk() {
                traffic.setup_rtt_us = credit.rtt_us;
            }
            if config.probe {
                traffic.probe = Some(Probe::new(
                    config.seconds as usize * 1000,
                    caller,
                    carrier == Carrier::EchoFirst,
                ));
            }
            if carrier == Carrier::Plain {
                let stream = if let Some(l) = listener {
                    accept(l)?
                } else {
                    connect(addr)?
                };
                let mut ep = Plain::new(traffic);
                Ok((measure(stream, &mut ep, config.seconds)?, ep.traffic))
            } else {
                let pair = session(caller, ProcessId(2), traffic.image_window)?;
                let (stream, mut ep) = protocol(addr, listener, traffic, pair, Instant::now())?;
                Ok((measure(stream, &mut ep, config.seconds)?, ep.traffic))
            }
        });
        let (measurement, traffic) = result?;
        report(measurement, traffic, peak, config, deadline, carrier, load)?;
        if let Some(pipe) = &mut child {
            // Drain each condition promptly, even with a small pipe buffer.
            let mut line = String::new();
            if pipe.read_line(&mut line)? == 0 {
                return Err(io::Error::other("missing listener report"));
            }
            print!("{line}");
        }
    }
    Ok(())
}

fn loopback() -> SocketAddr {
    SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, 0))
}

fn local(options: &Options) -> io::Result<()> {
    let mut child = Command::new(env::current_exe()?)
        .arg("loop-peer")
        .args(env::args_os().skip(2))
        .stdout(Stdio::piped())
        .spawn()?;
    let result = (|| {
        let mut pipe = io::BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        pipe.read_line(&mut line)?;
        let addr = line
            .trim()
            .parse()
            .map_err(|_| io::Error::other("listener did not start"))?;
        suite(addr, None, options, Some(&mut pipe))
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    result?;
    if !status.success() {
        return Err(io::Error::other("listener failed"));
    }
    recovery::run()
}

pub(super) fn main() -> io::Result<()> {
    match Cli::parse().role {
        Role::Loop(options) => local(&options),
        Role::LoopPeer(options) => {
            let listener = listen(loopback())?;
            let addr = listener.local_addr()?;
            println!("{addr}");
            suite(addr, Some(&listener), &options, None)
        }
        Role::Listen { addr, options } => suite(addr, Some(&listen(addr)?), &options, None),
        Role::Dial { addr, options } => suite(addr, None, &options, None),
        Role::Recovery => recovery::run(),
        Role::RecoveryPeer { addr, start } => recovery::serve(addr, ProcessId(start)),
    }
}
