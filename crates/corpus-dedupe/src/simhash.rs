//! 64-bit SimHash of titles plus a 4x16-bit band index for candidate lookup.

use std::collections::BTreeMap;

/// 64-bit SimHash value.
pub type SimHash64 = u64;

/// Bit-mixing finalizer (splitmix64).
#[must_use]
pub fn mix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

/// SimHash of a canonical text.
#[must_use]
pub fn compute(text: &str) -> SimHash64 {
    let mut weights = [0_i32; 64];
    for token in text.split_whitespace() {
        let hash = mix64(crate::canonical::fnv1a(token));
        for (bit, weight) in weights.iter_mut().enumerate() {
            if (hash >> bit) & 1 == 1 {
                *weight += 1;
            } else {
                *weight -= 1;
            }
        }
    }
    let mut result = 0_u64;
    for (bit, weight) in weights.iter().enumerate() {
        if *weight > 0 {
            result |= 1_u64 << bit;
        }
    }
    result
}

/// Hamming distance between two `SimHash` values.
#[must_use]
pub fn hamming(left: SimHash64, right: SimHash64) -> u32 {
    (left ^ right).count_ones()
}

/// Band index over 4 bands of 16 bits.
#[derive(Debug, Default)]
pub struct SimHashIndex {
    bands: Vec<BTreeMap<u16, Vec<usize>>>,
    entries: Vec<(SimHash64, usize)>,
}

impl SimHashIndex {
    /// Empty index.
    #[must_use]
    pub fn new() -> Self {
        Self {
            bands: (0..4).map(|_| BTreeMap::new()).collect(),
            entries: Vec::new(),
        }
    }

    /// Adds one hash with its record index.
    pub fn insert(&mut self, hash: SimHash64, index: usize) {
        let entry_index = self.entries.len();
        self.entries.push((hash, index));
        for band in 0..4 {
            let shift = u32::try_from(band * 16).unwrap_or(0);
            let key = u16::try_from((hash >> shift) & 0xFFFF).unwrap_or(0);
            if let Some(table) = self.bands.get_mut(band) {
                table.entry(key).or_default().push(entry_index);
            }
        }
    }

    /// Candidates within `threshold` Hamming distance, as record indexes.
    #[must_use]
    pub fn query(&self, hash: SimHash64, threshold: u32) -> Vec<usize> {
        let mut candidates: Vec<usize> = Vec::new();
        for band in 0..4 {
            let shift = u32::try_from(band * 16).unwrap_or(0);
            let key = u16::try_from((hash >> shift) & 0xFFFF).unwrap_or(0);
            if let Some(table) = self.bands.get(band) {
                if let Some(entries) = table.get(&key) {
                    for entry in entries {
                        if let Some((candidate_hash, record)) = self.entries.get(*entry) {
                            if hamming(hash, *candidate_hash) <= threshold {
                                candidates.push(*record);
                            }
                        }
                    }
                }
            }
        }
        candidates.sort_unstable();
        candidates.dedup();
        candidates
    }
}

#[cfg(test)]
mod tests {
    use super::{compute, hamming, SimHashIndex};

    #[test]
    fn identical_text_zero_distance() {
        let a = compute("mole poblano con pollo");
        assert_eq!(hamming(a, a), 0);
    }

    #[test]
    fn similar_titles_are_close() {
        // SimHash over few tokens is a candidate signal, not a decision rule.
        let base = "mole poblano con chile mulato chocolate almendra ajonjoli";
        let a = compute(base);
        let b = compute(&format!("{base} casero"));
        assert!(hamming(a, b) < 20);
    }

    #[test]
    fn index_finds_near_candidates() {
        let mut index = SimHashIndex::new();
        index.insert(compute("mole poblano"), 0);
        index.insert(compute("tiramisu mascarpone cafe"), 1);
        let found = index.query(compute("mole poblano"), 0);
        assert!(found.contains(&0));
        assert!(!found.contains(&1));
    }
}
