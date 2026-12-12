//! Chunk a buffer in one go, then again as a stream, and compare.

use reliakit_chunk::{ChunkConfig, Chunker, GearTable, chunks};

fn main() -> Result<(), reliakit_chunk::ChunkConfigError> {
    // Some data that is neither constant nor random.
    let data: Vec<u8> = (0..300_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 23) as u8)
        .collect();

    let config = ChunkConfig::new(2048, 8192, 32768)?;

    // One-shot: positions of every chunk in the slice.
    let whole: Vec<u64> = chunks(&data, &config, &GearTable::DEFAULT)
        .map(|chunk| chunk.offset() + chunk.len() as u64)
        .collect();

    // Streaming: the same cut points, whatever the buffer size.
    let mut chunker = Chunker::new(&config, &GearTable::DEFAULT);
    let mut streamed = Vec::new();
    for buffer in data.chunks(4096) {
        let mut rest = buffer;
        while !rest.is_empty() {
            let step = chunker.push(rest);
            rest = &rest[step.consumed()..];
            streamed.extend(step.cut());
        }
    }
    streamed.extend(chunker.finish());

    assert_eq!(whole, streamed);
    println!("{} bytes in {} chunks", data.len(), whole.len());
    Ok(())
}
