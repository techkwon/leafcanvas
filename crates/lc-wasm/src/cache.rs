//! Block read cache for sources whose every read has a high fixed cost.
//! A browser worker reads the file through `FileReaderSync`; opening a large
//! document issues over a thousand small reads, so each one is served from a
//! block read once. Large reads (media) bypass the cache. The file is never
//! loaded whole; at most `CACHE_BYTES` of it is kept.
use lc_container::{ByteSource, Error, Result};
use std::cell::{Cell, RefCell};

pub const BLOCK: u64 = 32 * 1024;
/// Cached file bytes kept at most.
pub const CACHE_BYTES: u64 = 8 * 1024 * 1024;
/// Reads at least this long go straight to the source and are not cached.
const DIRECT: usize = 256 * 1024;
// A single browser read stages at most 2 MiB with the standard block size.
const PREFETCH_BLOCKS: usize = 64;

pub struct BlockCache<S> {
    inner: S,
    len: u64,
    block: u64,
    capacity: usize,
    next_sequential_block: Cell<Option<u64>>,
    /// Least recently used first.
    blocks: RefCell<Vec<(u64, Vec<u8>)>>,
}

impl<S: ByteSource> BlockCache<S> {
    pub fn new(inner: S) -> Result<Self> {
        Self::with_block(inner, BLOCK)
    }
    pub fn with_block(inner: S, block: u64) -> Result<Self> {
        if block == 0 || block > CACHE_BYTES {
            return Err(Error::Limit);
        }
        let len = inner.len()?;
        Ok(Self {
            inner,
            len,
            block,
            capacity: (CACHE_BYTES / block) as usize,
            next_sequential_block: Cell::new(None),
            blocks: RefCell::new(Vec::new()),
        })
    }

    fn load_block(&self, index: u64, blocks: &mut Vec<(u64, Vec<u8>)>) -> Result<Vec<u8>> {
        let start = index * self.block;
        let remaining = self.len - start;
        let length = remaining.min(self.block) as usize;
        let following = index + 1;
        if self.block == BLOCK && self.next_sequential_block.get() == Some(index) {
            let ahead = (1..=2)
                .take_while(|&distance| {
                    remaining > distance * self.block
                        && !blocks.iter().any(|(cached, _)| *cached == index + distance)
                })
                .count() as u64;
            if ahead > 0 {
                let mut window = vec![0; remaining.min((1 + ahead) * self.block) as usize];
                if self.inner.read_at(start, &mut window).is_ok() {
                    for (slot, block) in window[length..].chunks(length).enumerate() {
                        self.insert_block(blocks, following + slot as u64, block.to_vec());
                    }
                    self.next_sequential_block.set(Some(following + ahead));
                    return Ok(window[..length].to_vec());
                }
                // A speculative read must not affect a still-readable requested block.
            }
        }
        let mut data = vec![0; length];
        self.inner.read_at(start, &mut data)?;
        self.next_sequential_block.set(Some(following));
        Ok(data)
    }

    fn insert_block(&self, blocks: &mut Vec<(u64, Vec<u8>)>, index: u64, data: Vec<u8>) {
        if blocks.len() >= self.capacity {
            blocks.remove(0);
        }
        blocks.push((index, data));
    }
}

impl<S: ByteSource> ByteSource for BlockCache<S> {
    fn len(&self) -> Result<u64> {
        Ok(self.len)
    }
    fn prefetch(&self, ranges: &mut dyn Iterator<Item = (u64, usize)>) {
        let limit = self.capacity.min(PREFETCH_BLOCKS);
        let mut blocks = self.blocks.borrow_mut();
        let mut wanted = Vec::new();
        'hints: for (start, len) in ranges {
            if len >= DIRECT {
                continue;
            }
            let end = start.saturating_add(len as u64).min(self.len);
            if start >= end {
                continue;
            }
            for index in start / self.block..=(end - 1) / self.block {
                if !wanted.contains(&index) && !blocks.iter().any(|(cached, _)| *cached == index) {
                    wanted.push(index);
                    if wanted.len() == limit {
                        break 'hints;
                    }
                }
            }
        }
        if wanted.len() < 2 {
            return;
        }
        let mut reads = Vec::<(u64, usize)>::new();
        let mut total = 0;
        for &index in &wanted {
            let offset = index * self.block;
            let len = (self.len - offset).min(self.block) as usize;
            total += len;
            if let Some((start, length)) = reads.last_mut()
                && *start + *length as u64 == offset
            {
                *length += len;
            } else {
                reads.push((offset, len));
            }
        }
        let mut buffer = vec![0; total];
        if self.inner.read_ranges(&reads, &mut buffer).is_err() {
            return;
        }
        let mut cursor = 0;
        for index in wanted {
            let len = (self.len - index * self.block).min(self.block) as usize;
            self.insert_block(&mut blocks, index, buffer[cursor..cursor + len].to_vec());
            cursor += len;
        }
    }
    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<()> {
        let end = offset
            .checked_add(buffer.len() as u64)
            .ok_or(Error::Limit)?;
        if end > self.len {
            return Err(Error::Corrupt("파일 범위 초과"));
        }
        if buffer.len() >= DIRECT {
            self.next_sequential_block.set(None);
            return self.inner.read_at(offset, buffer);
        }
        let mut blocks = self.blocks.borrow_mut();
        let mut done = 0;
        while done < buffer.len() {
            let position = offset + done as u64;
            let index = position / self.block;
            let within = (position - index * self.block) as usize;
            if let Some(found) = blocks.iter().position(|(i, _)| *i == index) {
                let block = blocks.remove(found);
                blocks.push(block);
            } else {
                let data = self.load_block(index, &mut blocks)?;
                self.insert_block(&mut blocks, index, data);
            }
            let data = &blocks.last().ok_or(Error::Corrupt("캐시 오류"))?.1;
            let count = (data.len() - within).min(buffer.len() - done);
            buffer[done..done + count].copy_from_slice(&data[within..within + count]);
            done += count;
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Counting {
        bytes: Vec<u8>,
        reads: Cell<usize>,
        batches: Cell<usize>,
        max_read: usize,
    }
    impl ByteSource for Counting {
        fn len(&self) -> Result<u64> {
            Ok(self.bytes.len() as u64)
        }
        fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<()> {
            self.reads.set(self.reads.get() + 1);
            if buffer.len() > self.max_read {
                return Err(Error::Corrupt("읽기 한도"));
            }
            let start = offset as usize;
            let slice = self
                .bytes
                .get(start..start + buffer.len())
                .ok_or(Error::Corrupt("범위"))?;
            buffer.copy_from_slice(slice);
            Ok(())
        }
        fn read_ranges(&self, ranges: &[(u64, usize)], buffer: &mut [u8]) -> Result<()> {
            self.batches.set(self.batches.get() + 1);
            if buffer.len() > self.max_read {
                return Err(Error::Corrupt("읽기 한도"));
            }
            self.bytes.read_ranges(ranges, buffer)
        }
    }
    fn source(len: usize) -> Counting {
        Counting {
            bytes: (0..len).map(|i| (i * 7 + i / 251) as u8).collect(),
            reads: Cell::new(0),
            batches: Cell::new(0),
            max_read: usize::MAX,
        }
    }

    #[test]
    fn warms_scattered_header_blocks_with_one_batch() {
        let cache = BlockCache::new(source(BLOCK as usize * 9 + 7)).unwrap();
        let hints = [(BLOCK - 4, 8), (4 * BLOCK, 2), (9 * BLOCK + 5, 2)];
        cache.prefetch(&mut hints.into_iter());
        assert_eq!(cache.inner.batches.get(), 1);
        assert_eq!(cache.blocks.borrow().len(), 4);
        for (offset, len) in hints {
            let mut bytes = vec![0; len];
            cache.read_at(offset, &mut bytes).unwrap();
            assert_eq!(
                bytes,
                cache.inner.bytes[offset as usize..offset as usize + len]
            );
        }
        assert_eq!(cache.inner.reads.get(), 0);
    }

    #[test]
    fn prefetches_sixty_four_scattered_blocks_in_one_read() {
        let cache = BlockCache::new(source((130 * BLOCK) as usize)).unwrap();
        let mut hints = (0..65).map(|i| (i * 2 * BLOCK, 1));
        cache.prefetch(&mut hints);
        assert_eq!(cache.inner.batches.get(), 1);
        assert_eq!(cache.blocks.borrow().len(), 64);

        let mut byte = [0];
        let last_prefetched = 126 * BLOCK;
        cache.read_at(last_prefetched, &mut byte).unwrap();
        assert_eq!(byte[0], cache.inner.bytes[last_prefetched as usize]);
        assert_eq!(cache.inner.reads.get(), 0);

        let uncached = 128 * BLOCK;
        cache.read_at(uncached, &mut byte).unwrap();
        assert_eq!(byte[0], cache.inner.bytes[uncached as usize]);
        assert_eq!(cache.inner.reads.get(), 1);
    }

    #[test]
    fn a_failed_batch_does_not_add_blocks_or_prevent_normal_reads() {
        let cache = BlockCache::new(Counting {
            max_read: BLOCK as usize,
            ..source(BLOCK as usize * 6)
        })
        .unwrap();
        cache.prefetch(&mut [(0, 30), (4 * BLOCK, 30)].into_iter());
        assert_eq!(cache.inner.batches.get(), 1);
        assert!(cache.blocks.borrow().is_empty());
        let mut bytes = [0; 30];
        cache.read_at(4 * BLOCK, &mut bytes).unwrap();
        assert_eq!(
            bytes,
            cache.inner.bytes[4 * BLOCK as usize..4 * BLOCK as usize + 30]
        );
    }

    #[test]
    fn leaves_direct_reads_out_of_small_range_batches() {
        let cache = BlockCache::new(source(BLOCK as usize * 14)).unwrap();
        let hints = [(0, DIRECT), (10 * BLOCK, 30), (12 * BLOCK, 30)];
        cache.prefetch(&mut hints.into_iter());
        assert_eq!(cache.inner.batches.get(), 1);
        assert_eq!(cache.blocks.borrow().len(), 2);
        let mut bytes = vec![0; DIRECT];
        cache.read_at(0, &mut bytes).unwrap();
        assert_eq!(cache.inner.reads.get(), 1);
        assert_eq!(bytes, cache.inner.bytes[..DIRECT]);
    }

    #[test]
    fn matches_direct_reads_across_boundaries_and_end() {
        let len = DIRECT + BLOCK as usize * 2 + 1234;
        let expected = source(len).bytes;
        let cache = BlockCache::new(source(len)).unwrap();
        let cases = [
            (0, 10),
            (BLOCK - 5, 10),
            (BLOCK * 2 - 1, BLOCK as usize + 2),
            (len as u64 - 7, 7),
            (len as u64, 0),
            (100, DIRECT),
        ];
        for (offset, size) in cases {
            let mut buffer = vec![0; size];
            cache.read_at(offset, &mut buffer).unwrap();
            assert_eq!(buffer, expected[offset as usize..offset as usize + size]);
        }
        let mut one = [0; 1];
        assert!(cache.read_at(len as u64, &mut one).is_err());
        assert!(cache.read_at(u64::MAX, &mut one).is_err());
        assert!(BlockCache::with_block(source(10), 0).is_err());
    }

    #[test]
    fn small_reads_in_one_block_read_the_source_once() {
        let cache = BlockCache::new(source(BLOCK as usize * 2)).unwrap();
        let mut buffer = [0; 30];
        for offset in (0..BLOCK - 30).step_by(97) {
            cache.read_at(offset, &mut buffer).unwrap();
        }
        assert_eq!(cache.inner.reads.get(), 1);
    }

    #[test]
    fn evicts_least_recently_used_block() {
        let capacity = (CACHE_BYTES / BLOCK) as usize;
        let cache = BlockCache::new(source(BLOCK as usize * (capacity + 2))).unwrap();
        let mut buffer = [0; 1];
        for index in (0..=capacity as u64).rev() {
            cache.read_at(index * BLOCK, &mut buffer).unwrap();
        }
        assert_eq!(cache.blocks.borrow().len(), capacity);
        let before = cache.inner.reads.get();
        cache.read_at(capacity as u64 * BLOCK, &mut buffer).unwrap();
        assert_eq!(cache.inner.reads.get(), before + 1);
        cache.read_at(BLOCK, &mut buffer).unwrap();
        assert_eq!(cache.inner.reads.get(), before + 1);
    }

    #[test]
    fn only_contiguous_misses_read_ahead_and_cache_the_final_partial_block() {
        let len = (BLOCK * 5 + 7) as usize;
        let cache = BlockCache::new(source(len)).unwrap();
        let mut buffer = [0; 1];
        for (block, calls) in [(0, 1), (2, 2), (3, 3), (4, 3), (5, 3)] {
            let offset = block * BLOCK;
            cache.read_at(offset, &mut buffer).unwrap();
            assert_eq!(buffer[0], cache.inner.bytes[offset as usize]);
            assert_eq!(cache.inner.reads.get(), calls);
        }
    }

    #[test]
    fn failed_read_ahead_falls_back_to_the_requested_block() {
        let mut inner = source((3 * BLOCK) as usize);
        inner.max_read = BLOCK as usize;
        let cache = BlockCache::new(inner).unwrap();
        let mut buffer = [0; 1];
        cache.read_at(0, &mut buffer).unwrap();
        cache.read_at(BLOCK, &mut buffer).unwrap();
        assert_eq!(buffer[0], cache.inner.bytes[BLOCK as usize]);
        assert_eq!(cache.inner.reads.get(), 3);
    }
}
