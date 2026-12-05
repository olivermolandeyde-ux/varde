// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Bounds-checked reading of the binary format (D36).

use crate::{Error, ErrorKind};

/// A cursor over module bytes. Every read is checked; nothing panics.
pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    /// Where `data` starts in the whole module, so errors point at the
    /// module and not at a section body.
    base: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            base: 0,
        }
    }

    /// A reader for a slice that starts at `base` in the module.
    pub fn with_base(data: &'a [u8], base: usize) -> Self {
        Self { data, pos: 0, base }
    }

    /// The absolute position of the next byte.
    pub fn offset(&self) -> usize {
        self.base + self.pos
    }

    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    pub fn eof(&self) -> bool {
        self.pos == self.data.len()
    }

    fn error(&self, kind: ErrorKind) -> Error {
        Error::new(self.offset(), kind)
    }

    pub fn byte(&mut self) -> Result<u8, Error> {
        let b = *self
            .data
            .get(self.pos)
            .ok_or_else(|| self.error(ErrorKind::UnexpectedEnd))?;
        self.pos += 1;
        Ok(b)
    }

    pub fn bytes(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| self.error(ErrorKind::LengthOverflow))?;
        let s = self
            .data
            .get(self.pos..end)
            .ok_or_else(|| self.error(ErrorKind::UnexpectedEnd))?;
        self.pos = end;
        Ok(s)
    }

    /// Skips what is left (a custom section's payload).
    pub fn skip_rest(&mut self) {
        self.pos = self.data.len();
    }

    /// An unsigned 32-bit LEB128.
    pub fn u32(&mut self) -> Result<u32, Error> {
        Ok(self.unsigned(32)? as u32)
    }

    /// An unsigned 64-bit LEB128.
    pub fn u64(&mut self) -> Result<u64, Error> {
        self.unsigned(64)
    }

    /// A signed 32-bit LEB128.
    pub fn i32(&mut self) -> Result<i32, Error> {
        Ok(self.signed(32)? as i32)
    }

    /// A signed 64-bit LEB128.
    pub fn i64(&mut self) -> Result<i64, Error> {
        self.signed(64)
    }

    fn unsigned(&mut self, limit: u32) -> Result<u64, Error> {
        let start = self.pos;
        let max = limit.div_ceil(7);
        let mut value = 0u64;
        for i in 0..max {
            let b = self.byte()?;
            let bits = i * 7;
            // Bits this byte may contribute, without going over `limit`.
            let used = (limit - bits).min(7);
            if used < 7 && (b >> used) != 0 {
                // High bits set, or a continuation bit on the last byte.
                return Err(Error::new(start, ErrorKind::BadLeb));
            }
            value |= u64::from(b & 0x7f) << bits;
            if b & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(Error::new(start, ErrorKind::BadLeb))
    }

    fn signed(&mut self, limit: u32) -> Result<i64, Error> {
        let start = self.pos;
        let max = limit.div_ceil(7);
        let mut value = 0u64;
        for i in 0..max {
            let b = self.byte()?;
            let bits = i * 7;
            let used = (limit - bits).min(7);
            if used < 7 {
                // The last byte the field may use: bits above `used` must be
                // copies of the sign bit, and there may be no continuation.
                // Bits `used`..=6 of this byte (bit 7 is the continuation,
                // checked on its own below).
                let mask = (0x7fu8 << used) & 0x7f;
                let sign = (b >> (used - 1)) & 1;
                let expect = if sign == 1 { mask } else { 0 };
                if b & 0x80 != 0 || b & mask != expect {
                    return Err(Error::new(start, ErrorKind::BadLeb));
                }
            }
            value |= u64::from(b & 0x7f) << bits;
            if b & 0x80 == 0 {
                let nbits = if used < 7 { limit } else { bits + 7 };
                let v = ((value << (64 - nbits)) as i64) >> (64 - nbits);
                return Ok(v);
            }
        }
        Err(Error::new(start, ErrorKind::BadLeb))
    }

    /// A length-prefixed UTF-8 name.
    pub fn name(&mut self) -> Result<&'a str, Error> {
        let at = self.pos;
        let len = self.u32()? as usize;
        let bytes = self.bytes(len)?;
        core::str::from_utf8(bytes).map_err(|_| Error::new(at, ErrorKind::BadUtf8))
    }
}
