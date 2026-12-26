//! Exercise the carrier across a real exec. Both peers use this binary.
mod figures;
use hgl_net_shm::{BLOCK, Carrier, Endpoint, Launch};
use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::process::ExitStatusExt;
use std::process::Command;

fn command(mode: &str) -> Command {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.arg(mode);
    cmd
}

// Also clean up the parked child if a process assertion unwinds.
#[derive(Default)]
struct Stalled(Launch);

impl Drop for Stalled {
    fn drop(&mut self) {
        if self.0.kill().is_ok() {
            let _ = self.0.wait();
        }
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
            while let Err(error) = poll(&mut fds, PollTimeout::NONE) {
                assert_eq!(error, nix::errno::Errno::EINTR);
            }
        }
        std::hint::spin_loop();
    }
}

// #3548. A full ring must neither park the writer nor release its
// reservation when link retires it. A fresh launch gets a fresh object.
fn check() {
    // #3548.1. Even dropping the original endpoint must not make the
    // committed first slot available to a second writer at cursor zero.
    let mut once = Launch::default();
    let first = once.start(command("duplicate"), 5, None).unwrap();
    let mut original = [0; BLOCK];
    assert_eq!(receive(first, &mut original, true).0, 16);
    assert_eq!(&original[..16], b"first and unique");
    assert!(once.wait().unwrap().success());

    let mut guard = Stalled::default();
    let stalled = &mut guard.0;
    let mut other = Launch::default();
    let slow = stalled.start(command("stall"), 1, None).unwrap();
    for _ in 0..4 {
        assert!(slow.send(&[1; BLOCK], false).unwrap());
    }
    assert!(!slow.send(&[2], false).unwrap());
    let fast = other.start(command("echo"), 2, None).unwrap();
    let mut out = [0; BLOCK];
    for n in 1..=100u8 {
        assert!(!slow.send(&[2], false).unwrap());
        assert!(fast.send(&[n; BLOCK], false).unwrap());
        assert_eq!(receive(fast, &mut out, true).0, BLOCK);
        assert_eq!(out, [n; BLOCK]);
    }
    assert!(other.wait().unwrap().success());
    assert!(stalled.endpoint().is_ok());
    stalled.retire();
    assert!(stalled.endpoint().is_err());
    assert!(stalled.reap().unwrap().is_none());
    assert!(
        matches!(stalled.start(command("echo"),2,None), Err(e) if e.kind()==std::io::ErrorKind::WouldBlock)
    );
    stalled.kill().unwrap();
    assert_eq!(stalled.wait().unwrap().signal(), Some(nix::libc::SIGKILL));

    // The child expects generation 4. Its refusal must reach the actual
    // TCP path before either carrier carries application bytes.
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let Carrier::Tcp(mut stream, _) = stalled
        .connect(command("refuse"), 3, None, || {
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
    assert!(stalled.wait().unwrap().success());
    println!(
        "passed: single child claim through drop, 100 duplex blocks beside a stalled child, kill and reap, refusal to TCP"
    );
}

pub(super) fn run() {
    match std::env::args().nth(1).as_deref() {
        Some("check") => check(),
        Some("measure") => figures::measure(),
        Some("serve") => figures::serve(),
        Some("duplicate") => {
            let mut peer = Endpoint::inherit(5).unwrap();
            assert!(peer.send(b"first and unique", false).unwrap());
            assert!(
                matches!(Endpoint::inherit(5), Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists),
                "duplicate while held"
            );
            drop(peer);
            assert!(
                matches!(Endpoint::inherit(5), Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists),
                "duplicate after drop"
            );
        }
        Some("stall") => {
            let _peer = Endpoint::inherit(1).unwrap();
            loop {
                std::thread::park();
            }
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
