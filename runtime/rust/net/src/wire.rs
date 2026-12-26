//! Numbers, bytes and text as they lie in a message: big-endian, with a
//! length before what has no fixed one.

use crate::Error;

/// Appends values to a message.
#[derive(Debug, Default)]
pub struct Writer(Vec<u8>);

macro_rules! numbers {
    ($($name:ident $t:ty),*) => {
        impl Writer {
            $(#[doc = concat!("Appends one `", stringify!($t), "`.")]
            pub fn $name(&mut self, value: $t) {
                self.0.extend_from_slice(&value.to_be_bytes());
            })*
        }
        impl Reader<'_> {
            $(#[doc = concat!("Reads one `", stringify!($t), "`.\n\n# Errors\n\n[`Error::Short`].")]
            pub fn $name(&mut self) -> Result<$t, Error> {
                const N: usize = size_of::<$t>();
                let (head, rest) = self.0.split_first_chunk::<N>().ok_or(Error::Short)?;
                self.0 = rest;
                Ok(<$t>::from_be_bytes(*head))
            })*
        }
    };
}

numbers!(u8 u8, u16 u16, u32 u32, u64 u64, u128 u128, i64 i64, f64 f64);

impl Writer {
    /// An empty message.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends `value` with its length before it.
    ///
    /// # Panics
    ///
    /// When `value` has more than `u32::MAX` bytes.
    pub fn bytes(&mut self, value: &[u8]) {
        self.u32(u32::try_from(value.len()).expect("a value of a message is below 4 GiB"));
        self.0.extend_from_slice(value);
    }

    /// The message.
    #[must_use]
    pub fn finish(self) -> Vec<u8> {
        self.0
    }
}

/// Reads values from the front of a message.
#[derive(Clone, Copy, Debug)]
pub struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    /// A reader of the whole of `message`.
    #[must_use]
    pub fn new(message: &'a [u8]) -> Self {
        Self(message)
    }

    /// Reads bytes with their length before them, `limit` of them at most.
    ///
    /// # Errors
    ///
    /// [`Error::TooLong`] above the limit, whatever is there. Else
    /// [`Error::Short`].
    pub fn bytes(&mut self, limit: u32) -> Result<&'a [u8], Error> {
        let len = self.u32()?;
        if len > limit {
            return Err(Error::TooLong {
                asked: len.into(),
                limit: limit.into(),
            });
        }
        let (head, rest) = self.0.split_at_checked(len as usize).ok_or(Error::Short)?;
        self.0 = rest;
        Ok(head)
    }

    /// Reads text, `limit` bytes of it at most.
    ///
    /// # Errors
    ///
    /// Those of [`Reader::bytes`], and [`Error::Malformed`] when it is not
    /// UTF-8.
    pub fn text(&mut self, limit: u32) -> Result<&'a str, Error> {
        std::str::from_utf8(self.bytes(limit)?).map_err(|_| Error::Malformed("text"))
    }

    /// Ends the message.
    ///
    /// # Errors
    ///
    /// [`Error::Malformed`] when something is left.
    pub fn end(self) -> Result<(), Error> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Error::Malformed("end of the message"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read() {
        let mut w = Writer::new();
        w.u8(7);
        w.u64(1 << 40);
        w.f64(-0.0);
        w.bytes("bid".as_bytes());
        let message = w.finish();
        let mut r = Reader::new(&message);
        assert_eq!(r.u8(), Ok(7));
        assert_eq!(r.u64(), Ok(1 << 40));
        assert_eq!(r.f64().map(f64::to_bits), Ok((-0.0_f64).to_bits()));
        assert_eq!(r.text(3), Ok("bid"));
        assert_eq!(r.end(), Ok(()));
    }

    /// The bytes are the contract with the other side, so they are held as such,
    /// not only by reading back what was written.
    #[test]
    fn a_number_lies_there_with_its_high_byte_first() {
        let mut w = Writer::new();
        w.u16(0x0102);
        w.u32(0x0102_0304);
        w.u64(0x0102_0304_0506_0708);
        w.u128(0x0102_0304_0506_0708_090a_0b0c_0d0e_0f10);
        w.i64(-2);
        w.f64(1.0);
        w.bytes(&[9]);
        #[rustfmt::skip]
        let bytes = [
            1, 2,
            1, 2, 3, 4,
            1, 2, 3, 4, 5, 6, 7, 8,
            1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16,
            0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xfe,
            0x3f, 0xf0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 1, 9,
        ];
        assert_eq!(w.finish(), bytes);
        let mut r = Reader::new(&bytes);
        assert_eq!(r.u16(), Ok(0x0102));
        assert_eq!(r.u32(), Ok(0x0102_0304));
        assert_eq!(r.u64(), Ok(0x0102_0304_0506_0708));
        assert_eq!(r.u128(), Ok(0x0102_0304_0506_0708_090a_0b0c_0d0e_0f10));
        assert_eq!(r.i64(), Ok(-2));
        assert_eq!(r.f64(), Ok(1.0));
        assert_eq!(r.bytes(1), Ok(&[9][..]));
        assert_eq!(r.end(), Ok(()));
    }

    #[test]
    fn a_message_cut_anywhere_is_short() {
        let mut w = Writer::new();
        w.u16(1);
        w.bytes(b"ask");
        let message = w.finish();
        for cut in 0..message.len() {
            let mut r = Reader::new(&message[..cut]);
            assert_eq!(r.u16().and_then(|_| r.bytes(3)), Err(Error::Short), "{cut}");
        }
    }

    #[test]
    fn a_length_above_the_limit_is_refused_before_its_bytes() {
        let mut r = Reader::new(&[0xff, 0xff, 0xff, 0xff]);
        assert_eq!(
            r.bytes(16),
            Err(Error::TooLong {
                asked: 0xffff_ffff,
                limit: 16
            })
        );
    }

    #[test]
    fn what_is_left_over_and_what_is_no_text_is_malformed() {
        assert_eq!(
            Reader::new(&[1]).end(),
            Err(Error::Malformed("end of the message"))
        );
        assert_eq!(
            Reader::new(&[0, 0, 0, 1, 0xff]).text(1),
            Err(Error::Malformed("text"))
        );
    }
}
