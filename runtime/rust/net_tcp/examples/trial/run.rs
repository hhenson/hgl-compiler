//! Connect a real pair, warm it up, and measure each process independently.
use super::carrier::{Plain, Protocol, Trial, invalid};
use super::traffic::{Load, MS, PIECE, Traffic};
use hgl_net::{
    ProcessId, Time,
    link::Attempt,
    session::{Event, Session, Settings},
};
use hgl_net_tcp::{BLOCK, Driver, QUEUE, dial, listen, ready};
use rustix::time::{ClockId, clock_gettime};
use std::env;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[path = "recovery.rs"]
mod recovery;

const SETUP: Duration = Duration::from_secs(3);

fn cpu() -> Duration {
    clock_gettime(ClockId::ProcessCPUTime).try_into().unwrap()
}

fn report(
    t: &mut Traffic,
    elapsed: Duration,
    used: Duration,
    allocations: u64,
    peak: usize,
    overruns: usize,
    deadline: Duration,
) {
    let mib = t.images as f64 * PIECE as f64 / 1048576.;
    let rate = mib / elapsed.as_secs_f64();
    let per = if mib == 0. {
        0.
    } else {
        used.as_secs_f64() * 1e6 / mib
    };
    println!(
        "deltas={} pieces={} held_replies={} MiB/s={rate:.2} CPU_us/MiB={per:.1} allocations={allocations} peak_extra={peak} overruns={overruns}",
        t.deltas, t.images, t.held_replies
    );
    if t.caller {
        t.samples.sort_unstable();
        let n = t.samples.len();
        let rank = |p: usize| {
            let d = t.samples[(n * p).div_ceil(1000) - 1];
            if d == Duration::MAX {
                "miss".to_owned()
            } else {
                format!("{:.1}", d.as_secs_f64() * 1e6)
            }
        };
        println!(
            "scheduled={n} us p50={} p99={} p99.9={} worst={} skipped={} unanswered={} misses={} slowest_answer_us={}",
            rank(500),
            rank(990),
            rank(999),
            rank(1000),
            n - t.submitted,
            t.submitted - t.samples.partition_point(|&d| d < Duration::MAX),
            n - t.samples.partition_point(|&d| d <= deadline),
            t.samples
                .iter()
                .rev()
                .find(|&&d| d != Duration::MAX)
                .map_or(0, Duration::as_micros)
        );
    }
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
            driver.wait(wait)?;
        }
    }
}

fn measure(
    stream: TcpStream,
    endpoint: &mut impl Trial,
    seconds: u32,
    deadline: Duration,
) -> io::Result<()> {
    let mut driver = Driver::new(stream)?;
    drive(&mut driver, endpoint, Instant::now() + SETUP, true)?;
    let start = cpu();
    let stop = Instant::now() + Duration::from_secs(u64::from(seconds) + 5);
    let (result, allocations, peak) =
        hgl_alloc_count::measure(|| drive(&mut driver, endpoint, stop, false));
    let used = cpu() - start;
    let t = endpoint.traffic();
    report(
        t,
        t.elapsed(),
        used,
        allocations,
        peak,
        result.as_ref().copied().unwrap_or_default(),
        deadline,
    );
    result?;
    t.check()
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

fn suite(
    addr: SocketAddr,
    listener: Option<&TcpListener>,
    seconds: u32,
    deadline: Duration,
) -> io::Result<()> {
    let caller = listener.is_none();
    println!(
        "seconds={seconds} deadline_us={} threads=1",
        deadline.as_micros()
    );
    for plain in [false, true] {
        for load in [Load::Orders, Load::Deltas, Load::Images, Load::Held] {
            println!(
                "{} {} {load:?}",
                if caller { "caller" } else { "server" },
                if plain { "plain" } else { "session" }
            );
            let (result, _, peak) = hgl_alloc_count::measure(|| -> io::Result<()> {
                let traffic = Traffic::new(caller, load, seconds as usize * 1000);
                if plain {
                    let stream = if let Some(l) = listener {
                        accept(l)?
                    } else {
                        connect(addr)?
                    };
                    measure(stream, &mut Plain::new(traffic), seconds, deadline)?;
                } else {
                    let (stream, mut ep) = protocol(
                        addr,
                        listener,
                        traffic,
                        session(caller, ProcessId(2))?,
                        Instant::now(),
                    )?;
                    measure(stream, &mut ep, seconds, deadline)?;
                }
                Ok(())
            });
            result?;
            println!("peak_heap={peak}");
        }
    }
    Ok(())
}

pub(super) fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().collect();
    let usage = || io::Error::other("trial loop SECONDS | serve ADDR SECONDS | call ADDR SECONDS");
    if args.len() == 4 && args[1] == "recovery-peer" {
        return recovery::serve(
            args[2].parse().map_err(|_| usage())?,
            ProcessId(args[3].parse().map_err(|_| usage())?),
        );
    }
    if args.len() == 2 && args[1] == "recovery" {
        return recovery::run();
    }
    let seconds = args
        .last()
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|s| (2..=3600).contains(s))
        .ok_or_else(usage)?;
    match args.get(1).map(String::as_str) {
        Some("serve" | "call") if args.len() == 4 => {
            let addr = args[2].parse().map_err(|_| usage())?;
            let listener = if args[1] == "serve" {
                Some(listen(addr)?)
            } else {
                None
            };
            if let Some(l) = &listener {
                println!("{}", l.local_addr()?);
            }
            suite(
                addr,
                listener.as_ref(),
                seconds,
                if addr.ip().is_loopback() {
                    2 * MS
                } else {
                    5 * MS
                },
            )
        }
        Some("loop") if args.len() == 3 => {
            let mut child = Command::new(env::current_exe()?)
                .args(["serve", "127.0.0.1:0", &args[2]])
                .stdout(Stdio::piped())
                .spawn()?;
            let mut pipe = io::BufReader::new(child.stdout.take().unwrap());
            let mut line = String::new();
            use std::io::BufRead;
            pipe.read_line(&mut line)?;
            let addr = line.trim().parse().map_err(|_| usage())?;
            let result = suite(addr, None, seconds, 2 * MS);
            if result.is_err() {
                let _ = child.kill();
            }
            io::copy(&mut pipe, &mut io::stdout())?;
            let status = child.wait()?;
            result?;
            if !status.success() {
                return Err(io::Error::other("server failed"));
            }
            recovery::run()
        }
        _ => Err(usage()),
    }
}
