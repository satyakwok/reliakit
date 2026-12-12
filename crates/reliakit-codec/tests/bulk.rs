//! The bulk byte paths must be invisible on the wire: same bytes, same decoded
//! values, and the same limits as the item-by-item paths they replace.

#![cfg(feature = "alloc")]

use reliakit_codec::{
    CanonicalDecode, CanonicalEncode, CodecError, CodecErrorKind, DecodeLimits, DecodeSource,
    EncodeSink, LimitedReader, SliceReader, decode_from_slice, decode_from_slice_exact,
    decode_from_slice_exact_with_limits, decode_from_slice_with_limits, encode_to_vec,
};

/// Largest single read the byte decoder asks of a source that does not know
/// its unread length.
const READ_CHUNK: usize = 8 * 1024;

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
        (self.next() % bound as u64) as usize
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next().to_le_bytes()[3]).collect()
    }
}

/// A byte that implements only the required trait methods, so every container
/// of it takes the provided item-by-item path. It is the reference the bulk
/// paths are compared against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Byte(u8);

impl CanonicalEncode for Byte {
    fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
        self.0.encode(writer)
    }
}

impl CanonicalDecode for Byte {
    fn decode<R: DecodeSource + ?Sized>(reader: &mut R) -> Result<Self, CodecError> {
        u8::decode(reader).map(Self)
    }
}

fn as_items(bytes: &[u8]) -> Vec<Byte> {
    bytes.iter().copied().map(Byte).collect()
}

fn as_arrays<const N: usize>(bytes: &[u8]) -> Vec<[u8; N]> {
    bytes
        .chunks_exact(N)
        .map(|chunk| <[u8; N]>::try_from(chunk).unwrap())
        .collect()
}

/// Sink that records the size of every write.
#[derive(Default)]
struct RecordingSink {
    bytes: Vec<u8>,
    writes: Vec<usize>,
}

impl EncodeSink for RecordingSink {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), CodecError> {
        self.writes.push(bytes.len());
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }
}

fn writes_of<T: CanonicalEncode + ?Sized>(value: &T) -> Vec<usize> {
    let mut sink = RecordingSink::default();
    value.encode(&mut sink).unwrap();
    assert_eq!(sink.bytes, encode_to_vec(value).unwrap());
    sink.writes
}

/// Source that records the size of every read and never reports its unread
/// length, like a socket or a pipe.
struct Stream<'a> {
    input: &'a [u8],
    reads: Vec<usize>,
}

impl<'a> Stream<'a> {
    fn new(input: &'a [u8]) -> Self {
        Self {
            input,
            reads: Vec::new(),
        }
    }
}

impl DecodeSource for Stream<'_> {
    fn read_exact(&mut self, out: &mut [u8]) -> Result<(), CodecError> {
        self.reads.push(out.len());
        let (head, rest) = self
            .input
            .split_at_checked(out.len())
            .ok_or_else(CodecError::unexpected_eof)?;
        out.copy_from_slice(head);
        self.input = rest;
        Ok(())
    }
}

/// Lengths around every boundary the byte paths care about, plus random ones.
fn lengths(rng: &mut Rng) -> Vec<usize> {
    let mut lengths = vec![
        0,
        1,
        2,
        31,
        32,
        33,
        READ_CHUNK - 1,
        READ_CHUNK,
        READ_CHUNK + 1,
        2 * READ_CHUNK,
        3 * READ_CHUNK + 7,
        70_000,
    ];
    lengths.extend((0..150).map(|_| rng.below(600)));
    lengths
}

#[test]
fn byte_vectors_match_the_item_by_item_path() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    for len in lengths(&mut rng) {
        let bytes = rng.bytes(len);
        let items = as_items(&bytes);

        let mut expected = (len as u32).to_le_bytes().to_vec();
        expected.extend_from_slice(&bytes);

        let encoded = encode_to_vec(&bytes).unwrap();
        assert_eq!(encoded, expected);
        assert_eq!(encode_to_vec(&items).unwrap(), expected);
        assert_eq!(encode_to_vec(bytes.as_slice()).unwrap(), expected);
        assert_eq!(encode_to_vec(items.as_slice()).unwrap(), expected);

        assert_eq!(decode_from_slice_exact::<Vec<u8>>(&encoded).unwrap(), bytes);
        assert_eq!(
            decode_from_slice_exact::<Vec<Byte>>(&encoded).unwrap(),
            items
        );

        let mut stream = Stream::new(&encoded);
        assert_eq!(Vec::<u8>::decode(&mut stream).unwrap(), bytes);
        assert!(stream.input.is_empty());
        let mut stream = Stream::new(&encoded);
        assert_eq!(Vec::<Byte>::decode(&mut stream).unwrap(), items);
    }
}

#[test]
fn byte_arrays_match_the_item_by_item_path() {
    fn check<const N: usize>(rng: &mut Rng) {
        let bytes = rng.bytes(N);
        let array = <[u8; N]>::try_from(bytes.as_slice()).unwrap();
        let items = array.map(Byte);

        // Arrays carry no count: the encoding is the bytes themselves.
        let encoded = encode_to_vec(&array).unwrap();
        assert_eq!(encoded, bytes);
        assert_eq!(encode_to_vec(&items).unwrap(), bytes);
        assert_eq!(decode_from_slice_exact::<[u8; N]>(&encoded).unwrap(), array);
        assert_eq!(
            decode_from_slice_exact::<[Byte; N]>(&encoded).unwrap(),
            items
        );
        let mut stream = Stream::new(&encoded);
        assert_eq!(<[u8; N]>::decode(&mut stream).unwrap(), array);
    }

    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for _ in 0..20 {
        check::<0>(&mut rng);
        check::<1>(&mut rng);
        check::<7>(&mut rng);
        check::<32>(&mut rng);
        check::<33>(&mut rng);
        check::<300>(&mut rng);
    }
}

#[test]
fn vectors_of_byte_arrays_match_the_item_by_item_path() {
    fn check<const N: usize>(rng: &mut Rng, count: usize) {
        let bytes = rng.bytes(count * N);
        let arrays = as_arrays::<N>(&bytes);
        let items: Vec<[Byte; N]> = arrays.iter().map(|array| array.map(Byte)).collect();
        assert_eq!(arrays.len(), count);

        let mut expected = (count as u32).to_le_bytes().to_vec();
        expected.extend_from_slice(&bytes);

        let encoded = encode_to_vec(&arrays).unwrap();
        assert_eq!(encoded, expected);
        assert_eq!(encode_to_vec(&items).unwrap(), expected);
        assert_eq!(encode_to_vec(arrays.as_slice()).unwrap(), expected);
        assert_eq!(
            decode_from_slice_exact::<Vec<[u8; N]>>(&encoded).unwrap(),
            arrays
        );
        assert_eq!(
            decode_from_slice_exact::<Vec<[Byte; N]>>(&encoded).unwrap(),
            items
        );
        let mut stream = Stream::new(&encoded);
        assert_eq!(Vec::<[u8; N]>::decode(&mut stream).unwrap(), arrays);
    }

    let mut rng = Rng(0xd1b5_4a32_d192_ed03);
    for _ in 0..40 {
        let count = rng.below(70);
        check::<1>(&mut rng, count);
        check::<4>(&mut rng, count);
        check::<32>(&mut rng, count);
        check::<65>(&mut rng, count);
    }
    // Enough items to outgrow the initial capacity of the generic decoder.
    check::<32>(&mut rng, 5_000);
}

#[test]
fn nested_byte_containers_match_the_item_by_item_path() {
    let mut rng = Rng(0x0123_4567_89ab_cdef);
    for _ in 0..60 {
        let bulk: Vec<[[u8; 3]; 2]> = (0..rng.below(9))
            .map(|_| [(); 2].map(|()| [(); 3].map(|()| rng.next() as u8)))
            .collect();
        let single: Vec<[[Byte; 3]; 2]> = bulk
            .iter()
            .map(|outer| outer.map(|inner| inner.map(Byte)))
            .collect();
        let encoded = encode_to_vec(&bulk).unwrap();
        assert_eq!(encoded.len(), 4 + 6 * bulk.len());
        assert_eq!(encode_to_vec(&single).unwrap(), encoded);
        assert_eq!(
            decode_from_slice_exact::<Vec<[[u8; 3]; 2]>>(&encoded).unwrap(),
            bulk
        );

        let bulk: Vec<Option<Vec<u8>>> = (0..rng.below(6))
            .map(|_| {
                let len = rng.below(40);
                (rng.next() & 1 == 0).then(|| rng.bytes(len))
            })
            .collect();
        let single: Vec<Option<Vec<Byte>>> = bulk
            .iter()
            .map(|item| item.as_deref().map(as_items))
            .collect();
        let encoded = encode_to_vec(&bulk).unwrap();
        assert_eq!(encode_to_vec(&single).unwrap(), encoded);
        assert_eq!(
            decode_from_slice_exact::<Vec<Option<Vec<u8>>>>(&encoded).unwrap(),
            bulk
        );
        assert_eq!(
            decode_from_slice_exact::<Vec<Option<Vec<Byte>>>>(&encoded).unwrap(),
            single
        );
    }
}

#[test]
fn pinned_byte_container_bytes() {
    assert_eq!(
        encode_to_vec(&vec![0xaau8, 0xbb]).unwrap(),
        [2, 0, 0, 0, 0xaa, 0xbb]
    );
    assert_eq!(encode_to_vec(&Vec::<u8>::new()).unwrap(), [0, 0, 0, 0]);
    assert_eq!(encode_to_vec(&[0xaau8, 0xbb]).unwrap(), [0xaa, 0xbb]);
    assert_eq!(
        encode_to_vec(&vec![[1u8, 2], [3, 4]]).unwrap(),
        [2, 0, 0, 0, 1, 2, 3, 4]
    );
    assert_eq!(
        encode_to_vec(&[[1u16, 2], [3, 4]]).unwrap(),
        [1, 0, 2, 0, 3, 0, 4, 0]
    );
    // A slice encodes exactly like a vector of the same items.
    assert_eq!(
        encode_to_vec(&[0x0102u16, 0x0304][..]).unwrap(),
        [2, 0, 0, 0, 2, 1, 4, 3]
    );
    assert_eq!(
        decode_from_slice_exact::<Vec<u16>>(&encode_to_vec(&[0x0102u16, 0x0304][..]).unwrap())
            .unwrap(),
        [0x0102, 0x0304]
    );
}

#[test]
fn byte_containers_are_written_in_bulk() {
    let bytes = vec![7u8; 1000];
    assert_eq!(writes_of(&bytes), [4, 1000]);
    assert_eq!(writes_of(bytes.as_slice()), [4, 1000]);
    assert_eq!(writes_of(&[7u8; 48]), [48]);
    assert_eq!(writes_of(&vec![[7u8; 32]; 10]), [4, 320]);
    assert_eq!(writes_of(&[[7u8; 4]; 5]), [20]);
    assert_eq!(writes_of(&vec![[[7u8; 4]; 5]; 3]), [4, 60]);

    // Types without an override keep the item-by-item path.
    assert_eq!(writes_of(&vec![Byte(7); 3]), [4, 1, 1, 1]);
    assert_eq!(writes_of(&vec![7u16; 3]), [4, 2, 2, 2]);
    assert_eq!(writes_of(&[Byte(7); 3]), [1, 1, 1]);
}

#[test]
fn byte_containers_are_read_in_bulk() {
    let bytes = vec![7u8; 3 * READ_CHUNK + 9];
    let encoded = encode_to_vec(&bytes).unwrap();

    // A streaming source is read one chunk at a time.
    let mut stream = Stream::new(&encoded);
    assert_eq!(Vec::<u8>::decode(&mut stream).unwrap(), bytes);
    assert_eq!(stream.reads, [4, READ_CHUNK, READ_CHUNK, READ_CHUNK, 9]);

    // An array is a single read, alone or inside a vector.
    let encoded = encode_to_vec(&vec![[7u8; 32]; 3]).unwrap();
    let mut stream = Stream::new(&encoded);
    assert_eq!(
        Vec::<[u8; 32]>::decode(&mut stream).unwrap(),
        [[7u8; 32]; 3]
    );
    assert_eq!(stream.reads, [4, 32, 32, 32]);

    // Types without an override keep the item-by-item path.
    let encoded = encode_to_vec(&vec![Byte(7); 3]).unwrap();
    let mut stream = Stream::new(&encoded);
    assert_eq!(Vec::<Byte>::decode(&mut stream).unwrap(), [Byte(7); 3]);
    assert_eq!(stream.reads, [4, 1, 1, 1]);
    let mut stream = Stream::new(&[7, 7, 7]);
    assert_eq!(<[Byte; 3]>::decode(&mut stream).unwrap(), [Byte(7); 3]);
    assert_eq!(stream.reads, [1, 1, 1]);
}

#[test]
fn decode_vec_and_decode_array_read_items_without_a_count() {
    let mut reader = SliceReader::new(&[1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(u8::decode_vec(&mut reader, 3).unwrap(), [1, 2, 3]);
    assert_eq!(u16::decode_vec(&mut reader, 1).unwrap(), [0x0504]);
    assert_eq!(u8::decode_array::<_, 2>(&mut reader).unwrap(), [6, 7]);
    assert_eq!(reader.remaining(), 0);
    assert_eq!(u8::decode_vec(&mut reader, 0).unwrap(), []);
    assert_eq!(u8::decode_array::<_, 0>(&mut reader).unwrap(), []);

    let mut reader = SliceReader::new(&[1, 0, 2, 0, 3]);
    assert_eq!(u16::decode_array::<_, 2>(&mut reader).unwrap(), [1, 2]);
    assert_eq!(
        u16::decode_array::<_, 1>(&mut reader).unwrap_err(),
        CodecError::unexpected_eof()
    );
    assert_eq!(
        Byte::decode_vec(&mut SliceReader::new(&[1, 2]), 3).unwrap_err(),
        CodecError::unexpected_eof()
    );
}

#[test]
fn every_truncation_of_a_byte_container_is_end_of_input() {
    let bytes: Vec<u8> = (0..40).collect();
    let encoded = encode_to_vec(&bytes).unwrap();
    for cut in 0..encoded.len() {
        let input = &encoded[..cut];
        assert_eq!(
            decode_from_slice::<Vec<u8>>(input).unwrap_err(),
            CodecError::unexpected_eof()
        );
        assert_eq!(
            decode_from_slice::<Vec<[u8; 8]>>(input).unwrap_err(),
            CodecError::unexpected_eof()
        );
        assert_eq!(
            Vec::<u8>::decode(&mut Stream::new(input)).unwrap_err(),
            CodecError::unexpected_eof()
        );
        assert_eq!(
            decode_from_slice::<[u8; 44]>(input).unwrap_err(),
            CodecError::unexpected_eof()
        );
    }
    // Extra bytes are left unread, not swallowed by the bulk read.
    let mut longer = encoded.clone();
    longer.extend_from_slice(&[0xee; 3]);
    assert_eq!(decode_from_slice::<Vec<u8>>(&longer).unwrap(), (bytes, 3));
}

fn limit_exceeded<T>(result: Result<T, CodecError>) -> bool {
    matches!(result, Err(error) if error.kind() == CodecErrorKind::LimitExceeded)
}

#[test]
fn large_byte_buffer_honors_max_len_exactly() {
    const MIB: usize = 1 << 20;
    let bytes = vec![0x5au8; MIB];
    let encoded = encode_to_vec(&bytes).unwrap();

    // The default profile caps a collection at 65_536 items, bytes included.
    assert!(limit_exceeded(decode_from_slice_with_limits::<Vec<u8>>(
        &encoded,
        DecodeLimits::default()
    )));

    let exact = DecodeLimits::new()
        .with_max_len(MIB)
        .with_max_total_items(MIB);
    assert_eq!(
        decode_from_slice_exact_with_limits::<Vec<u8>>(&encoded, exact).unwrap(),
        bytes
    );
    assert!(limit_exceeded(decode_from_slice_with_limits::<Vec<u8>>(
        &encoded,
        exact.with_max_len(MIB - 1)
    )));
    assert!(limit_exceeded(decode_from_slice_with_limits::<Vec<u8>>(
        &encoded,
        exact.with_max_total_items(MIB - 1)
    )));

    // The bulk path spends the item budget exactly like the per-item path.
    let mut reader = LimitedReader::new(&encoded, exact.with_max_total_items(MIB + 5));
    assert_eq!(Vec::<u8>::decode(&mut reader).unwrap().len(), MIB);
    assert_eq!(reader.remaining_budget(), 5);
    let mut reader = LimitedReader::new(&encoded, exact.with_max_total_items(MIB + 5));
    assert_eq!(Vec::<Byte>::decode(&mut reader).unwrap().len(), MIB);
    assert_eq!(reader.remaining_budget(), 5);
}

#[test]
fn rejected_byte_buffer_is_refused_before_its_payload_is_read() {
    // A full megabyte follows the count, but the count is over the limit: the
    // decoder stops after the four count bytes.
    let encoded = encode_to_vec(&vec![1u8; 1 << 20]).unwrap();
    let mut reader = LimitedReader::new(&encoded, DecodeLimits::default());
    assert!(limit_exceeded(Vec::<u8>::decode(&mut reader)));
    assert_eq!(reader.remaining(), encoded.len() - 4);

    let mut reader = LimitedReader::new(&encoded, DecodeLimits::default());
    assert!(limit_exceeded(Vec::<[u8; 32]>::decode(&mut reader)));
    assert_eq!(reader.remaining(), encoded.len() - 4);
}

#[test]
fn hostile_byte_count_never_outruns_the_input() {
    // u32::MAX bytes claimed, ten present.
    let mut hostile = u32::MAX.to_le_bytes().to_vec();
    hostile.extend_from_slice(&[0xab; 10]);

    // Under limits the count itself is refused.
    for limits in [
        DecodeLimits::conservative(),
        DecodeLimits::new(),
        DecodeLimits::permissive(),
    ] {
        assert!(limit_exceeded(decode_from_slice_with_limits::<Vec<u8>>(
            &hostile, limits
        )));
        assert!(limit_exceeded(
            decode_from_slice_with_limits::<Vec<[u8; 32]>>(&hostile, limits)
        ));
    }

    // Without limits a sized source fails on the length check alone: nothing
    // after the count is read, so nothing is reserved for it.
    let mut reader = SliceReader::new(&hostile);
    assert_eq!(
        Vec::<u8>::decode(&mut reader).unwrap_err(),
        CodecError::unexpected_eof()
    );
    assert_eq!(reader.remaining(), 10);

    // A streaming source is asked for one chunk, which it cannot supply.
    let mut stream = Stream::new(&hostile);
    assert_eq!(
        Vec::<u8>::decode(&mut stream).unwrap_err(),
        CodecError::unexpected_eof()
    );
    assert_eq!(stream.reads, [4, READ_CHUNK]);

    // Arrays of bytes stop at the first array the input cannot fill.
    assert_eq!(
        decode_from_slice::<Vec<[u8; 32]>>(&hostile).unwrap_err(),
        CodecError::unexpected_eof()
    );
    let mut stream = Stream::new(&hostile);
    assert_eq!(
        Vec::<[u8; 4]>::decode(&mut stream).unwrap_err(),
        CodecError::unexpected_eof()
    );
    assert_eq!(stream.reads, [4, 4, 4, 4]);

    // A count within the limits but past the input is still end of input.
    let mut short = 1000u32.to_le_bytes().to_vec();
    short.extend_from_slice(&[0xab; 999]);
    assert_eq!(
        decode_from_slice_with_limits::<Vec<u8>>(&short, DecodeLimits::default()).unwrap_err(),
        CodecError::unexpected_eof()
    );
}

#[test]
fn byte_vectors_do_not_count_against_max_bytes() {
    // `max_bytes` bounds strings. A byte vector is a collection and stays
    // under `max_len` and the item budget, exactly as before.
    let encoded = encode_to_vec(&vec![1u8; 100]).unwrap();
    let limits = DecodeLimits::new().with_max_bytes(10);
    assert_eq!(
        decode_from_slice_exact_with_limits::<Vec<u8>>(&encoded, limits)
            .unwrap()
            .len(),
        100
    );
    assert!(limit_exceeded(decode_from_slice_with_limits::<String>(
        &encoded, limits
    )));
}

#[test]
fn failing_sink_stops_a_bulk_write() {
    struct Full;

    impl EncodeSink for Full {
        fn write_all(&mut self, _bytes: &[u8]) -> Result<(), CodecError> {
            Err(CodecError::write_failed())
        }
    }

    assert_eq!(
        vec![1u8, 2].encode(&mut Full).unwrap_err(),
        CodecError::write_failed()
    );
    assert_eq!(
        [1u8, 2].encode(&mut Full).unwrap_err(),
        CodecError::write_failed()
    );
    assert_eq!(
        u8::encode_slice(&[1, 2], &mut Full).unwrap_err(),
        CodecError::write_failed()
    );
    assert_eq!(
        Byte::encode_slice(&[Byte(1)], &mut Full).unwrap_err(),
        CodecError::write_failed()
    );
}
