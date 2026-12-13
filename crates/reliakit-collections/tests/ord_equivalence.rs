//! Property tests: `BoundedOrdSet` and `BoundedOrdMap` behave like
//! `BoundedSet` and `BoundedMap` on random input.
//!
//! Each case builds both types from the same random vector, then applies the
//! same random operations to both. Every result, including every error, must
//! be equal, and so must the contents, compared in ascending order (the old
//! types keep insertion order, the new ones key order). Keys come from a small
//! range, so duplicates, hits, misses, and both bounds are all common.

#![cfg(feature = "alloc")]

use reliakit_collections::{BoundedMap, BoundedOrdMap, BoundedOrdSet, BoundedSet};

/// Small xorshift generator. Deterministic, so every run tests the same input.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }

    /// A key from `0..16`.
    fn key(&mut self) -> u8 {
        self.below(16) as u8
    }

    /// Up to `MAX + 2` keys, so too few, too many, and duplicates all occur.
    fn keys(&mut self, max: usize) -> Vec<u8> {
        let len = self.below(max as u64 + 3) as usize;
        (0..len).map(|_| self.key()).collect()
    }

    /// A predicate over keys, as a bit mask.
    fn mask(&mut self) -> u16 {
        self.next() as u16
    }
}

fn kept(mask: u16, key: u8) -> bool {
    mask >> (key % 16) & 1 == 1
}

fn sorted<T: Ord + Clone>(items: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut items: Vec<T> = items.into_iter().collect();
    items.sort();
    items
}

/// Runs `cases` random cases for one `MIN`/`MAX`, with `drain` standing in for
/// the operation only `MIN == 0` has.
fn check_sets<const MIN: usize, const MAX: usize>(
    seed: u64,
    cases: usize,
    mut drain: impl FnMut(&mut BoundedSet<u8, MIN, MAX>, &mut BoundedOrdSet<u8, MIN, MAX>),
) {
    let mut rng = Rng(seed);
    for _ in 0..cases {
        let items = rng.keys(MAX);
        let old = BoundedSet::<u8, MIN, MAX>::new(items.clone());
        let new = BoundedOrdSet::<u8, MIN, MAX>::new(items.clone());
        let (mut old, mut new) = match (old, new) {
            (Ok(old), Ok(new)) => (old, new),
            (old, new) => {
                assert_eq!(old.err(), new.err(), "new({items:?})");
                continue;
            }
        };
        for _ in 0..24 {
            let key = rng.key();
            match rng.below(5) {
                0 => assert_eq!(old.insert(key), new.insert(key), "insert({key})"),
                1 => assert_eq!(old.remove(&key), new.remove(&key), "remove({key})"),
                2 => assert_eq!(old.contains(&key), new.contains(&key), "contains({key})"),
                3 => {
                    let mask = rng.mask();
                    assert_eq!(
                        old.retain(|k| kept(mask, *k)),
                        new.retain(|k| kept(mask, *k)),
                        "retain({mask:#06x})"
                    );
                }
                _ => drain(&mut old, &mut new),
            }
            assert_eq!(old.len(), new.len());
            assert_eq!(old.is_empty(), new.is_empty());
            assert_eq!(
                sorted(old.iter().copied()),
                new.iter().copied().collect::<Vec<_>>()
            );
            assert!((MIN..=MAX).contains(&new.len()));
        }
        assert_eq!(
            sorted(old.into_inner()),
            new.into_inner().into_iter().collect::<Vec<_>>()
        );
    }
}

/// Like [`check_sets`], for maps. Values record which operation wrote them, so
/// a replaced or lost value shows up.
fn check_maps<const MIN: usize, const MAX: usize>(
    seed: u64,
    cases: usize,
    mut drain: impl FnMut(&mut BoundedMap<u8, u32, MIN, MAX>, &mut BoundedOrdMap<u8, u32, MIN, MAX>),
) {
    let mut rng = Rng(seed);
    for _ in 0..cases {
        let entries: Vec<(u8, u32)> = rng
            .keys(MAX)
            .into_iter()
            .map(|key| (key, rng.next() as u32))
            .collect();
        let old = BoundedMap::<u8, u32, MIN, MAX>::new(entries.clone());
        let new = BoundedOrdMap::<u8, u32, MIN, MAX>::new(entries.clone());
        let (mut old, mut new) = match (old, new) {
            (Ok(old), Ok(new)) => (old, new),
            (old, new) => {
                assert_eq!(old.err(), new.err(), "new({entries:?})");
                continue;
            }
        };
        for step in 0..24u32 {
            let key = rng.key();
            match rng.below(7) {
                0 => assert_eq!(
                    old.insert(key, step),
                    new.insert(key, step),
                    "insert({key})"
                ),
                1 => assert_eq!(old.remove(&key), new.remove(&key), "remove({key})"),
                2 => assert_eq!(old.get(&key), new.get(&key), "get({key})"),
                3 => {
                    if let Some(value) = old.get_mut(&key) {
                        *value = value.wrapping_add(step);
                    }
                    if let Some(value) = new.get_mut(&key) {
                        *value = value.wrapping_add(step);
                    }
                }
                4 => assert_eq!(old.contains_key(&key), new.contains_key(&key)),
                5 => {
                    let mask = rng.mask();
                    let threshold = rng.next() as u32;
                    let op = |k: &u8, v: &u32| kept(mask, *k) || *v < threshold;
                    assert_eq!(old.retain(op), new.retain(op), "retain({mask:#06x})");
                }
                _ => drain(&mut old, &mut new),
            }
            assert_eq!(old.len(), new.len());
            assert_eq!(old.is_empty(), new.is_empty());
            let entries: Vec<(u8, u32)> = new.iter().map(|(k, v)| (*k, *v)).collect();
            assert_eq!(sorted(old.iter().copied()), entries);
            assert_eq!(
                sorted(old.keys().copied()),
                new.keys().copied().collect::<Vec<_>>()
            );
            let values: Vec<u32> = entries.iter().map(|(_, v)| *v).collect();
            assert_eq!(values, new.values().copied().collect::<Vec<_>>());
            assert!((MIN..=MAX).contains(&new.len()));
        }
        assert_eq!(
            sorted(old.into_inner()),
            new.into_inner().into_iter().collect::<Vec<_>>()
        );
    }
}

/// For bounds with `MIN > 0`, which have no `drain`: one more insert instead.
fn insert_both_sets<const MIN: usize, const MAX: usize>(
    old: &mut BoundedSet<u8, MIN, MAX>,
    new: &mut BoundedOrdSet<u8, MIN, MAX>,
) {
    let key = (old.len() as u8).wrapping_mul(7) % 16;
    assert_eq!(old.insert(key), new.insert(key));
}

fn drain_both_sets<const MAX: usize>(
    old: &mut BoundedSet<u8, 0, MAX>,
    new: &mut BoundedOrdSet<u8, 0, MAX>,
) {
    assert_eq!(sorted(old.drain()), new.drain());
}

fn insert_both_maps<const MIN: usize, const MAX: usize>(
    old: &mut BoundedMap<u8, u32, MIN, MAX>,
    new: &mut BoundedOrdMap<u8, u32, MIN, MAX>,
) {
    let key = (old.len() as u8).wrapping_mul(7) % 16;
    assert_eq!(old.insert(key, 7), new.insert(key, 7));
}

fn drain_both_maps<const MAX: usize>(
    old: &mut BoundedMap<u8, u32, 0, MAX>,
    new: &mut BoundedOrdMap<u8, u32, 0, MAX>,
) {
    assert_eq!(sorted(old.drain()), new.drain());
}

#[test]
fn ord_set_matches_bounded_set() {
    check_sets::<0, 0>(0x9E37_79B9_7F4A_7C15, 500, drain_both_sets);
    check_sets::<0, 4>(0xD1B5_4A32_D192_ED03, 3_000, drain_both_sets);
    check_sets::<0, 16>(0x2545_F491_4F6C_DD1D, 3_000, drain_both_sets);
    check_sets::<2, 6>(0x0123_4567_89AB_CDEF, 3_000, insert_both_sets);
    check_sets::<4, 4>(0x8BAD_F00D_DEAD_BEEF, 3_000, insert_both_sets);
    check_sets::<3, 12>(0x5851_F42D_4C95_7F2D, 3_000, insert_both_sets);
    // Invalid bounds: both reject every vector the same way.
    check_sets::<5, 3>(0x1405_7B7E_F767_814F, 200, insert_both_sets);
}

#[test]
fn ord_map_matches_bounded_map() {
    check_maps::<0, 0>(0x9E37_79B9_7F4A_7C15, 500, drain_both_maps);
    check_maps::<0, 4>(0xD1B5_4A32_D192_ED03, 3_000, drain_both_maps);
    check_maps::<0, 16>(0x2545_F491_4F6C_DD1D, 3_000, drain_both_maps);
    check_maps::<2, 6>(0x0123_4567_89AB_CDEF, 3_000, insert_both_maps);
    check_maps::<4, 4>(0x8BAD_F00D_DEAD_BEEF, 3_000, insert_both_maps);
    check_maps::<3, 12>(0x5851_F42D_4C95_7F2D, 3_000, insert_both_maps);
    check_maps::<5, 3>(0x1405_7B7E_F767_814F, 200, insert_both_maps);
}

#[test]
fn ord_types_accept_large_input_quickly() {
    // 100,000 distinct keys in scrambled order: the old types would compare
    // about five billion pairs here.
    let keys: Vec<u64> = (0..100_000u64)
        .map(|i| i.wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .collect();
    let set = BoundedOrdSet::<u64, 0, 100_000>::new(keys.clone()).unwrap();
    assert_eq!(set.len(), 100_000);
    let map = BoundedOrdMap::<u64, usize, 0, 100_000>::new(keys.iter().copied().zip(0..).collect())
        .unwrap();
    assert!(keys.iter().enumerate().all(|(i, k)| map.get(k) == Some(&i)));

    // A duplicate at the very end is still found.
    let mut dup = keys;
    dup.push(dup[0]);
    assert_eq!(
        BoundedOrdSet::<u64, 0, 100_001>::new(dup).unwrap_err(),
        reliakit_collections::CollectionError::Duplicate
    );
}
