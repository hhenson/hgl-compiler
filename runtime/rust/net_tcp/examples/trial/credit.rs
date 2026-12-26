//! Set one credit window before the matrix so both carriers see the same
//! link estimate. This setup connection closes before the first condition.
use super::{Options, TcpStream, exchange, io};
use crate::traffic::HOLD;
use hgl_net_tcp::{BLOCK, CONTROL, QUEUE};
use std::time::Instant;

// hgl_std#134 §4. Leave one urgent block and 4 KiB of control untouched.
const MAX_BLOCKS: usize = (QUEUE - BLOCK - CONTROL) / BLOCK;

#[derive(Clone, Copy)]
pub(super) struct Credit {
    pub blocks: usize,
    pub rtt_us: Option<u64>,
}

fn automatic(rtt_us: u64, block_us: u32) -> usize {
    // One block is being sent while credit for the earlier ones returns.
    rtt_us
        .div_ceil(u64::from(block_us))
        .saturating_add(1)
        .clamp(HOLD as u64, MAX_BLOCKS as u64) as usize
}

pub(super) fn setup(
    mut stream: TcpStream,
    caller: bool,
    config: &Options,
    deadline_ms: u32,
) -> io::Result<Credit> {
    stream.set_nodelay(true)?;
    let settings = [
        config.seconds,
        config.order_window(),
        config.loss_every,
        deadline_ms,
        config.carrier.map_or(0, |c| c as u32 + 1),
        config.load.map_or(0, |l| l as u32 + 1),
        u32::from(config.probe),
        config.image_window.unwrap_or(0),
        config.block_us,
    ];
    let mut record = settings.map(u32::to_be_bytes);
    let mut other = record;
    exchange(&mut stream, record.as_flattened_mut(), true)?;
    exchange(&mut stream, other.as_flattened_mut(), false)?;
    if record != other {
        return Err(io::Error::other("trial conditions disagree"));
    }
    if config.image_window.is_some() || !config.conditions().any(|(_, load)| load.bulk()) {
        return Ok(Credit {
            blocks: config.image_window.map_or(HOLD, |n| n as usize),
            rtt_us: None,
        });
    }
    let mut samples = [0_u64; 9];
    for (i, sample) in samples.iter_mut().enumerate() {
        let mut echo = [i as u8; 32];
        if caller {
            let at = Instant::now();
            exchange(&mut stream, &mut echo, true)?;
            exchange(&mut stream, &mut echo, false)?;
            *sample = at.elapsed().as_nanos().div_ceil(1000) as u64;
        } else {
            exchange(&mut stream, &mut echo, false)?;
            exchange(&mut stream, &mut echo, true)?;
        }
        if echo != [i as u8; 32] {
            return Err(io::Error::other("invalid RTT echo"));
        }
    }
    samples.sort_unstable();
    // Only the dialer's clock supplies the RTT. The listener computes the
    // same bounded window locally and never sizes storage from a peer length.
    let mut median = samples[samples.len() / 2].to_be_bytes();
    exchange(&mut stream, &mut median, caller)?;
    let rtt_us = u64::from_be_bytes(median);
    Ok(Credit {
        blocks: automatic(rtt_us, config.block_us),
        rtt_us: Some(rtt_us),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credit_covers_a_block_and_a_round_trip_within_the_bulk_budget() {
        assert_eq!(automatic(0, 125), 2);
        assert_eq!(automatic(125, 125), 2);
        assert_eq!(automatic(126, 125), 3);
        assert_eq!(automatic(250, 125), 3);
        assert_eq!(automatic(251, 125), 4);
        assert_eq!(automatic(440, 125), 4);
        assert_eq!(automatic(440, 220), 3);
        assert_eq!(automatic(440, 440), 2);
        assert_eq!(automatic(u64::MAX, 1), 4);
        // hgl_std#134 §4, first byte after admission at 4 KiB/ms.
        assert_eq!(hgl_net_tcp::SOCKET_LIMIT + BLOCK + CONTROL, 68 * 1024);
        assert_eq!(
            (hgl_net_tcp::SOCKET_LIMIT + BLOCK + CONTROL).div_ceil(4096),
            17
        );
    }
}
