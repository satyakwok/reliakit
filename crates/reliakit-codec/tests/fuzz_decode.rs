//! Deterministic in-test fuzzing of the decoders.
//!
//! Random bytes and damaged encodings must never panic, never yield a value
//! over the decode limits, and never yield a value whose encoding differs from
//! the bytes that were consumed.

#![cfg(feature = "alloc")]

use std::collections::{BTreeMap, BTreeSet};

use reliakit_codec::{
    CanonicalDecode, CanonicalEncode, CodecErrorKind, DecodeLimits, decode_from_slice,
    decode_from_slice_with_limits, encode_to_vec,
};

/// Small xorshift generator. Deterministic, so every run tests the same input.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        ((self.next() >> 16) % bound as u64) as usize
    }

    fn byte(&mut self) -> u8 {
        self.next().to_le_bytes()[2]
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.byte()).collect()
    }
}

/// The limits every fuzzed decode runs under. Small, so random input reaches
/// them often.
const MAX_LEN: usize = 12;
const MAX_BYTES: usize = 10;
const MAX_TOTAL_ITEMS: usize = 40;

fn limits() -> DecodeLimits {
    DecodeLimits::new()
        .with_max_len(MAX_LEN)
        .with_max_bytes(MAX_BYTES)
        .with_max_total_items(MAX_TOTAL_ITEMS)
}

/// Checks a decoded value against the limits and returns how many collection
/// items it holds, nested collections included.
trait Audit {
    fn audit(&self) -> usize;
}

macro_rules! audit_leaf {
    ($($ty:ty),+) => {
        $(impl Audit for $ty {
            fn audit(&self) -> usize {
                0
            }
        })+
    };
}

audit_leaf!(u8, u16, u64, bool);

impl Audit for String {
    fn audit(&self) -> usize {
        assert!(self.len() <= MAX_BYTES, "string over max_bytes");
        0
    }
}

fn audit_collection<'a, T: Audit + 'a>(len: usize, items: impl Iterator<Item = &'a T>) -> usize {
    assert!(len <= MAX_LEN, "collection over max_len");
    len + items.map(Audit::audit).sum::<usize>()
}

impl<T: Audit> Audit for Vec<T> {
    fn audit(&self) -> usize {
        audit_collection(self.len(), self.iter())
    }
}

impl<T: Audit> Audit for BTreeSet<T> {
    fn audit(&self) -> usize {
        audit_collection(self.len(), self.iter())
    }
}

impl<K: Audit, V: Audit> Audit for BTreeMap<K, V> {
    fn audit(&self) -> usize {
        audit_collection(self.len(), self.keys()) + self.values().map(Audit::audit).sum::<usize>()
    }
}

impl<T: Audit, const N: usize> Audit for [T; N] {
    fn audit(&self) -> usize {
        self.iter().map(Audit::audit).sum()
    }
}

impl<T: Audit> Audit for Option<T> {
    fn audit(&self) -> usize {
        self.as_ref().map_or(0, Audit::audit)
    }
}

impl<T: Audit, E: Audit> Audit for Result<T, E> {
    fn audit(&self) -> usize {
        match self {
            Ok(value) => value.audit(),
            Err(error) => error.audit(),
        }
    }
}

impl<A: Audit, B: Audit> Audit for (A, B) {
    fn audit(&self) -> usize {
        self.0.audit() + self.1.audit()
    }
}

impl<A: Audit, B: Audit, C: Audit> Audit for (A, B, C) {
    fn audit(&self) -> usize {
        self.0.audit() + self.1.audit() + self.2.audit()
    }
}

/// Decodes `input` as `T` with and without limits and checks every property
/// the decoders promise. Returns whether the limited decode succeeded.
fn probe<T>(input: &[u8]) -> bool
where
    T: CanonicalEncode + CanonicalDecode + Audit + PartialEq + core::fmt::Debug,
{
    let limited = decode_from_slice_with_limits::<T>(input, limits());
    let unlimited = decode_from_slice::<T>(input);

    match (&limited, &unlimited) {
        // Limits only ever reject: a value that passes them is the same value.
        (Ok(with_limits), Ok(without)) => assert_eq!(with_limits, without),
        (Ok(_), Err(error)) => panic!("limits accepted what plain decode rejected: {error}"),
        (Err(error), Ok(_)) => assert_eq!(error.kind(), CodecErrorKind::LimitExceeded),
        (Err(_), Err(error)) => assert_ne!(error.kind(), CodecErrorKind::LimitExceeded),
    }

    if let Ok((value, rest)) = &unlimited {
        // One value, one encoding: the consumed bytes are the encoding.
        assert!(*rest <= input.len());
        let consumed = &input[..input.len() - rest];
        assert_eq!(encode_to_vec(value).unwrap(), consumed);
    }

    match limited {
        Ok((value, _)) => {
            assert!(
                value.audit() <= MAX_TOTAL_ITEMS,
                "value over max_total_items"
            );
            true
        }
        Err(error) => {
            assert!(
                matches!(
                    error.kind(),
                    CodecErrorKind::UnexpectedEof
                        | CodecErrorKind::InvalidValue
                        | CodecErrorKind::LimitExceeded
                ),
                "unexpected error kind: {error:?}"
            );
            false
        }
    }
}

type Blob = Vec<u8>;
type Hashes = Vec<[u8; 4]>;
type Nested = Vec<Vec<u8>>;
type Record = (Vec<u8>, [u8; 3], String);
type Tagged = Option<Result<Vec<[u8; 2]>, Vec<u16>>>;
type Table = BTreeMap<u8, Vec<u8>>;
type Mixed = (BTreeSet<u16>, Vec<[[u8; 2]; 2]>, Vec<bool>);

/// Probes `input` as every fuzzed type and returns how many decoded.
fn probe_all(input: &[u8]) -> usize {
    [
        probe::<Blob>(input),
        probe::<Hashes>(input),
        probe::<Nested>(input),
        probe::<Record>(input),
        probe::<Tagged>(input),
        probe::<Table>(input),
        probe::<Mixed>(input),
        probe::<[u8; 5]>(input),
        probe::<Vec<u64>>(input),
    ]
    .into_iter()
    .filter(|decoded| *decoded)
    .count()
}

/// A count prefix shaped like the ones an attacker would send: mostly small
/// and plausible, sometimes just over a limit, sometimes enormous.
fn count_prefix(rng: &mut Rng) -> [u8; 4] {
    let count = match rng.below(10) {
        0 => u32::MAX,
        1 => u32::MAX - rng.below(4) as u32,
        2 => 1 << (8 * rng.below(4)),
        3 => (MAX_LEN + rng.below(3)) as u32,
        _ => rng.below(6) as u32,
    };
    count.to_le_bytes()
}

#[test]
fn fuzz_random_bytes_never_panic_or_pass_the_limits() {
    let mut rng = Rng(0xd1b5_4a32_d192_ed03);
    let mut decoded = 0;
    for _ in 0..20_000 {
        let mut input = Vec::new();
        for _ in 0..rng.below(5) {
            match rng.below(4) {
                0 => input.extend_from_slice(&count_prefix(&mut rng)),
                1 => input.push(rng.below(3) as u8),
                _ => {
                    let len = rng.below(12);
                    input.extend(rng.bytes(len));
                }
            }
        }
        decoded += probe_all(&input);
    }
    // The generator must reach the success paths, not only the error paths.
    assert!(decoded > 5_000, "only {decoded} inputs decoded");
}

fn random_blob(rng: &mut Rng, max: usize) -> Vec<u8> {
    let len = rng.below(max + 1);
    rng.bytes(len)
}

fn random_text(rng: &mut Rng) -> String {
    (0..rng.below(MAX_BYTES + 1))
        .map(|_| char::from(b'a' + rng.byte() % 26))
        .collect()
}

/// Valid encodings of every fuzzed type, each within the limits.
fn valid_encodings(rng: &mut Rng) -> Vec<Vec<u8>> {
    let blob: Blob = random_blob(rng, MAX_LEN);
    let hashes: Hashes = (0..rng.below(5))
        .map(|_| [(); 4].map(|()| rng.byte()))
        .collect();
    let nested: Nested = (0..rng.below(4)).map(|_| random_blob(rng, 5)).collect();
    let record: Record = (
        random_blob(rng, MAX_LEN),
        [(); 3].map(|()| rng.byte()),
        random_text(rng),
    );
    let tagged: Tagged = match rng.below(3) {
        0 => None,
        1 => Some(Ok((0..rng.below(5))
            .map(|_| [(); 2].map(|()| rng.byte()))
            .collect())),
        _ => Some(Err((0..rng.below(5)).map(|_| rng.next() as u16).collect())),
    };
    let table: Table = (0..rng.below(4))
        .map(|_| (rng.byte(), random_blob(rng, 5)))
        .collect();
    let mixed: Mixed = (
        (0..rng.below(5)).map(|_| rng.next() as u16).collect(),
        (0..rng.below(4))
            .map(|_| [(); 2].map(|()| [(); 2].map(|()| rng.byte())))
            .collect(),
        (0..rng.below(5)).map(|_| rng.next() & 1 == 0).collect(),
    );
    let array: [u8; 5] = [(); 5].map(|()| rng.byte());
    let wide: Vec<u64> = (0..rng.below(5)).map(|_| rng.next()).collect();

    macro_rules! encode_valid {
        ($($value:expr => $ty:ty),+ $(,)?) => {
            vec![$({
                let encoded = encode_to_vec(&$value).unwrap();
                // Every valid encoding decodes under the limits to itself.
                assert_eq!(
                    decode_from_slice_with_limits::<$ty>(&encoded, limits()).unwrap(),
                    ($value, 0)
                );
                assert!(probe::<$ty>(&encoded));
                encoded
            }),+]
        };
    }

    encode_valid![
        blob => Blob,
        hashes => Hashes,
        nested => Nested,
        record => Record,
        tagged => Tagged,
        table => Table,
        mixed => Mixed,
        array => [u8; 5],
        wide => Vec<u64>,
    ]
}

/// Damages a valid encoding the way a faulty or hostile sender would.
fn corrupt(rng: &mut Rng, bytes: &mut Vec<u8>) {
    match rng.below(7) {
        // Flip one bit.
        0 if !bytes.is_empty() => {
            let at = rng.below(bytes.len());
            bytes[at] ^= 1 << rng.below(8);
        }
        // Cut the tail off.
        1 if !bytes.is_empty() => bytes.truncate(rng.below(bytes.len())),
        // Overwrite four bytes with a hostile count.
        2 if bytes.len() >= 4 => {
            let at = rng.below(bytes.len() - 3);
            bytes[at..at + 4].copy_from_slice(&count_prefix(rng));
        }
        // Insert a stray byte.
        3 => {
            let at = rng.below(bytes.len() + 1);
            bytes.insert(at, rng.byte());
        }
        // Drop one byte from the middle.
        4 if !bytes.is_empty() => {
            bytes.remove(rng.below(bytes.len()));
        }
        // Replace the leading count.
        5 if bytes.len() >= 4 => bytes[..4].copy_from_slice(&count_prefix(rng)),
        // Append garbage.
        _ => {
            let len = rng.below(6);
            bytes.extend(rng.bytes(len));
        }
    }
}

#[test]
fn fuzz_corrupted_encodings_never_panic_or_pass_the_limits() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    for _ in 0..600 {
        for mut encoded in valid_encodings(&mut rng) {
            for _ in 0..1 + rng.below(3) {
                corrupt(&mut rng, &mut encoded);
            }
            probe_all(&encoded);
        }
    }
}

#[test]
fn fuzz_every_truncation_of_a_valid_encoding_is_rejected_or_canonical() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for _ in 0..60 {
        for encoded in valid_encodings(&mut rng) {
            for cut in 0..encoded.len() {
                probe_all(&encoded[..cut]);
            }
        }
    }
}
