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
    /// Fix image credit in whole blocks (2–4). Default sizes it from setup RTT.
    #[arg(long, value_parser=clap::value_parser!(u32).range(2..=4), conflicts_with="block_us")]
    pub image_window: Option<u32>,
    /// Target transmission time per 16 KiB block for automatic credit, in µs.
    #[arg(long, default_value_t=125, value_parser=clap::value_parser!(u32).range(1..))]
    pub block_us: u32,
    /// Suppress every Nth application echo at the listener. Zero disables loss.
    #[arg(long, default_value_t = 0)]
    pub loss_every: u32,
    /// Override the 2 ms loopback or 5 ms network deadline.
    #[arg(long,value_parser=clap::value_parser!(u32).range(1..))]
    pub deadline_ms: Option<u32>,
    /// Compare credit-first, echo-first and plain with one isolated order at a time.
    #[arg(long, conflicts_with_all = ["carrier", "load", "loss_every", "outstanding", "image_window", "block_us"])]
    pub probe: bool,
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
    #[value(skip)]
    EchoFirst,
}

impl Options {
    pub fn deadline(&self, addr: SocketAddr) -> Duration {
        MS * self
            .deadline_ms
            .unwrap_or(if addr.ip().is_loopback() { 2 } else { 5 })
    }

    pub fn order_window(&self) -> u32 {
        if self.probe { 1 } else { self.outstanding }
    }

    pub fn conditions(&self) -> impl Iterator<Item = (Carrier, Load)> {
        [Carrier::Session, Carrier::EchoFirst, Carrier::Plain]
            .into_iter()
            .filter(|&carrier| self.probe || carrier != Carrier::EchoFirst)
            .filter(|&carrier| self.carrier.is_none_or(|c| c == carrier))
            .flat_map(|carrier| {
                [Load::Orders, Load::Deltas, Load::Images, Load::Held]
                    .into_iter()
                    .filter(|&load| !self.probe || load == Load::Orders)
                    .filter(|&load| self.load.is_none_or(|l| l == load))
                    .map(move |load| (carrier, load))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_window_settings_stay_within_the_bulk_budget() {
        let Role::Loop(opts) = Cli::try_parse_from(["trial", "loop"]).unwrap().role else {
            unreachable!()
        };
        assert_eq!(opts.block_us, 125);
        assert_eq!(opts.image_window, None);
        for n in 1..=5 {
            let parsed = Cli::try_parse_from(["trial", "loop", "--image-window", &n.to_string()]);
            assert_eq!(parsed.is_ok(), (2..=4).contains(&n));
        }
        assert!(Cli::try_parse_from(["trial", "loop", "--block-us", "0"]).is_err());
        assert!(
            Cli::try_parse_from(["trial", "loop", "--block-us", "100", "--image-window", "3"])
                .is_err()
        );
    }

    #[test]
    fn probe_is_separate_from_the_eight_normal_conditions() {
        for probe in [false, true] {
            let mut args = vec!["trial", "loop"];
            if probe {
                args.push("--probe");
            }
            let Role::Loop(opts) = Cli::try_parse_from(args).unwrap().role else {
                unreachable!()
            };
            if probe {
                assert_eq!(opts.order_window(), 1);
                assert_eq!(
                    opts.conditions().collect::<Vec<_>>(),
                    [
                        (Carrier::Session, Load::Orders),
                        (Carrier::EchoFirst, Load::Orders),
                        (Carrier::Plain, Load::Orders),
                    ]
                );
            } else {
                assert_eq!(opts.order_window(), 16);
                assert_eq!(opts.conditions().count(), 8);
            }
        }
        assert!(Cli::try_parse_from(["trial", "loop", "--probe", "--loss-every", "2"]).is_err());
    }
}
