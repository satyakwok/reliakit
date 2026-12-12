# Chunk data for deduplication

## Problem

You store or send large blobs that change a little between versions: backups,
synced files, build artifacts. Splitting them into fixed-size blocks does not
help, because one inserted byte shifts every block after it and nothing matches
any more. You want chunk boundaries that follow the content, so an edit changes
only the chunks around it and the rest can be recognised and skipped.

## Use

- `reliakit-chunk`: content-defined chunking (FastCDC 2020). It finds the
  boundaries; hashing and storing the chunks is yours to do.

## Example

```rust
use reliakit_chunk::{ChunkConfig, Chunker, GearTable, chunks};

fn main() -> Result<(), reliakit_chunk::ChunkConfigError> {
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
    Ok(())
}
```

To deduplicate, hash each chunk with a content hash of your choice and store a
chunk only when its hash is new.

## Run it

```sh
cargo run -p reliakit-chunk --example chunk_basic
```

## Why this works

A cut is placed where a rolling hash of the recent bytes matches a mask, so the
decision depends on the content near the cut and not on its position in the
file. After an insert or a delete the chunker finds the same cuts again a little
further on. The configuration is validated when it is built, chunk sizes always
stay between `min` and `max`, and the cut points for a given configuration never
change between versions, so chunks stored today still match next year.

## Common mistakes

- **Changing sizes, level or table on existing data.** They decide the cut
  points together. New settings produce different chunks and nothing matches the
  old store.
- **Treating a cut from `push` as an index into the buffer.** It is an offset in
  the whole stream and can lie one byte before the buffer you just pushed. Keep
  a carry buffer and split it at the chunk length.
- **Ignoring `consumed`.** `push` stops at the first cut. Pass the unread rest of
  the buffer again.
- **Forgetting `finish`.** The bytes after the last cut are the final chunk.
- **Using the chunker as a hash.** It only finds boundaries.

## When not to use this

- The data never has inserts or deletes, or you need equal, seekable blocks:
  fixed-size blocks are simpler.
- You must match the chunks of a tool that uses another algorithm.
- Chunk boundaries must stay secret from a capable attacker: a seed or a custom
  table makes guessing harder, but it is not a cryptographic guarantee.
