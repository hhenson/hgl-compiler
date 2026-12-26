//! #3610. An independent recognizer for the default grammar (#3531) and
//! our two variant arms. A changed payload can still be a legal message.

use hgl_net::Error;
use hgl_net::codec::*;

fn word(bytes: &mut &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.split_off(..4)?.try_into().ok()?))
}

fn item(bytes: &mut &[u8], ty: Type<'_>, mode: Mode) -> Option<()> {
    use Type::*;
    match ty {
        Bool => (*bytes.split_off_first()? <= 1).then_some(()),
        I64 | F64 => bytes.split_off(..8).map(|_| ()),
        Enum(tags) => ((word(bytes)? as usize) < tags.len()).then_some(()),
        Named(_) => match bytes.split_off_first()? {
            0 => item(bytes, Bool, mode),
            1 => item(bytes, I64, mode),
            _ => None,
        },
        Text | Bytes => {
            let n = word(bytes)? as usize;
            let body = bytes.split_off(..n)?;
            if ty == Text {
                std::str::from_utf8(body).ok()?;
            }
            Some(())
        }
        _ => {
            let mut previous = None;
            let mut next = 0;
            loop {
                let marker = *bytes.split_off_first()?;
                if marker == 0 {
                    break;
                }
                if mode == Mode::Value && marker != 1 {
                    return None;
                }
                let child_mode = match marker {
                    1 | 3 => Mode::Value,
                    2 | 4 if !matches!(ty, Set(_)) => Mode::Delta,
                    _ => return None,
                };
                let child = match ty {
                    Dict(key, _) | Set(key) => {
                        let before = *bytes;
                        item(bytes, *key, Mode::Value)?;
                        let encoded = &before[..before.len() - bytes.len()];
                        if previous.is_some_and(|p| p >= encoded) {
                            return None;
                        }
                        previous = Some(encoded);
                        let Dict(_, value) = ty else { continue };
                        *value
                    }
                    _ => {
                        let i = if mode == Mode::Delta {
                            word(bytes)?
                        } else {
                            next
                        };
                        if i < next {
                            return None;
                        }
                        next = i.checked_add(1)?;
                        match ty {
                            Struct(fields) | QualifiedStruct { fields, .. } => {
                                fields.get(i as usize)?.1
                            }
                            List(n, child) if i < n => *child,
                            Optional(child) if i == 0 => *child,
                            _ => return None,
                        }
                    }
                };
                if marker != 3 {
                    item(bytes, child, child_mode)?;
                }
            }
            match ty {
                Struct(fields) | QualifiedStruct { fields, .. }
                    if mode == Mode::Value && next as usize != fields.len() =>
                {
                    None
                }
                List(n, _) if mode == Mode::Value && next != n => None,
                _ => Some(()),
            }
        }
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

pub(super) fn check(action: &str, s: &Schema<'_>, ty: Type<'_>, mode: Mode, bytes: &[u8]) {
    let mut rest = bytes;
    let legal = item(&mut rest, ty, mode).is_some() && rest.is_empty();
    let first = std::cell::OnceCell::new();
    let trial = |sizes: &[usize]| {
        let mut reader = Reader::new(s, mode);
        let (result, calls) = hgl_alloc_count::allocations(|| read(&mut reader, bytes, sizes));
        assert_eq!(calls, 0);
        assert_eq!(result.is_ok(), legal, "{bytes:?} gave {result:?}");
        assert_eq!(first.get_or_init(|| result.clone()), &result);
        if let Err((at, error)) = result {
            assert_eq!(at == bytes.len(), error == Error::Short, "at {at}: {error}");
            assert!(reader.finish().is_err(), "failure lost at {at}");
            assert_eq!(reader.error_offset(), Some(at));
            reader.reset(mode);
            assert_eq!(reader.error_offset(), None);
        }
    };
    super::schedule(action, &[bytes.len()], trial);
    super::schedule(action, &vec![1; bytes.len()], trial);
}

pub(super) fn cuts(s: &Schema<'_>, mode: Mode, bytes: &[u8]) {
    for end in 0..bytes.len() {
        super::schedule("cut", &[end], |sizes| {
            let mut reader = Reader::new(s, mode);
            let (result, calls) =
                hgl_alloc_count::allocations(|| read(&mut reader, &bytes[..end], sizes));
            assert_eq!(result, Err((end, Error::Short)));
            assert_eq!(calls, 0);
        });
    }
}

// An extra byte has a known absolute position even deep inside a schema.
pub(super) fn trailing(s: &Schema<'_>, mode: Mode, bytes: &[u8]) {
    let end = bytes.len() - 1;
    let trial = |sizes: &[usize]| {
        let mut reader = Reader::new(s, mode);
        let (result, calls) = hgl_alloc_count::allocations(|| read(&mut reader, bytes, sizes));
        assert_eq!(result, Err((end, Error::Malformed("trailing bytes"))));
        assert_eq!(calls, 0);
    };
    super::schedule("extra byte", &[end, 1], trial);
    super::schedule("extra byte", &[end + 1], trial);
}
