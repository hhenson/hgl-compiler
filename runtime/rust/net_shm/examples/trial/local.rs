//! Exercise the carrier across a real exec. Both peers use this binary.
mod figures;
use hgl_net_shm::{BLOCK, Carrier, Endpoint, Launch};
use nix::poll::{PollFd, PollFlags, poll};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(10);

fn command(mode: &str) -> Command {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.arg(mode);
    cmd
}

fn reap(launch: &mut Launch) -> bool {
    let start = Instant::now();
    loop {
        if let Some(status) = launch.reap().unwrap() {
            return status.success();
        }
        assert!(start.elapsed() < LIMIT);
        std::thread::yield_now();
    }
}

fn receive(peer: &mut Endpoint, out: &mut [u8; BLOCK], sleep: bool) -> (usize, bool) {
    let mut polled = false;
    loop {
        if let Some(bytes) = peer.receive(out).unwrap() {
            return (bytes.len(), polled);
        }
        if sleep && let Some(fd) = peer.arm().unwrap() {
            polled = true;
            let mut fds = [PollFd::new(fd, PollFlags::POLLIN)];
            assert_eq!(poll(&mut fds, 10_000u16).unwrap(), 1);
        }
        std::hint::spin_loop();
    }
}

// #3548. A full ring must neither park the writer nor release its
// reservation when link retires it. A fresh launch gets a fresh object.
fn check() {
    let mut stalled = Launch::default();
    let mut other = Launch::default();
    let slow = stalled.start(command("stall"), 1, LIMIT).unwrap();
    for _ in 0..4 {
        assert!(slow.send(&[1; BLOCK], false).unwrap());
    }
    assert!(!slow.send(&[2], false).unwrap());
    let fast = other.start(command("echo"), 2, LIMIT).unwrap();
    let mut out = [0; BLOCK];
    for n in 1..=100u8 {
        assert!(!slow.send(&[2], false).unwrap());
        assert!(fast.send(&[n; BLOCK], false).unwrap());
        assert_eq!(receive(fast, &mut out, true).0, BLOCK);
        assert_eq!(out, [n; BLOCK]);
    }
    assert!(reap(&mut other));
    assert!(stalled.endpoint().is_ok());
    stalled.retire();
    assert!(stalled.endpoint().is_err());
    assert!(stalled.reap().unwrap().is_none());
    assert!(
        matches!(stalled.start(command("echo"),2,LIMIT), Err(e) if e.kind()==std::io::ErrorKind::WouldBlock)
    );
    stalled.kill().unwrap();
    assert!(!reap(&mut stalled));

    // The child expects generation 4. Its refusal must reach the actual
    // TCP path before either carrier carries application bytes.
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let Carrier::Tcp(mut stream, _) = stalled
        .connect(command("refuse"), 3, LIMIT, || {
            TcpStream::connect(listener.local_addr()?)
        })
        .unwrap()
    else {
        panic!()
    };
    stream.write_all(b"tcp").unwrap();
    let mut bytes = [0; 3];
    listener.accept().unwrap().0.read_exact(&mut bytes).unwrap();
    assert_eq!(&bytes, b"tcp");
    assert!(reap(&mut stalled));
    println!("passed: 100 duplex blocks beside a stalled child, kill and reap, refusal to TCP");
}

pub(super) fn run() {
    match std::env::args().nth(1).as_deref() {
        Some("check") => check(),
        Some("measure") => figures::measure(),
        Some("serve") => figures::serve(),
        Some("stall") => {
            let _peer = Endpoint::inherit(1).unwrap();
            std::thread::sleep(3 * LIMIT);
        }
        Some("echo") => {
            let mut peer = Endpoint::inherit(2).unwrap();
            let mut out = [0; BLOCK];
            for _ in 0..100 {
                let (n, _) = receive(&mut peer, &mut out, true);
                assert!(peer.send(&out[..n], false).unwrap());
            }
        }
        Some("refuse") => assert!(Endpoint::inherit(4).is_err()),
        _ => panic!("expected check or measure"),
    }
}
