//! #3610. An independent recognizer for the default grammar (#3531) and
//! our two variant arms. A changed payload can still be a legal message.

use super::Case;
use hgl_net::Error;
use hgl_net::codec::*;

// #3614. Parse the whole slice independently of Reader and its splits.
// An error carries the position of the rejected item, or EOF for a cut.
struct Input<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Input<'_> {
    fn byte(&mut self) -> Result<u8, usize> {
        let b = *self.bytes.get(self.pos).ok_or(self.bytes.len())?;
        self.pos += 1;
        Ok(b)
    }

    fn word(&mut self) -> Result<u32, usize> {
        let word = self.bytes[self.pos..]
            .first_chunk()
            .ok_or(self.bytes.len())?;
        self.pos += 4;
        Ok(u32::from_be_bytes(*word))
    }

    fn item(&mut self, ty: Type<'_>, mode: Mode, key_start: Option<usize>) -> Result<(), usize> {
        use Type::*;
        let start = self.pos;
        match ty {
            Bool => (self.byte()? <= 1).then_some(()).ok_or(start),
            I64 | F64 => {
                self.pos += 8;
                (self.pos <= self.bytes.len())
                    .then_some(())
                    .ok_or(self.bytes.len())
            }
            Enum(tags) => ((self.word()? as usize) < tags.len())
                .then_some(())
                .ok_or(start),
            // The tag and payload form a single custom item.
            Named(_) => match self.byte()? {
                0 => (self.byte()? <= 1).then_some(()).ok_or(start),
                1 => self.item(I64, mode, key_start),
                _ => Err(start),
            },
            Text | Bytes => {
                let n = self.word()? as usize;
                let limits = Settings::default();
                // The outermost key has the least space for this body.
                if n > limits.value_bytes as usize
                    || key_start.is_some_and(|key| self.pos - key + n > limits.key_bytes)
                {
                    return Err(start);
                }
                let end = self.pos + n;
                let body = &self.bytes[self.pos..end.min(self.bytes.len())];
                // A malformed sequence can be detected before EOF. An
                // incomplete suffix may still be completed by a later block.
                if ty == Text
                    && let Err(e) = std::str::from_utf8(body)
                    && (e.error_len().is_some() || body.len() == n)
                {
                    return Err(self.pos + e.valid_up_to());
                }
                self.pos = end;
                (body.len() == n).then_some(()).ok_or(self.bytes.len())
            }
            _ => self.entries(ty, mode, key_start),
        }
    }

    fn entries(&mut self, ty: Type<'_>, mode: Mode, key_start: Option<usize>) -> Result<(), usize> {
        use Type::*;
        let mut previous = None;
        let mut next = 0;
        loop {
            let at = self.pos;
            let marker = self.byte()?;
            if marker == 0 {
                let complete = match ty {
                    Struct(fields) | QualifiedStruct { fields, .. } => {
                        next as usize == fields.len()
                    }
                    List(n, _) => next == n,
                    _ => true,
                };
                return (mode == Mode::Delta || complete).then_some(()).ok_or(at);
            }
            if mode == Mode::Value && marker != 1 {
                return Err(at);
            }
            let child_mode = match marker {
                1 | 3 => Mode::Value,
                2 | 4 if !matches!(ty, Set(_)) => Mode::Delta,
                _ => return Err(at),
            };
            let child = match ty {
                Dict(key, _) | Set(key) => {
                    let start = self.pos;
                    self.item(*key, Mode::Value, key_start.or(Some(start)))?;
                    let encoded = &self.bytes[start..self.pos];
                    if previous.is_some_and(|p| p >= encoded) {
                        return Err(self.pos - 1);
                    }
                    previous = Some(encoded);
                    let Dict(_, value) = ty else { continue };
                    *value
                }
                _ => {
                    let (index, field_at) = if mode == Mode::Delta {
                        let pos = self.pos;
                        (self.word()?, pos)
                    } else {
                        (next, at)
                    };
                    if index < next {
                        return Err(field_at);
                    }
                    next = index.checked_add(1).ok_or(field_at)?;
                    match ty {
                        Struct(fields) | QualifiedStruct { fields, .. } => {
                            fields.get(index as usize).ok_or(field_at)?.1
                        }
                        List(n, child) if index < n => *child,
                        Optional(child) if index == 0 => *child,
                        _ => return Err(field_at),
                    }
                }
            };
            if marker != 3 {
                self.item(child, child_mode, key_start)?;
            }
        }
    }
}

fn expected_offset(ty: Type<'_>, mode: Mode, bytes: &[u8]) -> Option<usize> {
    let mut input = Input { bytes, pos: 0 };
    match input.item(ty, mode, None) {
        Err(at) => Some(at),
        Ok(()) if input.pos < bytes.len() => Some(input.pos),
        Ok(()) => None,
    }
}

struct Discard;
impl Target for Discard {
    fn event(&mut self, _: Event<'_>) -> Result<(), Error> {
        Ok(())
    }
}

// #3614. Require an absolute position, stable across block boundaries.
// Only a failure at finish can point to EOF.
fn read(reader: &mut Reader<'_>, bytes: &[u8], sizes: &[usize]) -> Result<(), (usize, Error)> {
    let mut pos = 0;
    for &size in sizes {
        let block = &bytes[pos..pos + size];
        let p = reader.read(block, &mut Discard).map_err(|e| {
            let at = reader.error_offset().expect("unlocated read error");
            assert!(at < pos + size);
            (at, e)
        })?;
        assert_eq!(reader.error_offset(), None);
        assert_eq!(p.used, block.len());
        pos += p.used;
    }
    reader
        .finish()
        .map_err(|e| (reader.error_offset().expect("unlocated EOF"), e))
}

pub(super) fn check(action: &str, s: &Schema<'_>, ty: Type<'_>, case: Case, bytes: &[u8]) {
    let mode = case.mode;
    let expected = expected_offset(ty, mode, bytes);
    let first = std::cell::OnceCell::new();
    let trial = |sizes: &[usize]| {
        let mut reader = Reader::new(s, mode);
        let (result, calls) = hgl_alloc_count::allocations(|| read(&mut reader, bytes, sizes));
        assert_eq!(calls, 0);
        assert_eq!(
            result.as_ref().err().map(|&(at, _)| at),
            expected,
            "{bytes:?} gave {result:?}"
        );
        assert_eq!(first.get_or_init(|| result.clone()), &result);
        if let Err((at, error)) = result {
            assert_eq!(at == bytes.len(), error == Error::Short, "at {at}: {error}");
            assert!(reader.finish().is_err(), "failure lost at {at}");
            assert_eq!(reader.error_offset(), Some(at));
            reader.reset(mode);
            assert_eq!(reader.error_offset(), None);
        }
    };
    case.schedule(action, &[bytes.len()], trial);
    case.schedule(action, &vec![1; bytes.len()], trial);
}

pub(super) fn cuts(s: &Schema<'_>, case: Case, bytes: &[u8]) {
    let mode = case.mode;
    for end in 0..bytes.len() {
        case.schedule("cut", &[end], |sizes| {
            let mut reader = Reader::new(s, mode);
            let (result, calls) =
                hgl_alloc_count::allocations(|| read(&mut reader, &bytes[..end], sizes));
            assert_eq!(result, Err((end, Error::Short)));
            assert_eq!(calls, 0);
        });
    }
}

// An extra byte has a known absolute position even deep inside a schema.
pub(super) fn trailing(s: &Schema<'_>, case: Case, bytes: &[u8]) {
    let mode = case.mode;
    let end = bytes.len() - 1;
    let trial = |sizes: &[usize]| {
        let mut reader = Reader::new(s, mode);
        let (result, calls) = hgl_alloc_count::allocations(|| read(&mut reader, bytes, sizes));
        assert_eq!(result, Err((end, Error::Malformed("trailing bytes"))));
        assert_eq!(calls, 0);
    };
    case.schedule("extra byte", &[end, 1], trial);
    case.schedule("extra byte", &[end + 1], trial);
}

// #3614. Pin the grammar and the reader to hand-counted offsets even
// when the rejected item begins in an earlier block.
#[test]
fn damaged_items_at_every_split() {
    use super::model::{CHOICE, TABLE};
    use Type::*;
    let reject = |ty, mode, bytes: &[u8], at| {
        assert_eq!(expected_offset(ty, mode, bytes), Some(at));
        let schema = Schema::new(ty, TABLE, Settings::default()).unwrap();
        for split in 0..=bytes.len() {
            let mut reader = Reader::new(&schema, mode);
            let result = read(&mut reader, bytes, &[split, bytes.len() - split]);
            assert_eq!(result.unwrap_err().0, at, "split {split}");
        }
    };

    // Two removals. Flip index 1 to repeat index 0.
    let mut removals = [3, 0, 0, 0, 0, 3, 0, 0, 0, 1, 0];
    removals[9] ^= 1;
    reject(List(2, &Bool), Mode::Delta, &removals, 6);

    // The invalid flag at 3 belongs to the custom value starting at 2.
    reject(
        List(1, &Optional(&CHOICE)),
        Mode::Value,
        &[1, 1, 0, 2, 0, 0],
        2,
    );
}
