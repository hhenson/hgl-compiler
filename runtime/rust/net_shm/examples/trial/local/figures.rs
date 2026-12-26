//! #3548.5. One outstanding request. Busy caller, busy or sleeping
//! responder. Time on the caller alone, CPU charged to both ends.
use super::{BLOCK, Endpoint, Launch, command, receive};
use nix::fcntl::{FcntlArg, OFlag, fcntl};
use nix::sys::resource::{UsageWho, getrusage};
use nix::sys::time::TimeValLike;
use std::fs::File;
use std::io::{self, ErrorKind::WouldBlock, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::AsFd;
use std::time::{Duration, Instant};

const WARM: usize = 100;
const SAMPLES: usize = 1000;

enum Path<'a> {
    Ring(&'a mut Endpoint),
    Stream(File, File),
}

impl Path<'_> {
    fn tcp(stream: TcpStream, sleep: bool) -> Self {
        stream.set_nodelay(true).unwrap();
        Self::stream(&stream, &stream, sleep)
    }

    fn stream(reader: &impl AsFd, writer: &impl AsFd, sleep: bool) -> Self {
        let read = File::from(reader.as_fd().try_clone_to_owned().unwrap());
        if !sleep {
            let flags = fcntl(&read, FcntlArg::F_GETFL).unwrap();
            fcntl(
                &read,
                FcntlArg::F_SETFL(OFlag::from_bits_retain(flags) | OFlag::O_NONBLOCK),
            )
            .unwrap();
        }
        Self::Stream(
            read,
            File::from(writer.as_fd().try_clone_to_owned().unwrap()),
        )
    }

    fn send(&mut self, mut bytes: &[u8]) {
        match self {
            Self::Ring(peer) => assert!(peer.send(bytes, false).unwrap()),
            Self::Stream(_, writer) => {
                while !bytes.is_empty() {
                    match writer.write(bytes) {
                        Err(e) if e.kind() == WouldBlock => std::hint::spin_loop(),
                        Ok(n) if n > 0 => bytes = &bytes[n..],
                        other => panic!("write {other:?}"),
                    }
                }
            }
        }
    }

    fn read(&mut self, out: &mut [u8; BLOCK], size: usize, sleep: bool) -> bool {
        match self {
            Self::Ring(peer) => {
                let (count, polled) = receive(peer, out, sleep);
                assert_eq!(count, size);
                polled
            }
            Self::Stream(reader, _) => {
                let mut pos = 0;
                while pos < size {
                    match reader.read(&mut out[pos..size]) {
                        Err(e) if e.kind() == WouldBlock => std::hint::spin_loop(),
                        Ok(n) if n > 0 => pos += n,
                        other => panic!("read {other:?}"),
                    }
                }
                false
            }
        }
    }
}

fn cpu_us() -> i64 {
    let usage = getrusage(UsageWho::RUSAGE_SELF).unwrap();
    (usage.user_time() + usage.system_time()).num_microseconds()
}

pub(super) fn serve() {
    let mut args = std::env::args().skip(2);
    let size = args.next().unwrap().parse().unwrap();
    let sleep = args.next().unwrap().parse().unwrap();
    let mut endpoint;
    let mut path = match args.next().unwrap().as_str() {
        "shm" => {
            endpoint = Endpoint::inherit(1).unwrap();
            Path::Ring(&mut endpoint)
        }
        "pipe" => Path::stream(&io::stdin(), &io::stdout(), sleep),
        addr => Path::tcp(TcpStream::connect(addr).unwrap(), sleep),
    };
    let mut out = [0; BLOCK];
    let mut start = 0;
    let mut polls = 0u64;
    for i in 0..WARM + SAMPLES {
        if i == WARM {
            start = cpu_us();
        }
        if path.read(&mut out, size, sleep) && i >= WARM {
            polls += 1;
        }
        path.send(&out[..size]);
    }
    let elapsed = cpu_us() - start;
    out[..8].copy_from_slice(&elapsed.to_ne_bytes());
    out[8..16].copy_from_slice(&polls.to_ne_bytes());
    path.send(&out[..16]);
}

fn time(mut path: Path<'_>, size: usize, sleep: bool) {
    let mut data = [0x5a; BLOCK];
    let mut out = [0; BLOCK];
    let mut times = Vec::with_capacity(SAMPLES);
    let mut sends = Vec::with_capacity(SAMPLES);
    let mut cpu = 0;
    for i in 0..WARM + SAMPLES {
        if i == WARM {
            cpu = cpu_us();
        }
        data[..8].copy_from_slice(&(i as u64).to_ne_bytes());
        if sleep {
            std::thread::sleep(Duration::from_micros(250));
        }
        let start = Instant::now();
        path.send(&data[..size]);
        let send = start.elapsed();
        path.read(&mut out, size, false);
        let rtt = start.elapsed();
        assert_eq!(&data[..size], &out[..size]);
        if i >= WARM {
            times.push(rtt);
            sends.push(send);
        }
    }
    cpu = cpu_us() - cpu;
    path.read(&mut out, 16, false);
    let polls = u64::from_ne_bytes(out[8..16].try_into().unwrap());
    cpu += i64::from_ne_bytes(out[..8].try_into().unwrap());
    let mib = (2 * size * SAMPLES) as f64 / 1048576.0;
    times.sort_unstable();
    sends.sort_unstable();
    let us = |d: Duration| d.as_secs_f64() * 1e6;
    println!(
        "{size} {} {:.3} {:.3} {:.3} {:.3} {polls}",
        if sleep { "idle" } else { "busy" },
        us(times[SAMPLES / 2]),
        us(times[SAMPLES * 99 / 100]),
        us(sends[SAMPLES / 2]),
        cpu as f64 / 1000.0 / mib
    );
}

pub(super) fn measure() {
    println!("carrier bytes responder RTT50_us RTT99_us send50_us CPU_ms/MiB shm_polls");
    for size in [32, BLOCK] {
        for sleep in [false, true] {
            for kind in ["shm", "tcp", "pipe"] {
                let mut cmd = command("serve");
                cmd.arg(size.to_string()).arg(sleep.to_string());
                print!("{kind} ");
                match kind {
                    "shm" => {
                        let mut launch = Launch::default();
                        cmd.arg(kind);
                        let peer = launch.start(cmd, 1, None).unwrap();
                        time(Path::Ring(peer), size, sleep);
                        assert!(launch.wait().unwrap().success());
                    }
                    "tcp" => {
                        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
                        let mut child = cmd
                            .arg(listener.local_addr().unwrap().to_string())
                            .spawn()
                            .unwrap();
                        time(Path::tcp(listener.accept().unwrap().0, false), size, sleep);
                        assert!(child.wait().unwrap().success());
                    }
                    _ => {
                        let (r1, w1) = io::pipe().unwrap();
                        let (r2, w2) = io::pipe().unwrap();
                        let mut child = cmd.arg(kind).stdin(r1).stdout(w2).spawn().unwrap();
                        drop(cmd);
                        time(Path::stream(&r2, &w1, false), size, sleep);
                        assert!(child.wait().unwrap().success());
                    }
                }
            }
        }
    }
}
