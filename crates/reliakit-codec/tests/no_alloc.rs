//! Byte-buffer encoding and decoding that must work without `alloc`.
//!
//! Nothing here allocates, so the file runs under every feature set,
//! including `--no-default-features`.

use reliakit_codec::{
    CanonicalDecode, CanonicalEncode, CodecError, DecodeSource, EncodeSink, SliceReader,
    decode_from_slice_exact,
};

/// Fixed-capacity sink that counts `write_all` calls.
struct ArraySink {
    bytes: [u8; 64],
    len: usize,
    writes: usize,
}

impl ArraySink {
    fn new() -> Self {
        Self {
            bytes: [0; 64],
            len: 0,
            writes: 0,
        }
    }

    fn written(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl EncodeSink for ArraySink {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), CodecError> {
        self.writes += 1;
        let end = self.len + bytes.len();
        self.bytes
            .get_mut(self.len..end)
            .ok_or_else(CodecError::write_failed)?
            .copy_from_slice(bytes);
        self.len = end;
        Ok(())
    }
}

/// A byte that implements only the required trait methods, so containers of it
/// take the provided item-by-item path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Byte(u8);

impl CanonicalEncode for Byte {
    fn encode<W: EncodeSink + ?Sized>(&self, writer: &mut W) -> Result<(), CodecError> {
        self.0.encode(writer)
    }
}

#[test]
fn byte_array_is_written_in_one_call() {
    let mut sink = ArraySink::new();
    [1u8, 2, 3, 4, 5].encode(&mut sink).unwrap();
    assert_eq!(sink.written(), [1, 2, 3, 4, 5]);
    assert_eq!(sink.writes, 1);
}

#[test]
fn nested_byte_arrays_are_written_in_one_call() {
    let mut sink = ArraySink::new();
    [[1u8, 2], [3, 4], [5, 6]].encode(&mut sink).unwrap();
    assert_eq!(sink.written(), [1, 2, 3, 4, 5, 6]);
    assert_eq!(sink.writes, 1);
}

#[test]
fn byte_slice_is_a_count_then_one_write() {
    let mut sink = ArraySink::new();
    let bytes: &[u8] = &[9, 8, 7];
    bytes.encode(&mut sink).unwrap();
    assert_eq!(sink.written(), [3, 0, 0, 0, 9, 8, 7]);
    assert_eq!(sink.writes, 2);

    let mut sink = ArraySink::new();
    let arrays: &[[u8; 2]] = &[[1, 2], [3, 4]];
    arrays.encode(&mut sink).unwrap();
    assert_eq!(sink.written(), [2, 0, 0, 0, 1, 2, 3, 4]);
    assert_eq!(sink.writes, 2);

    let mut sink = ArraySink::new();
    let empty: &[u8] = &[];
    empty.encode(&mut sink).unwrap();
    assert_eq!(sink.written(), [0, 0, 0, 0]);
}

#[test]
fn item_by_item_path_writes_the_same_bytes() {
    let mut bulk = ArraySink::new();
    [[7u8, 8, 9], [10, 11, 12]].encode(&mut bulk).unwrap();
    let mut single = ArraySink::new();
    [[Byte(7), Byte(8), Byte(9)], [Byte(10), Byte(11), Byte(12)]]
        .encode(&mut single)
        .unwrap();
    assert_eq!(bulk.written(), single.written());
    // The provided path still writes one item at a time.
    assert_eq!(single.writes, 6);

    let mut bulk = ArraySink::new();
    let bytes: &[u8] = &[7, 8, 9];
    bytes.encode(&mut bulk).unwrap();
    let mut single = ArraySink::new();
    let items: &[Byte] = &[Byte(7), Byte(8), Byte(9)];
    items.encode(&mut single).unwrap();
    assert_eq!(bulk.written(), single.written());
    assert_eq!(single.writes, 4);
}

#[test]
fn encode_slice_writes_items_without_a_count() {
    let mut sink = ArraySink::new();
    u8::encode_slice(&[1, 2, 3], &mut sink).unwrap();
    assert_eq!(sink.written(), [1, 2, 3]);
    assert_eq!(sink.writes, 1);

    let mut sink = ArraySink::new();
    u16::encode_slice(&[1, 2, 3], &mut sink).unwrap();
    assert_eq!(sink.written(), [1, 0, 2, 0, 3, 0]);
    assert_eq!(sink.writes, 3);

    let mut sink = ArraySink::new();
    <[u16; 2]>::encode_slice(&[[1, 2], [3, 4]], &mut sink).unwrap();
    assert_eq!(sink.written(), [1, 0, 2, 0, 3, 0, 4, 0]);
}

#[test]
fn full_sink_reports_write_failed() {
    let mut sink = ArraySink::new();
    assert_eq!(
        [0u8; 65].encode(&mut sink).unwrap_err(),
        CodecError::write_failed()
    );
    let mut sink = ArraySink::new();
    assert_eq!(
        [Byte(0); 65].encode(&mut sink).unwrap_err(),
        CodecError::write_failed()
    );
    assert_eq!(sink.writes, 65);
}

#[test]
fn byte_array_decodes_from_a_slice() {
    assert_eq!(
        decode_from_slice_exact::<[u8; 4]>(&[1, 2, 3, 4]).unwrap(),
        [1, 2, 3, 4]
    );
    assert_eq!(decode_from_slice_exact::<[u8; 0]>(&[]).unwrap(), []);
    assert_eq!(
        decode_from_slice_exact::<[u8; 4]>(&[1, 2, 3]).unwrap_err(),
        CodecError::unexpected_eof()
    );
    assert_eq!(
        decode_from_slice_exact::<[u8; 2]>(&[1, 2, 3]).unwrap_err(),
        CodecError::trailing_bytes()
    );

    let mut reader = SliceReader::new(&[1, 2, 3, 4, 5]);
    assert_eq!(<[u8; 3]>::decode(&mut reader).unwrap(), [1, 2, 3]);
    assert_eq!(reader.remaining_len(), Some(2));
}
