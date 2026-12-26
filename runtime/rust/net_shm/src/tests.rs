//! #3548. Two views of one real mapping. Only the test drives time.
use super::*;
use hgl_net::link::{Action, Link, Message, Settings};
use hgl_net::{ProcessId, Time};
use std::sync::atomic::Ordering::Release;
use std::time::Duration;

fn pair() -> (Endpoint, Endpoint) {
    let (map, file) = Mapping::create().unwrap();
    map.layout().version.store(VERSION, Relaxed);
    map.layout().generation.store(7, Release);
    let (a, b) = UnixStream::pair().unwrap();
    (
        Endpoint::open(map, a, 7, 0).unwrap(),
        Endpoint::open(Mapping::open(&file).unwrap(), b, 7, 1).unwrap(),
    )
}

#[test]
fn every_cut_before_commit_on_first_and_reused_slots_is_invisible() {
    let (mut a, mut b) = pair();
    let mut out = [0; BLOCK];
    for round in 0..=SLOTS {
        let data = [round as u8 + 1; BLOCK];
        let mut cuts = 0;
        assert!(
            a.offer(&data, false, || {
                assert!(b.receive(&mut out).unwrap().is_none());
                cuts += 1;
            })
            .unwrap()
        );
        assert_eq!(cuts, BLOCK / 8 + 1);
        assert_eq!(b.receive(&mut out).unwrap().unwrap(), data);
    }
}

#[test]
fn pressure_is_local_and_control_has_a_turn() {
    let (mut a, mut stopped) = pair();
    let (mut c, mut d) = pair();
    let mut out = [0; BLOCK];
    for i in 1..SLOTS {
        assert!(a.send(&[i as u8], false).unwrap());
    }
    assert!(!a.send(&[5], false).unwrap());
    assert!(a.send(&[5], true).unwrap());
    for size in [1, 7, 8, 9, 31, 32, 33, BLOCK - 1, BLOCK] {
        assert!(!a.send(&[6], true).unwrap());
        let data = vec![size as u8; size];
        assert!(c.send(&data, false).unwrap());
        assert!(d.send(&data, true).unwrap());
        assert_eq!(c.receive(&mut out).unwrap().unwrap(), data);
        assert_eq!(d.receive(&mut out).unwrap().unwrap(), data);
    }
    for i in 1..=SLOTS {
        assert_eq!(stopped.receive(&mut out).unwrap().unwrap(), [i as u8]);
    }
    assert!(a.send(&[6], false).unwrap());
}

#[test]
fn check_copied_lengths_sequences_and_acknowledgements() {
    let (mut a, mut b) = pair();
    let mut out = [0; BLOCK];
    let msg = Message::Heartbeat(hgl_net::SessionId(9));
    assert!(a.send(&msg.encode(), true).unwrap());
    let slot = a.map.layout().rings[0].slot(0);
    for length in [0, BLOCK as u64 + 1, u64::MAX] {
        slot.length.store(length, Relaxed);
        assert!(b.receive(&mut out).is_err());
    }
    slot.length.store(9, Relaxed);
    slot.commit.store(u64::MAX, SeqCst);
    assert!(b.receive(&mut out).is_err());
    slot.commit.store(1, SeqCst);
    let private = b.receive(&mut out).unwrap().unwrap();
    slot.body[0].store(0, Relaxed);
    slot.length.store(u64::MAX, Relaxed);
    assert_eq!(Message::decode(private), Ok(msg));
    assert!(a.send(&[1], false).unwrap());
    for ack in [0, 3, u64::MAX] {
        b.incoming().consumed.store(ack, Release);
        assert!(a.send(&[2], false).is_err());
    }
}

#[test]
fn wake_never_authorises_an_old_generation_or_layout() {
    let (mut a, mut b) = pair();
    assert!(b.arm().unwrap().is_some());
    assert!(a.send(&[1], true).unwrap());
    a.map.layout().version.store(VERSION + 1, Relaxed);
    assert!(b.arm().is_err());
    a.map.layout().version.store(VERSION, Relaxed);
    a.map.layout().generation.store(8, Release);
    assert!(b.receive(&mut [0; BLOCK]).is_err());
    assert!(b.send(&[2], true).is_err());
}

// #3528. Run the real confirmation and both silence clocks. A fragment
// counts once. Lose the next writer after half the payload.
#[test]
fn a_partial_write_and_a_wake_cannot_postpone_link_death() {
    let (mut reader, mut writer) = pair();
    let mut out = [0; BLOCK];
    let mut l = Link::new(ProcessId(1), ProcessId(2), Settings::default()).unwrap();
    let mut h = Link::new(ProcessId(2), ProcessId(1), Settings::default()).unwrap();
    let now = Time::default();
    l.tick(now, 0).unwrap();
    let Some(Action::Dial(path)) = l.poll() else {
        panic!()
    };
    l.opened(now, path, now).unwrap();
    h.opened(now, path, now).unwrap();
    for _ in 0..2 {
        let Some(Action::Send(_, m)) = l.poll() else {
            panic!()
        };
        assert!(reader.send(&m.encode(), true).unwrap());
        h.receive(
            now,
            path,
            Message::decode(writer.receive(&mut out).unwrap().unwrap()).unwrap(),
        )
        .unwrap();
        let Some(Action::Send(_, m)) = h.poll() else {
            panic!()
        };
        assert!(writer.send(&m.encode(), true).unwrap());
        if let Message::Confirmed(session) = m {
            h.confirmed_written(now, path, session).unwrap();
        }
        l.receive(
            now,
            path,
            Message::decode(reader.receive(&mut out).unwrap().unwrap()).unwrap(),
        )
        .unwrap();
    }
    let Some(Action::Live(_, session)) = l.poll() else {
        panic!()
    };
    assert_eq!(h.poll(), Some(Action::Live(path, session)));
    let last = Time(Duration::from_millis(100));
    assert!(reader.arm().unwrap().is_some());
    assert!(writer.send(b"fragment", false).unwrap());
    assert!(reader.receive(&mut out).unwrap().is_some());
    l.received(last, path).unwrap();
    assert!(reader.arm().unwrap().is_some());
    let partial = writer.map.layout().rings[1].slot(writer.sent);
    for word in &partial.body[..BLOCK / 16] {
        word.store(u64::MAX, Relaxed);
    }
    drop(writer);
    let dead = last.after(Settings::default().dead_after);
    assert_eq!(reader.arm().unwrap_err().kind(), io::ErrorKind::BrokenPipe);
    for ms in [2000, 4000, 6000, 6349] {
        let time = Time(Duration::from_millis(ms));
        assert!(reader.receive(&mut out).unwrap().is_none());
        l.tick(time, 0).unwrap();
        if let Some(action) = l.poll() {
            assert_eq!(action, Action::Send(path, Message::Heartbeat(session)));
            assert!(
                reader
                    .send(&Message::Heartbeat(session).encode(), true)
                    .unwrap()
            );
            l.sent(time, path).unwrap();
        }
        assert!(l.live().is_some());
    }
    l.tick(dead, 0).unwrap();
    assert_eq!(l.poll(), Some(Action::Stop(path, session)));
    assert_eq!(l.poll(), Some(Action::Dead(path, session)));
    assert_eq!(l.poll(), Some(Action::Close(path)));
    assert!(l.received(dead, path).is_err());
}

// #3548.3. The receiver checks file kind, permissions and extent before use.
#[test]
fn refuse_a_non_mapping_and_bad_permissions() {
    use std::fs::{File, Permissions};
    use std::os::fd::OwnedFd;
    use std::os::unix::fs::PermissionsExt;

    let (read, _write) = io::pipe().unwrap();
    let file = File::from(OwnedFd::from(read));
    assert!(Mapping::open(&file).is_err());
    let (map, file) = Mapping::create().unwrap();
    drop(map);
    file.set_permissions(Permissions::from_mode(0o644)).unwrap();
    assert!(Mapping::open(&file).is_err());
    file.set_permissions(Permissions::from_mode(0o600)).unwrap();
    #[cfg(target_os = "linux")]
    assert!(file.set_len(1).is_err());
    #[cfg(target_os = "macos")]
    {
        file.set_len(1).unwrap();
        assert!(Mapping::open(&file).is_err());
    }
}

// #3548.4. Observe the actual descriptor between the two sides of
// the model. poll with a zero timeout never sleeps.
#[test]
fn a_commit_wakes_once_and_a_stale_hint_does_not_count_as_input() {
    use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
    let (mut a, mut b) = pair();
    let mut out = [0; BLOCK];
    for _ in 0..2 * SLOTS {
        let fd = b.arm().unwrap().unwrap();
        let mut fds = [PollFd::new(fd, PollFlags::POLLIN)];
        assert_eq!(poll(&mut fds, PollTimeout::ZERO).unwrap(), 0);
        assert!(a.send(&[9], false).unwrap());
        assert_eq!(poll(&mut fds, PollTimeout::ZERO).unwrap(), 1);
        assert!(b.arm().unwrap().is_none());
        assert_eq!(b.receive(&mut out).unwrap().unwrap(), [9]);
        assert!(b.arm().unwrap().is_some());
        assert!(a.send(&[8], false).unwrap());
        assert_eq!(b.receive(&mut out).unwrap().unwrap(), [8]);
        assert!(b.receive(&mut out).unwrap().is_none());
    }
}

// #3548.2,4. The reader never writes a reply. Releasing one block
// before or after the writer arms must let it resume without a timer.
#[test]
fn release_before_or_after_arming_unblocks_a_one_way_writer() {
    use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
    for control in [false, true] {
        for release_first in [false, true] {
            let (mut writer, mut reader) = pair();
            let mut out = [0; BLOCK];
            let capacity = if control { SLOTS } else { SLOTS - 1 };
            for n in 0..capacity {
                assert!(writer.send(&[n as u8], control).unwrap());
            }
            assert!(!writer.send(b"held", control).unwrap());
            if release_first {
                reader.receive(&mut out).unwrap().unwrap();
                assert!(writer.arm_for_space(control).unwrap().is_none());
            } else {
                let fd = writer.arm_for_space(control).unwrap().unwrap();
                let mut fds = [PollFd::new(fd, PollFlags::POLLIN)];
                assert_eq!(poll(&mut fds, PollTimeout::ZERO).unwrap(), 0);
                reader.receive(&mut out).unwrap().unwrap();
                assert_eq!(poll(&mut fds, PollTimeout::ZERO).unwrap(), 1);
                assert!(writer.arm_for_space(control).unwrap().is_none());
            }
            assert!(writer.receive(&mut out).unwrap().is_none());
            assert!(writer.send(b"held", control).unwrap());
            for n in 1..capacity {
                assert_eq!(reader.receive(&mut out).unwrap().unwrap(), [n as u8]);
            }
            assert_eq!(reader.receive(&mut out).unwrap().unwrap(), b"held");
            assert!(reader.arm().unwrap().is_some());
        }
    }
}

#[test]
fn a_space_wait_checks_ack_bounds_and_still_wakes_for_data() {
    use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
    let (mut a, mut b) = pair();
    for _ in 0..SLOTS {
        assert!(a.send(&[1], true).unwrap());
    }
    let fd = a.arm_for_space(false).unwrap().unwrap();
    let mut fds = [PollFd::new(fd, PollFlags::POLLIN)];
    assert!(b.send(&[2], true).unwrap());
    assert_eq!(poll(&mut fds, PollTimeout::ZERO).unwrap(), 1);
    assert!(a.arm_for_space(false).unwrap().is_none());
    assert_eq!(a.receive(&mut [0; BLOCK]).unwrap().unwrap(), [2]);
    b.receive(&mut [0; BLOCK]).unwrap().unwrap();
    // Only control fits so far.
    assert!(a.arm_for_space(false).unwrap().is_some());
    assert!(a.arm_for_space(true).unwrap().is_none());
    b.incoming().consumed.store(0, SeqCst);
    assert!(a.arm_for_space(true).is_err());
    b.incoming().consumed.store(u64::MAX, SeqCst);
    assert!(a.arm_for_space(true).is_err());
}

// #3548.4. A wake for the first release can leave only the control
// slot free. Draining that hint and rearming must not lose the second.
#[test]
fn a_bulk_writer_can_rearm_while_only_control_fits() {
    use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
    let (mut writer, mut reader) = pair();
    for _ in 0..SLOTS {
        assert!(writer.send(&[1], true).unwrap());
    }
    let mut out = [0; BLOCK];
    for released in 1..=2 {
        let fd = writer.arm_for_space(false).unwrap().unwrap();
        let mut fds = [PollFd::new(fd, PollFlags::POLLIN)];
        assert_eq!(poll(&mut fds, PollTimeout::ZERO).unwrap(), 0);
        reader.receive(&mut out).unwrap().unwrap();
        assert_eq!(poll(&mut fds, PollTimeout::ZERO).unwrap(), 1);
        assert_eq!(writer.send(b"bulk", false).unwrap(), released == 2);
    }
    // A data-only waiter must stay armed across a release.
    let fd = writer.arm().unwrap().unwrap();
    let mut fds = [PollFd::new(fd, PollFlags::POLLIN)];
    reader.receive(&mut out).unwrap().unwrap();
    assert_eq!(poll(&mut fds, PollTimeout::ZERO).unwrap(), 0);
    assert!(reader.send(b"reply", false).unwrap());
    assert_eq!(poll(&mut fds, PollTimeout::ZERO).unwrap(), 1);
}
