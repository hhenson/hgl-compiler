//! Manual real-socket integration program (#3578). Run with
//! `cargo run -p hgl_io --example loopback`. No test harness runs this.

use std::io;
use std::net::{Shutdown, TcpListener};
use std::sync::{Arc, Mutex};

use hgl_engine::{
    Cx, Fault, Given, Next, NodeDesc, Out, Piece, Place, Run, RunConfig, Wiring, stored,
};
use hgl_io::{Completion, Done, Inbox, Kind, Loop, Op, Settings};

type Seen = Arc<Mutex<Vec<Completion>>>;

stored! { struct Source {} }

impl Piece for Source {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "tcp",
        at: Place {
            file: "loopback",
            line: 1,
        },
    };
    const SINK: bool = true;
    type Consts = Box<(Inbox, Seen)>;
    type In = ();
    type Out = ();

    fn init(_: &Self::Consts) -> Result<Self, Fault> {
        Ok(Self {})
    }

    fn run(
        &mut self,
        c: &Self::Consts,
        (): (),
        _: &mut Out<'_, ()>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let batch = c.0.take();
        assert_eq!(batch.len(), 1);
        c.1.lock().unwrap().extend(batch);
        Ok(())
    }
}

/// CRUN-5, CSVC-1: only the graph's walk can put a result in `seen`.
fn next(turns: &mut Loop<'_>, seen: &Seen) -> io::Result<Completion> {
    loop {
        match turns.turn()? {
            Next::Cycle(_) => {
                let c = seen.lock().unwrap().pop().unwrap();
                assert!(c.cleanup_error.is_none());
                return Ok(c);
            }
            Next::Wait(_) => (),
            _ => return Err(io::Error::other("run ended before EOF and closes")),
        }
    }
}

fn trial(kind: Kind) -> Result<(), Box<dyn std::error::Error>> {
    let mut wiring = Wiring::new();
    let seen = Seen::default();
    let inbox = Inbox::default();
    let source = wiring.node::<Source>(Box::new((inbox.clone(), seen.clone())), ());
    // CRUN-5: exercise the backend's wall timer with no socket traffic.
    // Check the evaluation timestamp, never how long the host took.
    let timer = wiring.replay(vec![(10_000, 1_i64)]);
    wiring.result(timer);
    let given = Given::real_time();
    let bounds = RunConfig::default().bounds(&given)?;
    let wake = bounds.start + 10_000;
    let mut run = Run::start_with(&Arc::new(wiring.plan()), bounds, given)?;
    let settings = Settings {
        kind,
        batch: 1.try_into()?,
        ..Settings::default()
    };
    let mut turns = Loop::new(&mut run, source.node(), inbox, settings)?;
    if let Some(reason) = turns.fallback() {
        println!("fallback from {kind:?} to {:?} ({reason})", turns.kind());
    }
    loop {
        match turns.turn()? {
            Next::Wait(_) => continue,
            Next::Cycle(at) => {
                assert_eq!(at, wake);
                break;
            }
            unexpected => panic!("{unexpected:?}"),
        }
    }
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    turns.submit(1, Op::Accept(listener))?;
    turns.submit(2, Op::Connect(addr))?;
    let mut server = None;
    let mut client = None;
    for _ in 0..2 {
        let c = next(&mut turns, &seen)?;
        match (c.tag, c.done) {
            (1, Done::Accepted(listener, result)) => {
                server = Some(result?);
                // Leave an accept outstanding at stop to exercise teardown.
                turns.submit(9, Op::Accept(listener))?;
            }
            (2, Done::Connected(result)) => client = Some(result?),
            unexpected => panic!("{unexpected:?}"),
        }
    }
    let client = client.unwrap();
    let server = server.unwrap();
    // Services A2: peer EOF ends reading only. Keep a write and a read
    // in flight together and send the rest even after observing EOF.
    client.shutdown(Shutdown::Write)?;
    let output: Vec<u8> = (0..=255).cycle().take(65536).collect();
    let input = vec![0; 2048];
    let from = output.as_ptr();
    let to = input.as_ptr();
    // A positive SO_LINGER would let a close block the graph. Confirm
    // admission clears it on the shared socket, without a timing assertion.
    let check = server.try_clone()?;
    let socket = socket2::SockRef::from(&check);
    socket.set_linger(Some(std::time::Duration::from_secs(30)))?;
    turns.submit(4, Op::Send(server, output, 0..65536))?;
    assert_eq!(socket.linger()?, None);
    turns.submit(3, Op::Receive(check, vec![0; 8]))?;
    turns.submit(5, Op::Receive(client, input))?;
    let (mut sent, mut received, mut closed) = (0, 0, 0);
    let mut eof = false;
    while closed != 2 || !eof {
        let c = next(&mut turns, &seen)?;
        match (c.tag, c.done) {
            (3, Done::Received(_, _, n)) => {
                assert_eq!(n?, 0);
                eof = true;
            }
            (4, Done::Sent(stream, buf, n)) => {
                assert_eq!(from, buf.as_ptr());
                let n = n?;
                assert!(n > 0);
                sent += n;
                if sent == buf.len() {
                    turns.submit(6, Op::Close(stream))?;
                } else {
                    turns.submit(4, Op::Send(stream, buf, sent..65536))?;
                }
            }
            (5, Done::Received(stream, buf, n)) => {
                assert_eq!(to, buf.as_ptr());
                let n = n?;
                if n == 0 {
                    assert_eq!(received, 65536);
                    turns.submit(7, Op::Close(stream))?;
                } else {
                    for byte in &buf[..n] {
                        assert_eq!(*byte, received as u8);
                        received += 1;
                    }
                    turns.submit(5, Op::Receive(stream, buf))?;
                }
            }
            (6 | 7, Done::Closed) => closed += 1,
            unexpected => panic!("{unexpected:?}"),
        }
    }
    assert_eq!(sent, received);
    let actual = turns.kind();
    drop(turns);
    run.end()?;
    println!(
        "requested {kind:?}, selected {actual:?}, batch 1, {sent} bytes verified, buffers reused, peer EOF, {closed} closes"
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    trial(Kind::Uring)?;
    trial(Kind::Readiness)
}
