//! Measure a frozen message before reserving space (#3614, hgl_std#134 §5).
//! Walk only the local schema and source. No output blocks or key copies.

use super::{Mode, Scalar, Schema, Source, Type, custom_len, limit, next_count};
use crate::Error;

impl Schema<'_> {
    /// Exact encoded bytes (upper bound factor 1) for a frozen value or
    /// delta at every block split. Use a repeatable source whose traversal
    /// has no side effects. This never calls `completed` or encodes a key,
    /// so the writer still checks key order. Do not measure a live walk.
    ///
    /// Uses one call frame per validated schema level. Rejects missing
    /// custom sizes and lengths outside the local budgets before writing.
    pub fn encoded_len<S: Source>(&self, mode: Mode, source: S) -> Result<usize, Error> {
        let mut size = Size {
            schema: self,
            total: 0,
        };
        size.item(self.root, mode, &source)?;
        Ok(size.total)
    }
}

struct Size<'a> {
    schema: &'a Schema<'a>,
    total: usize,
}

impl Size<'_> {
    fn add(&mut self, bytes: usize) -> Result<(), Error> {
        let max = self.schema.settings.message_bytes;
        if bytes > max - self.total {
            return Err(Error::TooLong {
                asked: (self.total as u64).saturating_add(bytes as u64),
                limit: max as u64,
            });
        }
        self.total += bytes;
        Ok(())
    }

    fn item<S: Source>(&mut self, ty: Type<'_>, mode: Mode, source: &S) -> Result<(), Error> {
        if let Some(codec) = self.schema.lookup(ty) {
            let n =
                custom_len(codec, mode, source)?.ok_or(Error::Malformed("missing codec size"))?;
            return self.add(n);
        }
        let settings = self.schema.settings;
        match ty {
            Type::Set(key) | Type::Dict(key, _) => {
                let mut last = None;
                let mut count = 0;
                while let Some(entry) = source.next(last.as_ref())? {
                    entry.check(ty, mode)?;
                    count = next_count(count, settings.entries)?;
                    self.add(1)?;
                    let start = self.total;
                    self.item(*key, Mode::Value, &entry.key)?;
                    limit(self.total - start, settings.key_bytes)?;
                    if let (Type::Dict(_, child), Some(value)) = (ty, entry.payload) {
                        self.item(*child, entry.change.mode(), &value)?;
                    }
                    last = Some(entry.key);
                }
                self.add(1)
            }
            Type::Struct(_) | Type::QualifiedStruct { .. } | Type::List(..) | Type::Optional(_) => {
                let mut next = 0;
                while let Some(entry) = source.slot(next)? {
                    entry.check(ty, mode)?;
                    let child = ty.slot(mode, next, entry.key)?;
                    next = entry.key + 1;
                    // A delta carries a u32 index after the marker.
                    self.add(if mode == Mode::Delta { 5 } else { 1 })?;
                    if let Some(value) = entry.payload {
                        self.item(child, entry.change.mode(), &value)?;
                    }
                }
                ty.end_slots(mode, next)?;
                self.add(1)
            }
            _ => match (ty, source.scalar()?) {
                (Type::Bool, Scalar::Bool(_)) => self.add(1),
                (Type::I64, Scalar::I64(_)) | (Type::F64, Scalar::F64(_)) => self.add(8),
                (Type::Enum(cases), Scalar::Case(i)) if (i as usize) < cases.len() => self.add(4),
                (Type::Text, Scalar::Text(s)) => self.string(s.len()),
                (Type::Bytes, Scalar::Bytes(b)) => self.string(b.len()),
                _ => Err(Error::Malformed("source type")),
            },
        }
    }

    fn string(&mut self, n: usize) -> Result<(), Error> {
        limit(n, self.schema.settings.value_bytes as usize)?;
        self.add(4)?;
        self.add(n)
    }
}
