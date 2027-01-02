// Added by FireCraft (2027-01-02): see vendor/README.md.
//! All matches of a block, found once. Every run over the block needs them, and the search for them (long hash
//! chains) took most of the time in pictures where there are more than the eight per position that the
//! cache before this one held.

use alloc::vec::Vec;

use crate::{
    hash::ZopfliHash,
    lz77::find_longest_match_loop,
    util::{ZOPFLI_MAX_MATCH, ZOPFLI_MIN_MATCH, ZOPFLI_WINDOW_MASK, ZOPFLI_WINDOW_SIZE},
};

/// The nearest match for lengths up to `length` (from the one after the previous step's).
#[derive(Clone, Copy)]
pub struct Step {
    pub length: u16,
    pub dist: u16,
}

pub struct Matches {
    instart: usize,
    /// Where each position's steps begin, and the end of the last one's.
    starts: Vec<u32>,
    steps: Vec<Step>,
    /// How often the byte at each position is repeated after it.
    same: Vec<u16>,
}

impl Matches {
    /// Of `in_data` from `instart` to `inend`, with what's before as a dictionary and nothing after.
    pub fn new(in_data: &[u8], instart: usize, inend: usize) -> Self {
        let size = inend - instart;
        let mut made = Self::empty(instart, size, size * 2);
        made.search(in_data, instart, inend);
        made
    }

    /// The same as `new`, out of those of a larger part of the data. What comes after `inend` only makes a difference
    /// where a match or a repeated byte might go on beyond it: only these positions are searched again.
    pub fn part(&self, in_data: &[u8], instart: usize, inend: usize) -> Self {
        let mut again = inend.saturating_sub(ZOPFLI_MAX_MATCH).max(instart);
        while again > instart && again + usize::from(self.same(again - 1)) >= inend {
            again -= 1;
        }
        let (a, b) = (instart - self.instart, again - self.instart);
        let (first, last) = (self.starts[a], self.starts[b]);
        let mut made = Self::empty(instart, inend - instart, (last - first) as usize + 1000);
        made.starts.extend(self.starts[a + 1..=b].iter().map(|s| s - first));
        made.steps.extend_from_slice(&self.steps[first as usize..last as usize]);
        made.same.extend_from_slice(&self.same[a..b]);
        made.search(in_data, again, inend);
        made
    }

    fn empty(instart: usize, size: usize, steps: usize) -> Self {
        let mut starts = Vec::with_capacity(size + 1);
        starts.push(0);
        Self { instart, starts, steps: Vec::with_capacity(steps), same: Vec::with_capacity(size) }
    }

    fn search(&mut self, in_data: &[u8], start: usize, end: usize) {
        if start == end {
            return;
        }
        let windowstart = start.saturating_sub(ZOPFLI_WINDOW_SIZE);
        let arr = &in_data[..end];
        let mut h = ZopfliHash::new();
        h.warmup(arr, windowstart, end);
        for i in windowstart..start {
            h.update(arr, i);
        }
        for pos in start..end {
            h.update(arr, pos);
            self.same.push(h.same[pos & ZOPFLI_WINDOW_MASK]);
            if end - pos >= ZOPFLI_MIN_MATCH {
                let first = self.steps.len();
                find_longest_match_loop(&h, arr, pos, ZOPFLI_MAX_MATCH.min(end - pos), &mut self.steps);
                // Lengths below the minimum are of no use.
                if self.steps[first..].last().is_some_and(|s| usize::from(s.length) < ZOPFLI_MIN_MATCH) {
                    self.steps.truncate(first);
                }
            }
            self.starts.push(self.steps.len() as u32);
        }
    }

    pub fn at(&self, pos: usize) -> &[Step] {
        let i = pos - self.instart;
        &self.steps[self.starts[i] as usize..self.starts[i + 1] as usize]
    }

    /// The longest match: its length and distance (0, 0: none).
    pub fn longest(&self, pos: usize) -> (u16, u16) {
        self.at(pos).last().map_or((0, 0), |s| (s.length, s.dist))
    }

    /// The distance of the nearest match of this length.
    pub fn dist(&self, pos: usize, length: u16) -> u16 {
        self.at(pos).iter().find(|s| s.length >= length).map_or(0, |s| s.dist)
    }

    pub fn same(&self, pos: usize) -> u16 {
        self.same[pos - self.instart]
    }
}
