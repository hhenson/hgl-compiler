//! Start two listeners on ephemeral ports. The pipe barrier puts both
//! dials in the engine queues before either process takes its first turn.
use super::exchange::Exchange;
use hgl_engine::{
    Cx, Fault, Given, Next, NodeDesc, Out, Piece, Place, Run, RunConfig, Wiring, stored,
};
use hgl_io::{Completion, Inbox, Loop};
use hgl_net::{ProcessId, Time, session::Settings};
use hgl_net_tcp::peer::Peer;
use std::io::{self, BufRead, Write};
use std::net::{SocketAddr, TcpListener};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;

type Batch = Arc<Mutex<Vec<Completion>>>;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

stored! { struct Source {} }

impl Piece for Source {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "peer",
        at: Place {
            file: "pair",
            line: 1,
        },
    };
    const SINK: bool = true;
    type Consts = Box<(Inbox, Batch)>;
    type In = ();
    type Out = ();

    fn init(_: &Self::Consts) -> std::result::Result<Self, Fault> {
        Ok(Self {})
    }

    fn run(
        &mut self,
        c: &Self::Consts,
        (): (),
        _: &mut Out<'_, ()>,
        _: &mut Cx<'_>,
    ) -> std::result::Result<(), Fault> {
        *c.1.lock().unwrap() = c.0.take();
        Ok(())
    }
}

fn exchange(
    listener: TcpListener,
    address: SocketAddr,
    lower: bool,
    barrier: impl FnOnce() -> io::Result<()>,
) -> Result<String> {
    let mut wiring = Wiring::new();
    let inbox = Inbox::default();
    let batch = Batch::default();
    let source = wiring.node::<Source>(Box::new((inbox.clone(), batch.clone())), ());
    let given = Given::real_time();
    let bounds = RunConfig::default().bounds(&given)?;
    let mut run = Run::start_with(&Arc::new(wiring.plan()), bounds, given)?;
    let mut turns = Loop::new(&mut run, source.node(), inbox, Default::default())?;
    let settings = Settings::default();
    let local = if lower { 1 } else { 2 };
    let mut peer = Peer::new(
        ProcessId(local),
        ProcessId(3 - local),
        settings,
        listener,
        address,
    )?;
    let mut app = Exchange::new(lower);
    let epoch = Instant::now();
    // A retry fails this scenario, so its jitter is immaterial.
    peer.advance(&mut turns, Time::default(), 0, vec![], &mut app)?;
    barrier()?;
    let mut count = 0_u64;
    while !app.done {
        let wait = peer.deadline().unwrap().since(Time(epoch.elapsed()));
        if turns.turn_for(wait)? == Next::End {
            return Err("engine stopped before the close handshake".into());
        }
        let admitted = std::mem::take(&mut *batch.lock().unwrap());
        peer.advance(&mut turns, Time(epoch.elapsed()), 0, admitted, &mut app)?;
        count += 1;
    }
    eprintln!(
        "peer {local}, {:?}, {count} turns, {:?} elapsed, heartbeat {:?}, dead after {:?}, block {} bytes",
        turns.kind(),
        epoch.elapsed(),
        settings.link.send_after,
        settings.link.dead_after,
        settings.mux.block_bytes
    );
    drop(turns);
    run.end()?;
    Ok(app.winner.unwrap())
}

pub(super) fn main() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let local = listener.local_addr()?;
    if let Some(parent) = std::env::args().nth(1) {
        let winner = exchange(listener, parent.parse()?, false, || {
            println!("{local}");
            io::stdout().flush()?;
            let mut line = String::new();
            io::stdin().read_line(&mut line)?;
            if line.trim() != "go" {
                return Err(io::Error::other("parent stopped"));
            }
            Ok(())
        })?;
        println!("{winner}");
        return Ok(());
    }
    let mut child = Command::new(std::env::current_exe()?)
        .arg(local.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut lines = io::BufReader::new(child.stdout.take().unwrap()).lines();
    let result = (|| -> Result<String> {
        let address = lines.next().ok_or("child stopped before dial")??.parse()?;
        exchange(listener, address, true, || {
            writeln!(child.stdin.take().unwrap(), "go")
        })
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    let winner = result?;
    assert!(status.success(), "{status}");
    assert_eq!(lines.next().ok_or("no child session")??, winner);
    println!(
        "Both dials agreed on {winner}. Each side verified 4 MiB and 16 interleaved small transfers."
    );
    Ok(())
}
