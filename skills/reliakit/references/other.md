# Other crates

chunk, decide.

## Content-defined chunking (reliakit-chunk)

FastCDC 2020. Cut points match `fastcdc::v2020`. The core is `no_std` and does
not allocate. Use it for deduplication, sync, and backup: an insert near the
start of a file only changes the chunks around it.

```rust
use reliakit_chunk::{ChunkConfig, Chunker, GearTable, chunks};

fn main() -> Result<(), reliakit_chunk::ChunkConfigError> {
    let data: Vec<u8> = (0..300_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 23) as u8)
        .collect();

    // min, average, max chunk size in bytes
    let config = ChunkConfig::new(2048, 8192, 32768)?;

    // One-shot over a slice.
    let whole: Vec<u64> = chunks(&data, &config, &GearTable::DEFAULT)
        .map(|chunk| chunk.offset() + chunk.len() as u64)
        .collect();

    // Streaming gives the same cut points for any buffer size.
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

Hash each chunk with a content hash of the project's choice and store it only
when the hash is new. The FastCDC mode is not a cryptographic primitive, and
`GearTable::with_seed` is not a security feature. When chunk sizes are visible
to someone untrusted, use the keyed mode (`KeyedConfig`, `ChunkKey`,
`keyed_chunks`): it needs a block cipher from an audited crate, such as AES-128
from `aes`, passed through the `ChunkPrf` trait, and two secret keys derived
with a KDF. See the crate README for the example and how much data one key
should cover. Version is 0.2, so expect API changes.

## Explainable decisions (reliakit-decide)

Utility scoring: several signals, each with a curve, pick the best action, or
abstain when nothing clears a threshold.

```rust
use reliakit_decide::{Action, Curve, Reasoner, Score};

fn main() {
    let urgency = Score::from_ratio(80, 100);
    let confidence = Score::from_ratio(40, 100);
    let llm_available = true; // e.g. breaker closed and limiter has tokens

    let mut brain = Reasoner::new();
    brain.add(Action::new("answer_template").consider_labeled("confidence", Curve::Linear, confidence));
    brain.add(
        Action::new("call_llm")
            .gate(llm_available) // hard constraint
            .consider_labeled("urgency", Curve::Linear, urgency),
    );
    brain.add(Action::new("defer").with_base(Score::from_ratio(1, 10)));

    match brain.decide_above(Score::from_ratio(5, 100)) {
        Some(decision) => println!("chose {} (utility {})", decision.id, decision.utility.raw()),
        None => println!("nothing good enough: escalate to a human"),
    }
}
```

It does not learn; weights and curves are set by hand. For one clear rule, a
plain `if` is better.
