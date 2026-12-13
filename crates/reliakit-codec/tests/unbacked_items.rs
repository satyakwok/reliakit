//! A `Vec` whose items consume no input must not let a short input declare an
//! unbounded amount of work. Without limits, a `SliceReader` accepts at most
//! `DecodeLimits::new().max_total_items()` such items, and every input that
//! decodes under the default limits still decodes without them. Items that
//! consume input decode exactly as before.

#![cfg(feature = "std")]

use reliakit_codec::{
    CanonicalDecode, CanonicalEncode, CodecError, DecodeLimits, DecodeSource, EncodeSink,
    SliceReader, decode_from_slice, decode_from_slice_exact, decode_from_slice_with_limits,
    encode_to_vec,
};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// `Vec` items that consume no input one `SliceReader` accepts.
const BUDGET: usize = 1 << 20;

/// The error for more of them.
const OVER_BUDGET: CodecError =
    CodecError::limit_exceeded("too many collection items that consume no input");

/// Runs `work` on its own thread and fails the test if it has not finished
/// after a few seconds. Fixed code finishes in well under a second; a
/// regression that loops over a hostile count fails here instead of hanging
/// the test run.
fn finishes<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (done, result) = mpsc::channel();
    thread::spawn(move || {
        let _ = done.send(work());
    });
    match result.recv_timeout(Duration::from_secs(5)) {
        Ok(value) => value,
        Err(mpsc::RecvTimeoutError::Timeout) => panic!("decode did not finish within 5 s"),
        Err(mpsc::RecvTimeoutError::Disconnected) => panic!("decode panicked"),
    }
}

/// A `u32` little-endian item count, as the wire format writes it.
fn count(len: usize) -> Vec<u8> {
    u32::try_from(len).unwrap().to_le_bytes().to_vec()
}

/// Handwritten zero-sized type whose encoding is empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Marker;

impl CanonicalEncode for Marker {
    fn encode<W: EncodeSink + ?Sized>(&self, _writer: &mut W) -> Result<(), CodecError> {
        Ok(())
    }
}

impl CanonicalDecode for Marker {
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        // Touch the source so the optimizer cannot fold a loop of these away.
        let _ = core::hint::black_box(reader.remaining_len());
        Ok(Marker)
    }
}

/// Reads one byte when the unread input length is odd and nothing otherwise,
/// so a `Vec` of it mixes items that consume input with items that do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OddByte(Option<u8>);

impl CanonicalDecode for OddByte {
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        match reader.remaining_len() {
            Some(remaining) if remaining % 2 == 1 => u8::decode(reader).map(|b| OddByte(Some(b))),
            _ => Ok(OddByte(None)),
        }
    }
}

#[test]
fn budget_is_the_default_total_item_limit() {
    assert_eq!(BUDGET, DecodeLimits::new().max_total_items());
}

#[test]
fn hostile_zero_width_count_is_rejected_without_looping() {
    let hostile = [0xff; 4];
    assert_eq!(
        finishes(move || decode_from_slice::<Vec<[u8; 0]>>(&hostile)).unwrap_err(),
        OVER_BUDGET
    );
    assert_eq!(
        finishes(move || decode_from_slice_exact::<Vec<[u8; 0]>>(&hostile)).unwrap_err(),
        OVER_BUDGET
    );
    assert_eq!(
        finishes(move || decode_from_slice::<Vec<Marker>>(&hostile)).unwrap_err(),
        OVER_BUDGET
    );
    assert_eq!(
        finishes(move || decode_from_slice::<Vec<[[u8; 0]; 3]>>(&hostile)).unwrap_err(),
        OVER_BUDGET
    );
    // Trailing input does not change the outcome.
    let mut padded = hostile.to_vec();
    padded.extend_from_slice(&[0; 16]);
    assert_eq!(
        finishes(move || decode_from_slice::<Vec<Marker>>(&padded)).unwrap_err(),
        OVER_BUDGET
    );
}

#[test]
fn a_refused_count_bounds_nested_collections_too() {
    // The outer count is refused, and so is the inner one met while the
    // outer items are decoded to find the error.
    let mut nested = vec![0xff; 4];
    nested.extend_from_slice(&[0xff; 4]);
    assert_eq!(
        finishes(move || decode_from_slice::<Vec<Vec<[u8; 0]>>>(&nested)).unwrap_err(),
        OVER_BUDGET
    );
}

#[test]
fn a_refused_count_reports_errors_from_nested_items_as_before() {
    // The outer count is refused. Its first item, a two-item `Vec`, is
    // admitted and decodes; the second item's count runs past the input.
    let mut input = vec![0xff; 4];
    input.extend(count(2));
    assert_eq!(
        finishes(move || decode_from_slice::<Vec<Vec<[u8; 0]>>>(&input)).unwrap_err(),
        CodecError::unexpected_eof()
    );
}

#[test]
fn a_refused_count_keeps_counting_nested_collections() {
    // The outer count is refused. While its items are decoded to find the
    // error, the first inner `Vec` spends the whole budget, so the second
    // one, a single item, is over it.
    let mut input = vec![0xff; 4];
    input.extend(count(BUDGET));
    input.extend(count(1));
    assert_eq!(
        finishes(move || decode_from_slice::<Vec<Vec<[u8; 0]>>>(&input)).unwrap_err(),
        OVER_BUDGET
    );
}

#[test]
fn a_refused_count_decodes_nested_byte_vectors_as_before() {
    // The outer count is refused. Its first item holds more bytes than the
    // budget, which costs nothing, then an invalid bool: that is the error.
    let mut input = vec![0xff; 4];
    input.extend(encode_to_vec(&vec![7u8; BUDGET + 1]).unwrap());
    input.push(2);
    assert_eq!(
        finishes(move || decode_from_slice::<Vec<(Vec<u8>, bool)>>(&input)).unwrap_err(),
        CodecError::invalid_value("invalid bool byte: expected 0x00 or 0x01")
    );
}

#[test]
fn zero_width_items_up_to_the_budget_decode() {
    let at_budget = count(BUDGET);
    let (items, rest) = decode_from_slice::<Vec<[u8; 0]>>(&at_budget).unwrap();
    assert_eq!((items.len(), rest), (BUDGET, 0));

    let over = count(BUDGET + 1);
    assert_eq!(
        finishes(move || decode_from_slice::<Vec<[u8; 0]>>(&over)).unwrap_err(),
        OVER_BUDGET
    );
}

#[test]
fn unread_input_does_not_raise_the_budget() {
    // Ten unread bytes let the count through the first check, but the items
    // consume none of them, so the count is still over the budget.
    let mut input = count(BUDGET);
    input.extend_from_slice(&[0; 10]);
    let (items, rest) = decode_from_slice::<Vec<Marker>>(&input).unwrap();
    assert_eq!((items.len(), rest), (BUDGET, 10));

    for over in [BUDGET + 1, BUDGET + 10, BUDGET + 11] {
        let mut input = count(over);
        input.extend_from_slice(&[0; 10]);
        assert_eq!(
            finishes(move || decode_from_slice::<Vec<Marker>>(&input)).unwrap_err(),
            OVER_BUDGET
        );
    }
}

#[test]
fn only_items_that_consume_no_input_are_counted() {
    // The first item reads the one trailing byte, every later item reads
    // nothing: BUDGET + 1 items are BUDGET input-free ones.
    let mut input = count(BUDGET + 1);
    input.push(7);
    let (items, rest) = decode_from_slice::<Vec<OddByte>>(&input).unwrap();
    assert_eq!(rest, 0);
    assert_eq!(items.len(), BUDGET + 1);
    assert_eq!(items[0], OddByte(Some(7)));
    assert!(items[1..].iter().all(|item| *item == OddByte(None)));

    let mut input = count(BUDGET + 2);
    input.push(7);
    assert_eq!(
        finishes(move || decode_from_slice::<Vec<OddByte>>(&input)).unwrap_err(),
        OVER_BUDGET
    );
}

#[test]
fn the_budget_is_shared_by_nested_collections() {
    let nested = |second: usize| {
        let mut input = count(2);
        input.extend(count(BUDGET / 2));
        input.extend(count(second));
        input
    };
    let last = BUDGET - BUDGET / 2;
    let (value, rest) = decode_from_slice::<Vec<Vec<[u8; 0]>>>(&nested(last)).unwrap();
    assert_eq!(rest, 0);
    assert_eq!(
        value.iter().map(Vec::len).collect::<Vec<_>>(),
        [BUDGET / 2, last]
    );

    let over = nested(last + 1);
    assert_eq!(
        finishes(move || decode_from_slice::<Vec<Vec<[u8; 0]>>>(&over)).unwrap_err(),
        OVER_BUDGET
    );
}

#[test]
fn the_budget_spans_every_value_read_from_one_reader() {
    let input = |second: usize| {
        let mut input = count(BUDGET / 2);
        input.extend(count(second));
        input
    };
    let last = BUDGET - BUDGET / 2;
    let fits = input(last);
    let mut reader = SliceReader::new(&fits);
    assert_eq!(
        Vec::<[u8; 0]>::decode(&mut reader).unwrap().len(),
        BUDGET / 2
    );
    assert_eq!(Vec::<[u8; 0]>::decode(&mut reader).unwrap().len(), last);
    assert!(reader.is_empty());

    let over = input(last + 1);
    let mut reader = SliceReader::new(&over);
    assert_eq!(
        Vec::<[u8; 0]>::decode(&mut reader).unwrap().len(),
        BUDGET / 2
    );
    assert_eq!(
        Vec::<[u8; 0]>::decode(&mut reader).unwrap_err(),
        OVER_BUDGET
    );
}

#[test]
fn items_that_consume_input_spend_no_budget() {
    // More than the budget of bytes and of nested byte vectors, then a full
    // budget of input-free items from the same reader.
    let blob = vec![7u8; 2 * BUDGET];
    let nested: Vec<Vec<u8>> = (0..1_000).map(|i| vec![i as u8; 3_000]).collect();
    let mut input = encode_to_vec(&blob).unwrap();
    input.extend(encode_to_vec(&nested).unwrap());
    input.extend(count(BUDGET));

    let mut reader = SliceReader::new(&input);
    assert_eq!(Vec::<u8>::decode(&mut reader).unwrap(), blob);
    assert_eq!(Vec::<Vec<u8>>::decode(&mut reader).unwrap(), nested);
    assert_eq!(Vec::<[u8; 0]>::decode(&mut reader).unwrap().len(), BUDGET);
    assert!(reader.is_empty());
}

#[test]
fn input_that_decodes_under_default_limits_decodes_without_them() {
    let defaults = DecodeLimits::default();
    let per_vec = defaults.max_len();

    // The largest single collection the defaults allow.
    let single = count(per_vec);
    let limited = decode_from_slice_with_limits::<Vec<[u8; 0]>>(&single, defaults).unwrap();
    assert_eq!(decode_from_slice::<Vec<[u8; 0]>>(&single).unwrap(), limited);

    // Nested collections up to the default total, which is the budget.
    let inner = defaults.max_total_items() / per_vec - 1;
    let mut nested = count(inner);
    for _ in 0..inner {
        nested.extend(count(per_vec));
    }
    let limited = decode_from_slice_with_limits::<Vec<Vec<[u8; 0]>>>(&nested, defaults).unwrap();
    let plain = decode_from_slice::<Vec<Vec<[u8; 0]>>>(&nested).unwrap();
    assert_eq!(plain, limited);
    assert_eq!(plain.0.iter().map(Vec::len).sum::<usize>(), inner * per_vec);
}

#[test]
fn counts_of_items_that_consume_input_fail_as_before() {
    // A count past the input reports what decoding item by item reports.
    let mut hostile = vec![0xff; 4];
    hostile.push(1);
    let truncated = hostile.clone();
    assert_eq!(
        finishes(move || decode_from_slice::<Vec<u8>>(&truncated)).unwrap_err(),
        CodecError::unexpected_eof()
    );
    let truncated = hostile.clone();
    assert_eq!(
        finishes(move || decode_from_slice::<Vec<u16>>(&truncated)).unwrap_err(),
        CodecError::unexpected_eof()
    );
    let truncated = hostile.clone();
    assert_eq!(
        finishes(move || decode_from_slice::<Vec<[u8; 4]>>(&truncated)).unwrap_err(),
        CodecError::unexpected_eof()
    );
    let truncated = hostile.clone();
    assert_eq!(
        finishes(move || decode_from_slice::<Vec<String>>(&truncated)).unwrap_err(),
        CodecError::unexpected_eof()
    );
    let mut invalid = vec![0xff; 4];
    invalid.push(2);
    assert_eq!(
        finishes(move || decode_from_slice::<Vec<bool>>(&invalid)).unwrap_err(),
        CodecError::invalid_value("invalid bool byte: expected 0x00 or 0x01")
    );
}

#[test]
fn decode_limits_are_unchanged() {
    // Under limits the collection limits alone apply, as before: a permissive
    // profile still accepts more input-free items than the plain budget.
    let input = count(BUDGET + 1);
    let permissive = DecodeLimits::permissive();
    let (items, rest) = decode_from_slice_with_limits::<Vec<[u8; 0]>>(&input, permissive).unwrap();
    assert_eq!((items.len(), rest), (BUDGET + 1, 0));

    let hostile = [0xff; 4];
    assert_eq!(
        decode_from_slice_with_limits::<Vec<[u8; 0]>>(&hostile, DecodeLimits::default())
            .unwrap_err(),
        CodecError::limit_exceeded("item count exceeds DecodeLimits::max_len")
    );
}

#[test]
fn encoding_is_unchanged() {
    let items = vec![[0u8; 0]; BUDGET];
    let bytes = encode_to_vec(&items).unwrap();
    assert_eq!(bytes, count(BUDGET));
    assert_eq!(
        decode_from_slice_exact::<Vec<[u8; 0]>>(&bytes).unwrap(),
        items
    );
    assert_eq!(encode_to_vec(&vec![Marker; 3]).unwrap(), [3, 0, 0, 0]);
}
