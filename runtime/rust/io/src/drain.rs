//! Shutdown of an io_uring queue, separate so a script can force overflow,
//! interrupted enters and a partially submitted tail without a live kernel.

use std::io;

/// Flush completions without starting work after cancellation. The number
/// left in the SQ identifies loans the kernel never took.
pub(super) trait Drain {
    fn unsent(&mut self) -> usize;
    fn discard_completions(&mut self) -> bool;
    fn overflow(&mut self) -> bool;
    fn get_events(&mut self, submit: u32) -> io::Result<()>;

    fn drain_cancelled(&mut self) -> usize {
        let unsent = self.unsent();
        self.discard_completions();
        while self.overflow() {
            let result = self.get_events(0);
            // Even a failed enter can have moved entries into the CQ.
            let progressed = self.discard_completions();
            if !progressed && !result.is_err_and(|e| e.kind() == io::ErrorKind::Interrupted) {
                break;
            }
        }
        unsent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Queue {
        visible: usize,
        overflow: usize,
        closed: usize,
    }

    impl Drain for Queue {
        fn unsent(&mut self) -> usize {
            2
        }
        fn discard_completions(&mut self) -> bool {
            let count = std::mem::take(&mut self.visible);
            self.closed += count;
            count > 0
        }
        fn overflow(&mut self) -> bool {
            self.overflow != 0
        }
        fn get_events(&mut self, submit: u32) -> io::Result<()> {
            assert_eq!(submit, 0);
            assert_eq!(self.visible, 0);
            self.overflow -= 1;
            if self.overflow == 3 {
                return Err(io::ErrorKind::Interrupted.into());
            }
            self.visible += 1;
            if self.overflow == 1 {
                return Err(io::Error::other("partial flush"));
            }
            Ok(())
        }
    }

    #[test]
    fn overflow_with_an_unsent_tail_reaps_even_after_errors() {
        let mut queue = Queue {
            visible: 1,
            overflow: 4,
            closed: 0,
        };
        assert_eq!(queue.drain_cancelled(), 2);
        assert_eq!(queue.closed, 4);
    }
}
