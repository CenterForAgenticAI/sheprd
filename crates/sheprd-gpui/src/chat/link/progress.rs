//! How far a chat's connection is into what it reads, counted from the bytes
//! themselves: a frame starts with its length, so a large one (a
//! conversation, a picture) has a known end while it is still arriving.

use std::{
    io::Read,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

/// What a connection has read, shared with the window that polls it.
#[derive(Debug, Default)]
pub(super) struct Progress {
    bytes: AtomicU64,
    received: AtomicU64,
    total: AtomicU64,
}

/// One look at a [`Progress`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reading {
    /// Everything read since the connection opened.
    pub(crate) bytes: u64,
    /// How much of the frame now arriving is here, of [`Self::total`].
    pub(crate) received: u64,
    /// The frame's length, or 0 between frames.
    pub(crate) total: u64,
}

impl Progress {
    pub(super) fn reading(&self) -> Reading {
        let total = self.total.load(Ordering::Relaxed);
        Reading {
            bytes: self.bytes.load(Ordering::Relaxed),
            received: self.received.load(Ordering::Relaxed).min(total),
            total,
        }
    }
}

/// Counts the bytes of a framed stream as they are read, for logs and for
/// [`Progress`], without changing how the frames decode.
pub(super) struct CountingReader<R> {
    inner: R,
    pub(super) bytes: u64,
    filled: usize,
    left: u64,
    prefix: [u8; 4],
    progress: Arc<Progress>,
}

impl<R: Read> CountingReader<R> {
    pub(super) fn new(inner: R, progress: Arc<Progress>) -> Self {
        Self {
            inner,
            bytes: 0,
            filled: 0,
            left: 0,
            prefix: [0; 4],
            progress,
        }
    }

    fn count(&mut self, mut read: &[u8]) {
        self.bytes = self.bytes.saturating_add(read.len() as u64);
        self.progress.bytes.store(self.bytes, Ordering::Relaxed);
        while !read.is_empty() {
            if self.left == 0 {
                let taken = read.len().min(self.prefix.len() - self.filled);
                self.prefix[self.filled..self.filled + taken].copy_from_slice(&read[..taken]);
                self.filled += taken;
                read = &read[taken..];
                if self.filled == self.prefix.len() {
                    self.filled = 0;
                    self.left = u64::from(u32::from_le_bytes(self.prefix));
                    self.progress.received.store(0, Ordering::Relaxed);
                    self.progress.total.store(self.left, Ordering::Relaxed);
                }
                continue;
            }
            let taken = read
                .len()
                .min(usize::try_from(self.left).unwrap_or(usize::MAX));
            self.left -= taken as u64;
            read = &read[taken..];
            if self.left == 0 {
                self.progress.total.store(0, Ordering::Relaxed);
                self.progress.received.store(0, Ordering::Relaxed);
            } else {
                self.progress
                    .received
                    .fetch_add(taken as u64, Ordering::Relaxed);
            }
        }
    }
}

impl<R: Read> Read for CountingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let read = self.inner.read(buf)?;
        self.count(&buf[..read]);
        Ok(read)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_reports_how_much_of_it_arrived() {
        let mut stream = Vec::new();
        for len in [3_u32, 10] {
            stream.extend_from_slice(&len.to_le_bytes());
            stream.extend(std::iter::repeat_n(b'x', len as usize));
        }
        let progress = Arc::new(Progress::default());
        let mut reader = CountingReader::new(stream.as_slice(), Arc::clone(&progress));
        let mut at = |count: usize| {
            reader.read_exact(&mut vec![0; count]).unwrap();
            let Reading {
                bytes,
                received,
                total,
            } = progress.reading();
            (bytes, received, total)
        };
        assert_eq!(at(2), (2, 0, 0), "half a length");
        assert_eq!(at(3), (5, 1, 3));
        // One read may end a frame and begin the next.
        assert_eq!(at(10), (15, 4, 10));
        assert_eq!(at(6), (21, 0, 0), "between frames");
    }
}
