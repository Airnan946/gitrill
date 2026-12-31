//! Full object IDs for unfiltered history only. Path batches keep their
//! text representation: the batch size also limits the paths per command.
use super::*;

struct IdBlock(Vec<u8>);

impl Drop for IdBlock {
    fn drop(&mut self) {
        LIVE_BYTES.fetch_sub(self.0.capacity(), Ordering::Relaxed);
    }
}

#[derive(Default, Clone)]
pub(super) struct Ids {
    blocks: Vec<Arc<IdBlock>>,
    width: usize,
    pub(super) len: usize,
    pub(super) limited: bool,
}

pub(super) fn capacity(blocks: usize, width: usize) -> usize {
    blocks * (BLOCK_BYTES / width)
}

fn nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

impl Ids {
    pub(super) fn read(
        git: &Git,
        repo: &RepoInfo,
        start: usize,
        blocks: usize,
    ) -> Result<Option<Self>, GitError> {
        let mut ids = Self::default();
        let max = capacity(blocks, 20);
        let mut valid = true;
        let result = order::walk(git, repo, start, max).visit_lines(|id| {
            valid = ids.push(id).is_some();
            ids.limited = valid && ids.len == capacity(blocks, ids.width);
            if valid && (!ids.limited || ids.len == max) {
                ControlFlow::Continue(())
            } else {
                ControlFlow::Break(())
            }
        })?;
        Ok((result.success && valid).then_some(ids))
    }

    fn push(&mut self, id: &str) -> Option<()> {
        if !matches!(id.len(), 40 | 64) || (self.width > 0 && id.len() != 2 * self.width) {
            return None;
        }
        let mut decoded = [0; 32];
        for (out, pair) in decoded.iter_mut().zip(id.as_bytes().as_chunks::<2>().0) {
            *out = nibble(pair[0])? * 16 + nibble(pair[1])?;
        }
        self.width = id.len() / 2;
        if self.len.is_multiple_of(BLOCK_BYTES / self.width) {
            reserve_bytes(BLOCK_BYTES)?;
            self.blocks
                .push(Arc::new(IdBlock(Vec::with_capacity(BLOCK_BYTES))));
        }
        Arc::get_mut(self.blocks.last_mut()?)?
            .0
            .extend_from_slice(&decoded[..self.width]);
        self.len += 1;
        Some(())
    }

    pub(super) fn block_count(&self) -> usize {
        self.blocks.len()
    }
    pub(super) fn remaining_in(&self, blocks: usize) -> usize {
        capacity(blocks, self.width)
    }

    pub(super) fn bytes(&self) -> usize {
        self.blocks.len() * BLOCK_BYTES
    }

    // Drop only whole blocks. Existing views may still own the old order.
    pub(super) fn tail(&self, keep: usize) -> Self {
        let remove = self.blocks.len().saturating_sub(keep);
        Self {
            blocks: self.blocks[remove..].to_vec(),
            width: self.width,
            len: self.len - capacity(remove, self.width),
            limited: self.limited,
        }
    }

    pub(super) fn range(&self, start: usize, limit: usize) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let end = self.len.min(start.saturating_add(limit));
        if start >= end {
            return String::new();
        }
        let rows = BLOCK_BYTES / self.width;
        let mut output = Vec::with_capacity((end - start) * (self.width * 2 + 1));
        for pos in start..end {
            let offset = pos % rows * self.width;
            for &b in &self.blocks[pos / rows].0[offset..offset + self.width] {
                output.push(HEX[(b >> 4) as usize]);
                output.push(HEX[(b & 15) as usize]);
            }
            output.push(b'\n');
        }
        String::from_utf8(output).expect("hex digits and newlines")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packed_order_releases_consumed_blocks_and_round_trips_full_ids() {
        let _guard = super::super::tests::SERIAL.lock().unwrap();
        for width in [20, 32] {
            let mut ids = Ids::default();
            for bad in ["--all", &"g".repeat(width * 2), &"é".repeat(width)] {
                assert!(ids.push(bad).is_none());
            }
            let rows = capacity(1, width);
            let a = "Fe".repeat(width);
            let b = "09".repeat(width);
            for _ in 0..rows {
                ids.push(&a).unwrap();
            }
            assert!(ids.push(&"0".repeat(104 - 2 * width)).is_none());
            ids.push(&b).unwrap();
            assert_eq!(ids.bytes(), 2 * BLOCK_BYTES);
            assert_eq!(
                ids.range(rows - 1, 3),
                format!("{}\n{b}\n", a.to_lowercase())
            );
            let tail = ids.tail(1);
            assert_eq!(tail.len, 1);
            assert_eq!(tail.range(0, 2), format!("{b}\n"));
            assert!(tail.range(1, 1).is_empty());
            assert_eq!(LIVE_BYTES.load(Ordering::Relaxed), 2 * BLOCK_BYTES);
            drop(ids);
            assert_eq!(LIVE_BYTES.load(Ordering::Relaxed), BLOCK_BYTES);
        }
        assert_eq!(LIVE_BYTES.load(Ordering::Relaxed), 0);
    }
}
