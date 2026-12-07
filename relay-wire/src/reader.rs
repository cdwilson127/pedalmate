//! Reading and writing the bytes: little-endian numbers, strings as a u8
//! length plus UTF-8, blocks as a u8 length plus their bytes.

use crate::{DecodeError, EncodeError};

pub(crate) struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Reader { buf, pos: 0 }
    }

    pub fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    pub fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        if self.remaining() < n {
            return Err(DecodeError::Truncated);
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    pub fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take(1)?[0])
    }

    pub fn u16(&mut self) -> Result<u16, DecodeError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    pub fn u32(&mut self) -> Result<u32, DecodeError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn u64(&mut self) -> Result<u64, DecodeError> {
        let b = self.take(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Ok(u64::from_le_bytes(a))
    }

    pub fn rgb(&mut self) -> Result<[u8; 3], DecodeError> {
        let b = self.take(3)?;
        Ok([b[0], b[1], b[2]])
    }

    /// A string of at most `max` bytes.
    pub fn string(&mut self, max: usize, field: &'static str) -> Result<String, DecodeError> {
        let n = self.u8()? as usize;
        if n > max {
            return Err(DecodeError::TooLong(field));
        }
        let b = self.take(n)?;
        String::from_utf8(b.to_vec()).map_err(|_| DecodeError::BadUtf8(field))
    }

    /// A block: its length, then that many bytes (as a reader of their own).
    pub fn block(&mut self) -> Result<Reader<'a>, DecodeError> {
        let n = self.u8()? as usize;
        Ok(Reader::new(self.take(n)?))
    }
}

/// Writes a string (u8 length plus UTF-8) of at most `max` bytes.
pub(crate) fn put_str(
    out: &mut Vec<u8>,
    s: &str,
    max: usize,
    field: &'static str,
) -> Result<(), EncodeError> {
    if s.len() > max {
        return Err(EncodeError::TooLong(field));
    }
    out.push(s.len() as u8);
    out.extend_from_slice(s.as_bytes());
    Ok(())
}

/// Writes a block: whatever `f` writes, behind a u8 length.
pub(crate) fn put_block(
    out: &mut Vec<u8>,
    f: impl FnOnce(&mut Vec<u8>) -> Result<(), EncodeError>,
) -> Result<(), EncodeError> {
    let at = out.len();
    out.push(0);
    f(out)?;
    let n = out.len() - at - 1;
    if n > 255 {
        return Err(EncodeError::TooLong("block"));
    }
    out[at] = n as u8;
    Ok(())
}
