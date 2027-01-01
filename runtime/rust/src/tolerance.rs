//! The tolerance of a comparison of traces (TST-4, NUM-4). A test holds each
//! number that a run published to the one expected through it, at any depth
//! ([`Value::close`](crate::types::Value::close)). It keeps the first pair that is
//! too far apart, for the message.

use hgl_value_rules::compare::{InvalidTolerance, eq_f64, eq_i64};

use crate::types::Value;

/// The options `abs` and `rel` of one comparison, and what it found. The default is
/// the exact comparison.
#[derive(Clone, Debug, Default)]
pub struct Tolerance {
    abs: f64,
    rel: f64,
    apart: Option<(String, String)>,
}

impl Tolerance {
    /// The options as they are given. A bad one admits no number.
    pub fn new(abs: f64, rel: f64) -> Self {
        Self {
            abs,
            rel,
            apart: None,
        }
    }

    /// NUM-4. Whether each option is finite and not negative.
    pub fn check(&self) -> Result<(), InvalidTolerance> {
        eq_f64(0.0, 0.0, self.abs, self.rel).map(drop)
    }

    /// Whether two integers are close (NUM-4).
    pub fn i64(&mut self, seen: i64, expected: i64) -> bool {
        let near = eq_i64(seen, expected, self.abs, self.rel);
        self.kept(near, &seen, &expected)
    }

    /// The same of two floats (NUM-5).
    pub fn f64(&mut self, seen: f64, expected: f64) -> bool {
        let near = eq_f64(seen, expected, self.abs, self.rel);
        self.kept(near, &seen, &expected)
    }

    fn kept<T: Value>(
        &mut self,
        near: Result<bool, InvalidTolerance>,
        seen: &T,
        expected: &T,
    ) -> bool {
        let near = near.unwrap_or(false);
        if !near {
            self.apart = Some((seen.text(), expected.text()));
        }
        near
    }

    /// Takes the numbers, the one published and then the one expected, that made the
    /// last comparison fail. `None` where something else differed.
    pub fn take_apart(&mut self) -> Option<(String, String)> {
        self.apart.take()
    }

    /// Gives back what [`take_apart`](Self::take_apart) took.
    pub(crate) fn put_apart(&mut self, apart: Option<(String, String)>) {
        self.apart = apart;
    }

    /// The options as the message of a mismatch gives them.
    pub fn text(&self) -> String {
        format!("abs: {}, rel: {}", self.abs.text(), self.rel.text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Str;

    /// TST-4, NUM-4, NUM-5. Each number is close, at any depth. All else is exact.
    #[test]
    fn a_value_is_close_by_its_numbers() {
        type Rows = Vec<(Str, Option<f64>, i64)>;
        let mut half = Tolerance::new(0.5, 0.0);
        let row = |name: &str, price, size| -> Rows { vec![(name.into(), price, size)] };
        let one = row("a", Some(1.0), 7);
        let other = row("a", Some(1.5), 7);
        assert!(one.close(&other, &mut half));
        assert_eq!(half.take_apart(), None);
        assert!(!one.close(&other, &mut Tolerance::default()));
        for far in [row("b", Some(1.0), 7), row("a", None, 7), vec![]] {
            assert!(!one.close(&far, &mut half));
            assert_eq!(half.take_apart(), None);
        }
        assert!(!one.close(&row("a", Some(1.0), 8), &mut half));
        assert_eq!(half.take_apart(), Some(("7".into(), "8".into())));
        assert!(!f64::NAN.close(&f64::NAN, &mut Tolerance::new(1.0, 1.0)));
        assert!(100.0_f64.close(&110.0, &mut Tolerance::new(0.0, 0.1)));
    }

    /// NUM-4. A bad option is found with no number to compare.
    #[test]
    fn a_bad_option_is_refused() {
        assert!(Tolerance::new(0.0, 0.0).check().is_ok());
        for (abs, rel) in [(-1.0, 0.0), (0.0, f64::INFINITY), (f64::NAN, 0.0)] {
            assert!(Tolerance::new(abs, rel).check().is_err());
            assert!(!1.0_f64.close(&1.0, &mut Tolerance::new(abs, rel)));
        }
    }
}
