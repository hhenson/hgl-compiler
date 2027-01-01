//! Temporary measurement for #5216, removed before Ready: samples of the
//! analyser's stack and counts of named calls, written where `HGL_PROBE` says.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_millis(40);

struct Samples {
    path: Option<String>,
    start: Instant,
    last: Instant,
    dumped: Instant,
    busy: bool,
    inclusive: HashMap<String, Duration>,
    pairs: HashMap<(String, String), Duration>,
    counts: HashMap<&'static str, (usize, Duration)>,
}

impl Samples {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            path: std::env::var("HGL_PROBE").ok(),
            start: now,
            last: now,
            dumped: now,
            busy: false,
            inclusive: HashMap::new(),
            pairs: HashMap::new(),
            counts: HashMap::new(),
        }
    }

    fn sample(&mut self) {
        let spent = self.last.elapsed();
        let trace = std::backtrace::Backtrace::force_capture().to_string();
        let names: Vec<String> = trace
            .lines()
            .filter_map(|line| {
                let (number, name) = line.trim().split_once(": ")?;
                number.parse::<usize>().ok()?;
                let name = name.rsplit_once("::h").map_or(name, |(name, _)| name);
                (name.contains("hgl_") && !name.contains("probe")).then(|| name.to_owned())
            })
            .collect();
        let mut seen = std::collections::HashSet::new();
        for (index, name) in names.iter().enumerate() {
            if seen.insert(name.clone()) {
                *self.inclusive.entry(name.clone()).or_default() += spent;
                if let Some(caller) = names.get(index + 1) {
                    *self
                        .pairs
                        .entry((name.clone(), caller.clone()))
                        .or_default() += spent;
                }
            }
        }
        if self.dumped.elapsed() > Duration::from_secs(2) {
            self.dump();
        }
        self.last = Instant::now();
    }

    fn dump(&mut self) {
        let Some(path) = &self.path else { return };
        if self.inclusive.is_empty() {
            return;
        }
        let mut text = format!("wall {:?}\n", self.start.elapsed());
        let mut counts: Vec<_> = self.counts.iter().collect();
        counts.sort();
        for (name, (count, spent)) in counts {
            let _ = writeln!(text, "count {name}: {count}, {spent:?}");
        }
        let mut all: Vec<_> = self.inclusive.iter().collect();
        all.sort_by(|a, b| b.1.cmp(a.1));
        for (name, spent) in all.into_iter().take(130) {
            let _ = writeln!(text, "{:>7} ms {name}", spent.as_millis());
        }
        let mut pairs: Vec<_> = self.pairs.iter().collect();
        pairs.sort_by(|a, b| b.1.cmp(a.1));
        let wanted = [
            "constant::",
            "private_program",
            "part_equalities",
            "constants::",
            "read_publication",
            "clone",
            "reading_context",
            "in_context",
        ];
        for ((name, caller), spent) in pairs
            .into_iter()
            .filter(|((name, _), _)| wanted.iter().any(|part| name.contains(part)))
            .take(70)
        {
            let _ = writeln!(text, "{:>7} ms {name} <- {caller}", spent.as_millis());
        }
        let thread = format!("{:?}", std::thread::current().id());
        let _ = std::fs::write(format!("{path}.{thread}"), text);
        self.dumped = Instant::now();
    }
}

impl Drop for Samples {
    fn drop(&mut self) {
        self.dump();
    }
}

thread_local! {
    static SAMPLES: RefCell<Samples> = RefCell::new(Samples::new());
}

/// Takes a sample where the last one is old enough.
pub fn tick() {
    let _ = SAMPLES.try_with(|samples| {
        let Ok(mut samples) = samples.try_borrow_mut() else {
            return;
        };
        if samples.path.is_some() && !samples.busy && samples.last.elapsed() > EVERY {
            samples.busy = true;
            samples.sample();
            samples.busy = false;
        }
    });
}

/// Counts one call of `name`.
pub fn count(name: &'static str) {
    spent(name, Duration::ZERO);
}

fn spent(name: &'static str, time: Duration) {
    let _ = SAMPLES.try_with(|samples| {
        if let Ok(mut samples) = samples.try_borrow_mut() {
            let found = samples.counts.entry(name).or_default();
            found.0 += 1;
            found.1 += time;
        }
    });
}

/// Counts a call of `name` and the time in it, those inside it too.
pub fn timed<R>(name: &'static str, call: impl FnOnce() -> R) -> R {
    tick();
    let start = Instant::now();
    let result = call();
    spent(name, start.elapsed());
    tick();
    result
}
