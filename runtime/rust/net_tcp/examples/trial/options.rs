//! Manual trial roles and workload selection. Every condition uses one
//! connection. Both peers must select the same matrix in the same order.
use super::traffic::{Load, MS};
use clap::{Args, Parser, Subcommand, ValueEnum};
use std::net::SocketAddr;
use std::time::Duration;

#[derive(Parser)]
#[command(about = "Order round trips on one nonblocking TCP connection per condition")]
pub(super) struct Cli {
    #[command(subcommand)]
    pub role: Role,
}

#[derive(Subcommand)]
pub(super) enum Role {
    /// Run a caller and child listener on loopback, then measure recovery.
    Loop(Options),
    /// Answer orders on a trusted network.
    #[command(alias = "serve")]
    Listen {
        addr: SocketAddr,
        #[command(flatten)]
        options: Options,
    },
    /// Schedule orders and measure replies on the caller's clock.
    #[command(alias = "call")]
    Dial {
        addr: SocketAddr,
        #[command(flatten)]
        options: Options,
    },
    /// Measure the two loopback faults alone.
    Recovery,
    #[command(hide = true)]
    LoopPeer(Options),
    #[command(hide = true)]
    RecoveryPeer { addr: SocketAddr, start: u128 },
}

#[derive(Args, Clone, Debug)]
pub(super) struct Options {
    /// Seconds per condition, with one scheduled order each millisecond.
    #[arg(default_value_t=100,value_parser=clap::value_parser!(u32).range(2..=3600))]
    pub seconds: u32,
    /// Maximum scheduled orders awaiting answers, including queued sends.
    #[arg(long,default_value_t=16,value_parser=clap::value_parser!(u32).range(1..=1024))]
    pub outstanding: u32,
    /// Suppress every Nth application echo at the listener. Zero disables loss.
    #[arg(long, default_value_t = 0)]
    pub loss_every: u32,
    /// Override the 2 ms loopback or 5 ms network deadline.
    #[arg(long,value_parser=clap::value_parser!(u32).range(1..))]
    pub deadline_ms: Option<u32>,
    /// Limit the run to one carrier. The default exercises both.
    #[arg(long)]
    pub carrier: Option<Carrier>,
    /// Limit the run to one load. The default exercises all four.
    #[arg(long)]
    pub load: Option<Load>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(super) enum Carrier {
    Session,
    Plain,
}

impl Options {
    pub fn deadline(&self, addr: SocketAddr) -> Duration {
        MS * self
            .deadline_ms
            .unwrap_or(if addr.ip().is_loopback() { 2 } else { 5 })
    }

    pub fn conditions(&self) -> impl Iterator<Item = (Carrier, Load)> {
        [Carrier::Session, Carrier::Plain]
            .into_iter()
            .filter(|&carrier| self.carrier.is_none_or(|c| c == carrier))
            .flat_map(|carrier| {
                [Load::Orders, Load::Deltas, Load::Images, Load::Held]
                    .into_iter()
                    .filter(|&load| self.load.is_none_or(|l| l == load))
                    .map(move |load| (carrier, load))
            })
    }
}
