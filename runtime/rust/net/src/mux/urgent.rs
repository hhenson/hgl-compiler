//! Admission for periodic, credited one-block messages (#3530.3,
//! hgl_std#134 review 14225). The source holds them in due order until it
//! has a slot. This budget is independent of channel credit and byte rate.
//! If the carrier cannot bound turnover it cannot promise a last-byte time.

use crate::Error;
use std::time::Duration;

/// Prearranged capacity for one group of periodic senders. A slot is
/// occupied until the owner can submit the next block on it.
#[derive(Clone, Copy, Debug)]
pub struct UrgentSlots {
    /// Dedicated slots. One shared slot by default.
    pub count: u32,
    /// Upper bound on a full queue drain at the guaranteed byte rate.
    pub drain: Duration,
    /// Additional scheduling, encoding, submission and receipt delay (J).
    pub extra: Duration,
}

impl Default for UrgentSlots {
    fn default() -> Self {
        // hgl_std#134: 84 KiB at 4 KiB/ms, no extra delay in the model.
        Self {
            count: 1,
            drain: Duration::from_millis(21),
            extra: Duration::ZERO,
        }
    }
}

impl UrgentSlots {
    /// Admit one burst of credited senders per period, no older backlog.
    /// Return the bound from scheduled arrival to the last byte. Even if
    /// all slots are busy at arrival, each group of count senders starts
    /// within one more turnover. The final block can face a full drain.
    /// Reserve these slots for the oldest waiting messages. Recheck
    /// separately that the byte load fits and that credit returns in time.
    ///
    /// # Errors
    /// Empty or overflowing budget, or reuse too slow for the offered load.
    pub fn admit(self, senders: u32, period: Duration) -> Result<Duration, Error> {
        let bad = Error::Malformed("urgent slot budget");
        if senders == 0 || self.count == 0 || self.drain.is_zero() {
            return Err(bad);
        }
        let wait = self
            .drain
            .checked_add(self.extra)
            .and_then(|t| t.checked_mul(senders.div_ceil(self.count)))
            .ok_or_else(|| bad.clone())?;
        if wait > period {
            return Err(Error::Unexpected("urgent slot overcommit"));
        }
        wait.checked_add(self.drain).ok_or(bad)
    }
}
