//! Virtual time and complete discovery messages only (hgl-compiler#3534).
use hgl_net::locator::{Action, Client, Fence, Locator, Notice, Owner, Peer, Settings, Traffic};
use hgl_net::{ProcessId, SessionId, Time};
use std::time::Duration;

fn at(ms: u64) -> Time {
    Time(Duration::from_millis(ms))
}
const A: usize = 0;
const B: usize = 1;
const NAME: &str = "shop";

fn process(i: usize) -> ProcessId {
    ProcessId(i as u128 + 1)
}
fn peer(i: usize) -> Peer {
    Peer {
        process: process(i),
        session: SessionId(i as u64 + 1),
    }
}
fn settings() -> Settings {
    Settings {
        collect: Duration::ZERO,
        ..Settings::default()
    }
}

struct World {
    locator: Locator,
    clients: [Client; 3],
    now: Time,
}

impl World {
    fn new(s: Settings) -> Self {
        let mut locator = Locator::new(at(0), 1, s).unwrap();
        let clients = std::array::from_fn(|i| {
            locator.connect(at(0), peer(i)).unwrap();
            let mut c = Client::new(process(i), s).unwrap();
            c.connect(at(0), peer(i).session, Duration::ZERO).unwrap();
            c
        });
        Self {
            locator,
            clients,
            now: at(0),
        }
    }

    fn tick(&mut self, ms: u64) {
        self.now = at(ms);
        self.locator.tick(self.now).unwrap();
        for c in &mut self.clients {
            c.tick(self.now);
        }
    }

    fn request(&mut self, i: usize) -> Vec<u8> {
        let Some(Traffic::Send(_, bytes)) = self.clients[i].poll(self.now) else {
            panic!("expected request")
        };
        bytes
    }

    fn deliver(&mut self, i: usize) {
        let bytes = self.request(i);
        self.locator
            .receive(self.now, peer(i), &bytes, |_, _| true)
            .unwrap();
    }

    fn response(&mut self, i: usize) -> Vec<u8> {
        let Some(Action::Session(Traffic::Send(to, bytes))) = self.locator.poll(self.now).unwrap()
        else {
            panic!("expected reply")
        };
        assert_eq!(to, peer(i));
        bytes
    }

    fn notice(&mut self, i: usize) -> Option<Notice> {
        let bytes = self.response(i);
        self.clients[i].receive(self.now, peer(i), &bytes).unwrap()
    }

    fn challenge(&mut self) -> (Owner, Vec<u8>) {
        let Some(Action::Challenge(owner, bytes)) = self.locator.poll(self.now).unwrap() else {
            panic!("expected a direct check")
        };
        (owner, bytes)
    }

    fn claim(&mut self, i: usize) {
        self.clients[i].register(self.now, NAME, "host:42").unwrap();
        self.deliver(i);
    }

    fn grant_a(&mut self) -> Owner {
        self.claim(A);
        let owner = self.locator.owner(NAME).unwrap().clone();
        assert_eq!(
            self.notice(A),
            Some(Notice::Granted(NAME.into(), owner.grant))
        );
        self.deliver(A);
        owner
    }
}

// #3534.1,2,6. A fresh process at the same address cannot answer for A.
#[test]
fn only_a_timely_graph_answer_keeps_the_name() {
    for ms in [999, 1000, 1100] {
        let mut w = World::new(settings());
        let first = w.grant_a();
        w.claim(B);
        let (target, check) = w.challenge();
        assert_eq!(target, first);
        assert!(w.clients[B].answer(at(0), &check).is_err());
        let reply = w.clients[A].answer(at(0), &check).unwrap();
        assert!(w.locator.answer(at(0), process(B), &reply).is_err());
        w.tick(ms);
        let result = w.locator.answer(w.now, process(A), &reply);
        if ms < 1000 {
            result.unwrap();
            assert_eq!(w.locator.owner(NAME), Some(&first));
            assert_eq!(w.notice(B), Some(Notice::Rejected(NAME.into(), first)));
        } else {
            assert!(result.is_err());
            let next = w.locator.owner(NAME).unwrap().clone();
            assert!(next.grant > first.grant);
            assert_eq!(next.process, process(B));
            assert_eq!(
                w.notice(A),
                Some(Notice::Retired(NAME.into(), next.clone()))
            );
            assert_eq!(w.notice(B), Some(Notice::Granted(NAME.into(), next.grant)));
            let mut receiver = Fence::default();
            assert!(receiver.accept(next.process, next.grant));
            assert!(!receiver.accept(first.process, first.grant));
            assert!(!receiver.accept(first.process, next.grant));
        }
    }
}
