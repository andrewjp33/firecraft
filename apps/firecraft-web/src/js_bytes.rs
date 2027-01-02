//! Reading and writing a JavaScript byte array in place, so that the pictures going to the worker for
//! slow exports and back aren't copied once more. Part of both programs.

use std::io::{Error, Read, Result, Write};

use js_sys::Uint8Array;

pub struct JsBytes {
    array: Uint8Array,
    at: u32,
}

impl JsBytes {
    pub fn new(array: Uint8Array) -> Self {
        Self { array, at: 0 }
    }

    /// An array of `len` bytes, filled by `fill`.
    pub fn filled(len: usize, fill: impl FnOnce(&mut Self) -> Result<()>) -> Result<Uint8Array> {
        let mut bytes = Self::new(Uint8Array::new_with_length(u32::try_from(len).map_err(Error::other)?));
        fill(&mut bytes)?;
        Ok(bytes.array)
    }

    /// The next up to `n` bytes.
    fn next(&mut self, n: usize) -> Uint8Array {
        let n = (n as u32).min(self.array.length() - self.at);
        let part = self.array.subarray(self.at, self.at + n);
        self.at += n;
        part
    }
}

impl Read for JsBytes {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        let part = self.next(buf.len());
        let n = part.length() as usize;
        if let Some(buf) = buf.get_mut(..n) {
            part.copy_to(buf);
        }
        Ok(n)
    }
}

impl Write for JsBytes {
    fn write(&mut self, buf: &[u8]) -> Result<usize> {
        let part = self.next(buf.len());
        let n = part.length() as usize;
        if let Some(buf) = buf.get(..n) {
            part.copy_from(buf);
        }
        Ok(n)
    }

    fn flush(&mut self) -> Result<()> {
        Ok(())
    }
}
