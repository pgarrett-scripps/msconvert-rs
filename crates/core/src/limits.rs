use std::io::{self, Read};

pub struct LimitedRead<R> {
    inner: R,
    remaining: Option<u64>,
}
impl<R: Read> LimitedRead<R> {
    pub fn new(inner: R, limit: u64) -> Self {
        Self {
            inner,
            remaining: (limit > 0).then_some(limit),
        }
    }
}
impl<R: Read> Read for LimitedRead<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        if self.remaining == Some(0) {
            let mut probe = [0u8];
            if self.inner.read(&mut probe)? > 0 {
                return Err(io::Error::other(
                    "Decompressed input exceeds max-decompressed-bytes limit",
                ));
            }
            return Ok(0);
        }
        let capacity = self
            .remaining
            .map_or(buffer.len(), |v| v.min(buffer.len() as u64) as usize);
        let n = self.inner.read(&mut buffer[..capacity])?;
        if let Some(remaining) = &mut self.remaining {
            *remaining -= n as u64;
        }
        Ok(n)
    }
}
