//! Low-level byte codecs: LEB128 varints, zigzag, planar delta streams, run-length, dictionaries.
//! These are the same lightweight techniques MLT uses for its columns; the whole tile body is then
//! entropy-coded once with zstd.

use crate::Error;

#[inline]
pub fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

#[inline]
pub fn unzigzag(v: u64) -> i64 {
    ((v >> 1) as i64) ^ -((v & 1) as i64)
}

#[derive(Default)]
pub struct Writer {
    pub buf: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    pub fn u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub fn f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub fn f64(&mut self, v: f64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub fn varint(&mut self, mut v: u64) {
        while v >= 0x80 {
            self.buf.push((v as u8) | 0x80);
            v >>= 7;
        }
        self.buf.push(v as u8);
    }
    pub fn svarint(&mut self, v: i64) {
        self.varint(zigzag(v));
    }
    pub fn len(&mut self, v: usize) {
        self.varint(v as u64);
    }
    pub fn bytes(&mut self, b: &[u8]) {
        self.len(b.len());
        self.buf.extend_from_slice(b);
    }
    pub fn raw(&mut self, b: &[u8]) {
        self.buf.extend_from_slice(b);
    }
    pub fn str(&mut self, s: &str) {
        self.bytes(s.as_bytes());
    }

    /// Planar delta stream: one pass per component, each value stored as zigzag(v - previous).
    /// Spatially ordered data (vertex-cache order, Morton order) gives tiny deltas.
    pub fn delta_planar<const N: usize>(&mut self, data: &[[u16; N]]) {
        for c in 0..N {
            let mut prev = 0i64;
            for v in data {
                let x = v[c] as i64;
                self.svarint(x - prev);
                prev = x;
            }
        }
    }

    /// Byte-planar copy (all first bytes, then all second bytes...): helps zstd on small structs.
    pub fn byte_planar<const N: usize>(&mut self, data: &[[u8; N]]) {
        for c in 0..N {
            self.buf.extend(data.iter().map(|v| v[c]));
        }
    }

    /// Run-length: (run length, value) pairs.
    pub fn rle_u32(&mut self, data: &[u32]) {
        let mut runs: Vec<(u64, u32)> = Vec::new();
        for &v in data {
            match runs.last_mut() {
                Some((n, last)) if *last == v => *n += 1,
                _ => runs.push((1, v)),
            }
        }
        self.len(runs.len());
        for (n, v) in runs {
            self.varint(n);
            self.varint(v as u64);
        }
    }

    /// Index stream with "high-water mark" coding: each index is stored as (next_new - index).
    /// A vertex used for the first time costs one 0 byte; recent re-uses cost a small number.
    pub fn indices(&mut self, data: &[u32]) {
        let mut high = 0u64;
        for &i in data {
            let i = i as u64;
            if i == high {
                self.varint(0);
                high += 1;
            } else if i > high {
                // out-of-order new vertex (unoptimised mesh): escape with zigzag of forward jump
                self.varint(1);
                self.varint(i - high);
                high = i + 1;
            } else {
                self.varint(high - i + 1);
            }
        }
    }
}

pub struct Reader<'a> {
    buf: &'a [u8],
    pub pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let end = self.pos.checked_add(n).ok_or(Error::Truncated)?;
        if end > self.buf.len() {
            return Err(Error::Truncated);
        }
        let s = &self.buf[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    pub fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }
    pub fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    pub fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub fn f32(&mut self) -> Result<f32, Error> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub fn f64(&mut self) -> Result<f64, Error> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    pub fn varint(&mut self) -> Result<u64, Error> {
        let mut v = 0u64;
        let mut shift = 0;
        loop {
            let b = self.u8()?;
            if shift >= 64 {
                return Err(Error::Corrupt("varint too long"));
            }
            v |= ((b & 0x7f) as u64) << shift;
            if b & 0x80 == 0 {
                return Ok(v);
            }
            shift += 7;
        }
    }
    pub fn svarint(&mut self) -> Result<i64, Error> {
        Ok(unzigzag(self.varint()?))
    }
    /// A count, bounded so corrupt input cannot request absurd allocations.
    pub fn len(&mut self) -> Result<usize, Error> {
        let v = self.varint()?;
        if v > (self.buf.len() as u64).saturating_mul(8).max(1 << 20) {
            return Err(Error::Corrupt("length out of range"));
        }
        Ok(v as usize)
    }
    pub fn bytes(&mut self) -> Result<&'a [u8], Error> {
        let n = self.len()?;
        self.take(n)
    }
    pub fn raw(&mut self, n: usize) -> Result<&'a [u8], Error> {
        self.take(n)
    }
    pub fn str(&mut self) -> Result<String, Error> {
        String::from_utf8(self.bytes()?.to_vec()).map_err(|_| Error::Corrupt("invalid utf-8"))
    }

    pub fn delta_planar<const N: usize>(&mut self, count: usize) -> Result<Vec<[u16; N]>, Error> {
        let mut out = vec![[0u16; N]; count];
        for c in 0..N {
            let mut prev = 0i64;
            for v in out.iter_mut() {
                prev += self.svarint()?;
                if !(0..=u16::MAX as i64).contains(&prev) {
                    return Err(Error::Corrupt("delta out of range"));
                }
                v[c] = prev as u16;
            }
        }
        Ok(out)
    }

    pub fn byte_planar<const N: usize>(&mut self, count: usize) -> Result<Vec<[u8; N]>, Error> {
        let mut out = vec![[0u8; N]; count];
        for c in 0..N {
            let plane = self.take(count)?;
            for (v, &b) in out.iter_mut().zip(plane) {
                v[c] = b;
            }
        }
        Ok(out)
    }

    pub fn rle_u32(&mut self, count: usize) -> Result<Vec<u32>, Error> {
        let runs = self.len()?;
        let mut out = Vec::with_capacity(count);
        for _ in 0..runs {
            let n = self.varint()? as usize;
            let v = self.varint()? as u32;
            if out.len() + n > count {
                return Err(Error::Corrupt("run-length overflow"));
            }
            out.extend(std::iter::repeat(v).take(n));
        }
        if out.len() != count {
            return Err(Error::Corrupt("run-length short"));
        }
        Ok(out)
    }

    pub fn indices(&mut self, count: usize, vertex_count: usize) -> Result<Vec<u32>, Error> {
        let mut out = Vec::with_capacity(count);
        let mut high = 0u64;
        for _ in 0..count {
            let code = self.varint()?;
            let i = match code {
                0 => {
                    high += 1;
                    high - 1
                }
                1 => {
                    let i = high + self.varint()?;
                    high = i + 1;
                    i
                }
                d => high.checked_sub(d - 1).ok_or(Error::Corrupt("index underflow"))?,
            };
            if i as usize >= vertex_count {
                return Err(Error::Corrupt("index out of range"));
            }
            out.push(i as u32);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints_round_trip() {
        let mut w = Writer::new();
        for v in [0u64, 1, 127, 128, 300, u32::MAX as u64, u64::MAX] {
            w.varint(v);
        }
        for v in [0i64, -1, 1, -64, 64, i32::MIN as i64] {
            w.svarint(v);
        }
        let mut r = Reader::new(&w.buf);
        for v in [0u64, 1, 127, 128, 300, u32::MAX as u64, u64::MAX] {
            assert_eq!(r.varint().unwrap(), v);
        }
        for v in [0i64, -1, 1, -64, 64, i32::MIN as i64] {
            assert_eq!(r.svarint().unwrap(), v);
        }
    }

    #[test]
    fn streams_round_trip() {
        let pts = vec![[1u16, 65535, 3], [0, 2, 65535], [400, 400, 0]];
        let ids = vec![7u32, 7, 7, 2, 2, 9];
        let idx = vec![0u32, 1, 2, 2, 1, 3, 7, 0, 4];
        let mut w = Writer::new();
        w.delta_planar(&pts);
        w.rle_u32(&ids);
        w.indices(&idx);
        w.byte_planar(&[[1u8, 2], [3, 4]]);
        let mut r = Reader::new(&w.buf);
        assert_eq!(r.delta_planar::<3>(3).unwrap(), pts);
        assert_eq!(r.rle_u32(6).unwrap(), ids);
        assert_eq!(r.indices(9, 8).unwrap(), idx);
        assert_eq!(r.byte_planar::<2>(2).unwrap(), vec![[1, 2], [3, 4]]);
    }

    #[test]
    fn rejects_truncated_and_bad_indices() {
        assert!(Reader::new(&[0x80]).varint().is_err());
        let mut w = Writer::new();
        w.indices(&[0, 1, 2]);
        assert!(Reader::new(&w.buf).indices(3, 2).is_err());
    }
}
