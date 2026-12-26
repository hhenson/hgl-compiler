//! #3548.4. Enumerate the SeqCst order of publication, exchange, arm
//! and recheck, with the two socket operations and the wait separate.
//! Two blocks allow an old hint to race the next arm. A crash closes
//! the socket at any writer step, including between exchange and wake.
#![cfg(any(target_os = "linux", target_os = "macos"))]

#[derive(Clone, Copy, Default, PartialEq)]
enum Reader {
    #[default]
    Look,
    Drain,
    Arm,
    Check,
    Clear,
    Wait,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Writer {
    #[default]
    Commit,
    Exchange,
    Notify,
    Gone,
}

#[derive(Clone, Copy, Default)]
struct State {
    reader: Reader,
    writer: Writer,
    armed: bool,
    hints: u8,
    committed: u8,
    read: u8,
}

#[derive(Clone, Copy, PartialEq)]
enum Variant {
    Normal,
    SkipCheck,
    SkipNotify,
}

impl State {
    fn write(&mut self, variant: Variant) {
        self.writer = match self.writer {
            Writer::Commit => {
                self.committed += 1;
                Writer::Exchange
            }
            Writer::Exchange => {
                if std::mem::take(&mut self.armed) {
                    Writer::Notify
                } else {
                    Writer::Commit
                }
            }
            Writer::Notify => {
                if variant != Variant::SkipNotify {
                    self.hints += 1;
                }
                Writer::Commit
            }
            Writer::Gone => unreachable!(),
        };
    }

    fn read(&mut self, variant: Variant) {
        self.reader = match self.reader {
            Reader::Look if self.read < self.committed => {
                self.read += 1;
                Reader::Look
            }
            Reader::Look => Reader::Drain,
            Reader::Drain => {
                self.hints = 0;
                Reader::Arm
            }
            Reader::Arm => {
                self.armed = true;
                Reader::Check
            }
            Reader::Check if variant != Variant::SkipCheck => {
                if self.read < self.committed {
                    Reader::Clear
                } else {
                    Reader::Wait
                }
            }
            Reader::Check => Reader::Wait,
            Reader::Clear => {
                self.armed = false;
                Reader::Look
            }
            Reader::Wait => Reader::Look,
        };
    }
}

#[derive(Default, Debug)]
struct Counts {
    completed: usize,
    stuck: usize,
    depth: usize,
}

fn visit(state: State, variant: Variant, depth: usize, counts: &mut Counts) {
    counts.depth = counts.depth.max(depth);
    assert!(depth <= 32);
    assert!(state.read <= state.committed);
    let closed = state.writer == Writer::Gone;
    if state.read == 2 || (closed && state.read == state.committed) {
        counts.completed += 1;
        return;
    }
    let done = state.committed == 2 && state.writer == Writer::Commit;
    if !closed && !done {
        let mut next = state;
        next.write(variant);
        visit(next, variant, depth + 1, counts);
        visit(
            State {
                writer: Writer::Gone,
                ..state
            },
            variant,
            depth + 1,
            counts,
        );
    }
    if state.reader != Reader::Wait || state.hints != 0 || closed {
        let mut next = state;
        next.read(variant);
        visit(next, variant, depth + 1, counts);
    } else if done {
        counts.stuck += 1;
    }
}

fn explore(variant: Variant) -> Counts {
    let mut counts = Counts::default();
    for hints in 0..=1 {
        visit(
            State {
                hints,
                ..State::default()
            },
            variant,
            0,
            &mut counts,
        );
    }
    counts
}

#[test]
fn all_orders_of_two_commits_arming_drain_wait_and_death() {
    let counts = explore(Variant::Normal);
    println!("{counts:?}");
    assert_eq!(counts.stuck, 0);
    for mutant in [Variant::SkipCheck, Variant::SkipNotify] {
        assert!(explore(mutant).stuck > 0);
    }
}
