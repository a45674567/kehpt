//! Share only fresh measurements within this cull. A cached result from
//! another path, an embedding, or a decision must never enter this table.
use crate::variation::Signature;
use image::RgbImage;
use sha2::{Digest, Sha256};
use std::{
    collections::{hash_map::Entry, HashMap, HashSet},
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    },
};

/// Identify repeated originals independently of scoring, folders and burst
/// boundaries. The first position is an opaque ID valid only for this run.
pub(super) fn groups<'p, 's>(
    originals: impl Iterator<Item = (&'p Path, &'s str)>,
) -> HashMap<&'p Path, usize> {
    let mut first = HashMap::new();
    let mut sets = HashMap::new();
    for (index, (path, sha)) in originals.enumerate() {
        match first.entry(sha) {
            Entry::Vacant(v) => {
                v.insert((path, index + 1));
            }
            Entry::Occupied(e) => {
                let (prior, id) = *e.get();
                sets.insert(prior, id);
                sets.insert(path, id);
            }
        }
    }
    sets
}

type Measurements = (u64, [f64; 10], Option<Signature>);
type Previews = HashMap<[u8; 32], Measurements>;

#[derive(Default)]
pub(super) struct ExactCopies<'a> {
    sources: HashMap<&'a str, Mutex<Previews>>,
    reused: AtomicUsize,
}

impl<'a> ExactCopies<'a> {
    pub(super) fn new(pending: impl Iterator<Item = &'a str>) -> Self {
        let mut seen = HashSet::new();
        let mut copies = Self::default();
        for sha in pending {
            if !seen.insert(sha) {
                copies.sources.entry(sha).or_default();
            }
        }
        copies
    }

    pub(super) fn measure(
        &self,
        sha: &str,
        image: RgbImage,
        compute: impl FnOnce(RgbImage) -> Measurements,
    ) -> Measurements {
        let Some(source) = self.sources.get(sha) else {
            return compute(image);
        };
        // Preview files are path-specific and may differ even if originals
        // are identical. Check the actual input of the deterministic scorer.
        let pixels: [u8; 32] = Sha256::new()
            .chain_update(image.width().to_le_bytes())
            .chain_update(image.height().to_le_bytes())
            .chain_update(image.as_raw())
            .finalize()
            .into();
        // Only workers for the same original can contend. The measurement
        // runs synchronously, without decoding, disk I/O or nested workers.
        let mut variants = source.lock().unwrap_or_else(|e| e.into_inner());
        match variants.entry(pixels) {
            Entry::Occupied(entry) => {
                self.reused.fetch_add(1, Ordering::Relaxed);
                entry.get().clone()
            }
            Entry::Vacant(entry) => {
                let measured = compute(image);
                entry.insert(measured.clone());
                measured
            }
        }
    }

    pub(super) fn shared_scores(&self) -> usize {
        self.reused.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rayon::prelude::*;

    #[test]
    fn concurrent_copies_score_once_per_original_and_exact_preview() {
        let copies = ExactCopies::new(["a", "a", "b", "b", "c"].into_iter());
        assert_eq!(copies.sources.len(), 2);
        let calls = AtomicUsize::new(0);
        let run = |i: usize| {
            let (source, w, h, value) = match i % 4 {
                0 => ("a", 4, 3, 8),
                1 => ("a", 3, 4, 8),
                2 => ("a", 4, 3, 9),
                _ => ("b", 4, 3, 8),
            };
            let im = RgbImage::from_pixel(w, h, image::Rgb([value; 3]));
            let measured = copies.measure(source, im, |image| {
                calls.fetch_add(1, Ordering::Relaxed);
                let score = f64::from(image[(0, 0)][0]);
                (
                    u64::from(image.width()),
                    [score; 10],
                    Some(Signature::measure(&image)),
                )
            });
            assert_eq!(measured.0, u64::from(w));
            assert_eq!(measured.1, [f64::from(value); 10]);
            assert!(measured.2.is_some());
        };
        rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .build()
            .unwrap()
            .install(|| {
                (0..128).into_par_iter().for_each(run);
            });
        assert_eq!(calls.load(Ordering::Relaxed), 4);
        assert_eq!(copies.shared_scores(), 124);
    }
}
