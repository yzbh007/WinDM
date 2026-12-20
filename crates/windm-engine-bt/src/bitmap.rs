use windm_core::BucketState;

/// Map real BitTorrent piece completion bits into 1..=96 visual buckets per UI_SPEC.md §5.3:
/// - `total_pieces <= 96`: 1:1 mapping
/// - `total_pieces > 96`: proportional sampling into 96 slots
pub fn map_pieces_to_buckets<F>(total_pieces: usize, is_downloading: bool, has_piece: F) -> Vec<BucketState>
where
    F: Fn(usize) -> bool,
{
    if total_pieces == 0 {
        return vec![BucketState::Pending; 8];
    }

    if total_pieces <= 96 {
        let mut out = Vec::with_capacity(total_pieces);
        let mut writing_marked = 0usize;
        for idx in 0..total_pieces {
            if has_piece(idx) {
                out.push(BucketState::Done);
            } else if is_downloading && writing_marked < 3 {
                out.push(BucketState::Writing);
                writing_marked += 1;
            } else {
                out.push(BucketState::Pending);
            }
        }
        return out;
    }

    const SLOTS: usize = 96;
    let mut out = Vec::with_capacity(SLOTS);
    let mut writing_marked = 0usize;

    for slot in 0..SLOTS {
        let start = slot * total_pieces / SLOTS;
        let end = ((slot + 1) * total_pieces / SLOTS).max(start + 1).min(total_pieces);
        let count = end - start;
        let mut done = 0usize;
        for idx in start..end {
            if has_piece(idx) {
                done += 1;
            }
        }

        if done == count {
            out.push(BucketState::Done);
        } else if done > 0 {
            if is_downloading && writing_marked < 4 {
                out.push(BucketState::Writing);
                writing_marked += 1;
            } else {
                out.push(BucketState::Partial);
            }
        } else {
            out.push(BucketState::Pending);
        }
    }

    if is_downloading
        && writing_marked == 0
        && let Some(first_pending) = out.iter_mut().find(|b| **b == BucketState::Pending)
    {
        *first_pending = BucketState::Writing;
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_piece_count_is_one_to_one() {
        let buckets = map_pieces_to_buckets(16, false, |i| i < 8);
        assert_eq!(buckets.len(), 16);
        assert!(buckets[..8].iter().all(|b| *b == BucketState::Done));
        assert!(buckets[8..].iter().all(|b| *b == BucketState::Pending));
    }

    #[test]
    fn large_piece_count_samples_to_96_slots() {
        let buckets = map_pieces_to_buckets(3550, true, |i| i < 1775);
        assert_eq!(buckets.len(), 96);
        assert_eq!(buckets[0], BucketState::Done);
        assert_eq!(buckets[95], BucketState::Pending);
        assert!(buckets.contains(&BucketState::Writing) || buckets.contains(&BucketState::Partial));
    }
}
