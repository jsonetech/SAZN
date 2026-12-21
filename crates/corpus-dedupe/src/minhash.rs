//! MinHash signatures (128 permutations) and banded LSH index.
//!
//! Hash parameters derive from a fixed seed: never from the clock or from
//! `rand`. Jaccard estimates are integer basis points, so the whole dedupe
//! path stays float-free.

use std::collections::{BTreeMap, BTreeSet};

use crate::simhash::mix64;

/// Number of hash functions per signature.
pub const NUM_HASHES: usize = 128;
/// Number of LSH bands.
pub const NUM_BANDS: usize = 16;
/// Rows per band (128 / 16).
pub const ROWS_PER_BAND: usize = 8;

/// The Mersenne prime used by the universal hash family.
const P: u64 = (1_u64 << 61) - 1;

/// Deterministic MinHash family.
#[derive(Debug, Clone)]
pub struct MinHasher {
    a: Vec<u64>,
    b: Vec<u64>,
}

impl MinHasher {
    /// Builds `k` hash functions from a fixed seed.
    #[must_use]
    pub fn new(k: usize, seed: u64) -> Self {
        let mut a = Vec::with_capacity(k);
        let mut b = Vec::with_capacity(k);
        let mut state = seed;
        for _ in 0..k {
            state = mix64(state);
            a.push((state % P) | 1);
            state = mix64(state);
            b.push(state % P);
        }
        Self { a, b }
    }

    /// Signature of a shingle set.
    #[must_use]
    pub fn signature(&self, shingles: &BTreeSet<u64>) -> Vec<u64> {
        let mut signature = vec![u64::MAX; self.a.len()];
        for shingle in shingles {
            let reduced = shingle % P;
            for (slot, (a, b)) in signature.iter_mut().zip(self.a.iter().zip(self.b.iter())) {
                let value = a.wrapping_mul(reduced).wrapping_add(*b) % P;
                if value < *slot {
                    *slot = value;
                }
            }
        }
        signature
    }
}

/// Estimated Jaccard similarity in basis points (`0..=10_000`).
#[must_use]
pub fn estimate_jaccard_bp(left: &[u64], right: &[u64]) -> u32 {
    let length = left.len().min(right.len());
    if length == 0 {
        return 10_000;
    }
    let equal = left
        .iter()
        .zip(right.iter())
        .filter(|(l, r)| l == r)
        .count();
    let scaled = equal.saturating_mul(10_000);
    u32::try_from(scaled.checked_div(length).unwrap_or(0)).unwrap_or(10_000)
}

/// Exact Jaccard similarity of two sets in basis points.
#[must_use]
pub fn exact_jaccard_bp(left: &BTreeSet<u64>, right: &BTreeSet<u64>) -> u32 {
    let intersection = left.intersection(right).count();
    let union = left.len() + right.len() - intersection;
    if union == 0 {
        return 10_000;
    }
    let scaled = intersection.saturating_mul(10_000);
    u32::try_from(scaled.checked_div(union).unwrap_or(0)).unwrap_or(0)
}

/// Hash of one band of a signature.
#[must_use]
pub fn band_hash(band: &[u64]) -> u64 {
    band.iter().fold(0xcbf2_9ce4_8422_2325_u64, |acc, value| {
        acc.wrapping_mul(0x0000_0100_0000_01b3) ^ mix64(*value)
    })
}

/// Band keys of a signature (`NUM_BANDS` keys of `ROWS_PER_BAND` rows).
#[must_use]
pub fn band_keys(signature: &[u64]) -> Vec<u64> {
    signature.chunks(ROWS_PER_BAND).map(band_hash).collect()
}

/// LSH index: band key -> record indexes.
#[derive(Debug, Default)]
pub struct LshIndex {
    tables: Vec<BTreeMap<u64, Vec<usize>>>,
    signatures: Vec<Vec<u64>>,
}

impl LshIndex {
    /// Empty index.
    #[must_use]
    pub fn new() -> Self {
        Self {
            tables: (0..NUM_BANDS).map(|_| BTreeMap::new()).collect(),
            signatures: Vec::new(),
        }
    }

    /// Adds one signature.
    pub fn insert(&mut self, signature: Vec<u64>, index: usize) {
        for (band, key) in band_keys(&signature).into_iter().enumerate() {
            if let Some(table) = self.tables.get_mut(band) {
                table.entry(key).or_default().push(index);
            }
        }
        self.signatures.push(signature);
    }

    /// Candidate indexes sharing at least one band.
    #[must_use]
    pub fn query(&self, signature: &[u64]) -> BTreeSet<usize> {
        let mut candidates = BTreeSet::new();
        for (band, key) in band_keys(signature).into_iter().enumerate() {
            if let Some(table) = self.tables.get(band) {
                if let Some(entries) = table.get(&key) {
                    candidates.extend(entries.iter().copied());
                }
            }
        }
        candidates
    }

    /// Stored signature by record index.
    #[must_use]
    pub fn signature(&self, index: usize) -> Option<&[u64]> {
        self.signatures.get(index).map(Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{estimate_jaccard_bp, exact_jaccard_bp, LshIndex, MinHasher};

    fn set(items: &[&str]) -> BTreeSet<u64> {
        items
            .iter()
            .map(|item| crate::canonical::fnv1a(item))
            .collect()
    }

    #[test]
    fn identical_sets_have_full_similarity() {
        let hasher = MinHasher::new(128, 7);
        let signature = hasher.signature(&set(&["a", "b", "c"]));
        assert_eq!(estimate_jaccard_bp(&signature, &signature), 10_000);
        assert_eq!(
            exact_jaccard_bp(&set(&["a", "b"]), &set(&["a", "b"])),
            10_000
        );
    }

    #[test]
    fn disjoint_sets_have_low_similarity() {
        let hasher = MinHasher::new(128, 7);
        let left = hasher.signature(&set(&["a", "b", "c"]));
        let right = hasher.signature(&set(&["x", "y", "z"]));
        assert!(estimate_jaccard_bp(&left, &right) < 3_000);
        assert_eq!(exact_jaccard_bp(&set(&["a"]), &set(&["b"])), 0);
    }

    #[test]
    fn lsh_finds_shared_bands() {
        let hasher = MinHasher::new(128, 11);
        let mut index = LshIndex::new();
        let signature = hasher.signature(&set(&["mole", "chile", "chocolate"]));
        index.insert(signature.clone(), 0);
        assert!(index.query(&signature).contains(&0));
        assert!(index.signature(0).is_some());
        assert!(index.signature(9).is_none());
    }
}
