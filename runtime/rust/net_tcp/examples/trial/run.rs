//! Connect a real pair, warm it up, and measure each process independently.
use super::carrier::{Plain, Protocol, Trial, invalid};
use super::options::{Carrier, Cli, Options, Role};
use super::orders::Orders;
use super::probe::Probe;
use super::traffic::{Load, MS, PIECE, Traffic};
use clap::Parser;
use hgl_net::{
    ProcessId, Time,
    link::Attempt,
    session::{Event, Session, Settings},
};
use hgl_net_tcp::{BLOCK, Driver, QUEUE, dial, listen, ready};
use rustix::time::{ClockId, clock_gettime};
use serde_json::{Value, json};
use std::env;
use std::io::{self, BufRead, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[path = "recovery.rs"]
mod recovery;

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
        let wake = endpoint
            .traffic()
            .schedule(now)
            .min(endpoint.deadline()?)
            .min(stop);
        let again = driver.turn(endpoint, until)?;
        if Instant::now() > until {
            overruns += 1;
        }
        if (warm && endpoint.traffic().warmed()) || (endpoint.traffic().done && !driver.pending()) {
            return Ok(overruns);
        }
        if !again {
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
    wait(&stream, true, Instant::now() + SETUP)?;
    if let Some(e) = stream.take_error()? {
        return Err(e);
    }
    Ok(stream)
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

// Check both command lines before warm-up. In particular the caller must
// know exactly which echoes the listener will omit from its reply window.
fn agree(
    stream: &mut TcpStream,
    config: &Options,
    deadline: Duration,
    carrier: Carrier,
    load: Load,
) -> io::Result<()> {
    let mut record = [0; 24];
    let settings = [
        config.seconds,
        config.window(),
        config.loss_every,
        deadline.as_millis() as u32,
        carrier as u32 | (u32::from(config.probe) << 16),
        load as u32,
    ];
    for (field, value) in record.as_chunks_mut::<4>().0.iter_mut().zip(settings) {
        field.copy_from_slice(&value.to_be_bytes());
    }
    let mut other = [0; 24];
    exchange(stream, &mut record, true)?;
    exchange(stream, &mut other, false)?;
    if record != other {
        return Err(io::Error::other("trial conditions disagree"));
    }
    Ok(())
}

fn session(caller: bool, server: ProcessId) -> io::Result<Session> {
    let mut settings = Settings::default();
    settings.frame.max_pending_messages = 1;
    settings.frame.max_pending_bytes = BLOCK as u32;
    settings.frame.max_message_bytes = BLOCK as u32;
    settings.mux.channels = 3;
    settings.mux.queue_bytes = QUEUE;
    settings.mux.window = (2 * PIECE) as u32;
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
        "seconds":config.seconds,"deadline_ms":deadline.as_millis(),"outstanding":config.window(),
        "loss":if config.loss_every==0 {"none"} else {"listener suppresses every Nth application echo"},
        "loss_every":config.loss_every,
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
    for (carrier, load) in config.conditions() {
        let (result, _, peak) = hgl_alloc_count::measure(|| -> io::Result<_> {
            let count = if caller {
                config.seconds as usize * 1000
            } else {
                0
            };
            let orders = Orders::new(count, config.window() as usize, config.loss_every as usize);
            let mut traffic = Traffic::new(caller, load, orders);
            if config.probe {
                traffic.probe = Some(Probe::new(
                    config.seconds as usize * 1000,
                    caller,
                    carrier == Carrier::EchoFirst,
                ));
            }
            if carrier == Carrier::Plain {
                let mut stream = if let Some(l) = listener {
                    accept(l)?
                } else {
                    connect(addr)?
                };
                agree(&mut stream, config, deadline, carrier, load)?;
                let mut ep = Plain::new(traffic);
                Ok((measure(stream, &mut ep, config.seconds)?, ep.traffic))
            } else {
                let (mut stream, mut ep) = protocol(
                    addr,
                    listener,
                    traffic,
                    session(caller, ProcessId(2))?,
                    Instant::now(),
                )?;
                agree(&mut stream, config, deadline, carrier, load)?;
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
