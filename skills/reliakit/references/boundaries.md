# Boundary crates

secret, primitives, validate, json, csv, collections, codec.

Use these where data enters or leaves the program: config, HTTP bodies, files,
logs, signatures.

## Secrets out of logs

```rust
use reliakit_secret::{ExposeSecret, Secret, SecretString};

#[derive(Debug)]
struct DbConfig {
    host: String,
    password: Secret<String>, // Debug prints Secret([REDACTED])
}

fn main() {
    let api_key = Secret::new("rk_live_example");
    let config = DbConfig {
        host: "db.internal".to_string(),
        password: Secret::new("hunter2".to_string()),
    };

    assert_eq!(format!("{api_key}"), "[REDACTED]");
    println!("{config:?}"); // safe to log

    // Reach the value only where it is used, never in a log line.
    let password = SecretString::from_string("correct horse battery staple");
    let _len = password.expose_secret().len();
}
```

`expose_secret()` is deliberately greppable. It redacts output only; it does not
wipe memory.

## Validated primitives at the edge

```rust
use reliakit_primitives::{BoundedStr, NonEmptyStr, Port};

type Username = BoundedStr<3, 32>; // 3..=32 bytes, enforced by the type

fn accept(raw_name: &str, raw_port: u16) -> Result<(), Box<dyn std::error::Error>> {
    let display = NonEmptyStr::new(raw_name)?;
    let username = Username::new(raw_name)?;
    let port = Port::new(raw_port)?; // rejects 0
    println!("{display} ({username}) on port {port}");
    Ok(())
}

fn main() {
    accept("satya", 8080).unwrap();
    assert!(accept("", 8080).is_err());
}
```

Other types in the crate include `Email`, `HttpUrl`, `Percent`, `SemVer`,
`Uuid`, and `HumanDuration`. Check docs.rs/reliakit-primitives for constructors.

## Report every invalid field at once

```rust
use reliakit_validate::{Validate, ValidationError, Violation};

struct Signup {
    username: String,
    age: u32,
}

impl Validate for Signup {
    type Error = ValidationError;

    fn validate(&self) -> Result<(), Self::Error> {
        let mut errors = ValidationError::empty();
        if self.username.len() < 3 {
            errors.push(Violation::with_field("username", "must be at least 3 characters"));
        }
        if self.age < 18 {
            errors.push(Violation::with_field("age", "must be 18 or older"));
        }
        if errors.is_empty() { Ok(()) } else { Err(errors) }
    }
}

fn main() {
    let form = Signup { username: "ab".into(), age: 16 };
    assert!(form.validate().is_err()); // both violations reported together
}
```

## Untrusted JSON

Strict: duplicate keys, trailing commas and `NaN` are errors, not silent
accepts. Always pass explicit limits for input you do not control.

```rust
use reliakit_json::{parse_with_limits, to_compact_string, JsonLimits, JsonValue};

fn main() {
    let input = br#"{ "service": "api", "port": 8080 }"#;

    let value = match parse_with_limits(input, JsonLimits::conservative()) {
        Ok(value) => value,
        Err(err) => {
            eprintln!("rejected: {err}");
            return;
        }
    };

    if let JsonValue::Object(object) = &value {
        // Missing or wrong type gives None, never a panic.
        let port = object
            .get("port")
            .and_then(JsonValue::as_number)
            .and_then(|n| n.to_u64().ok());
        println!("port = {port:?}");
    }

    println!("{}", to_compact_string(&value)); // deterministic output

    assert!(parse_with_limits(br#"{"a":1,"a":2}"#, JsonLimits::conservative()).is_err());
}
```

reliakit-json is its own value model, not a serde backend. If the project
already deserializes everything through serde and only needs that, keep serde.

## Untrusted CSV

```rust
use reliakit_csv::{read_str_with_limits, CsvLimits};

fn main() {
    let input = "name,port\napi,8080\nworker,9000\n";

    match read_str_with_limits(input, &CsvLimits::conservative()) {
        Ok(rows) => println!("{} row(s), header first", rows.len()),
        Err(err) => eprintln!("rejected: {err}"), // too big, ragged, or bad quoting
    }
}
```

For typed records, implement or derive `CsvDecode` and call
`from_csv_str_with_limits::<T>(input, &limits)`.

## Bounded collections

```rust
use reliakit_collections::{BoundedOrdSet, BoundedVec, RingBuffer};

fn main() {
    // Must hold 1..=3 items; pushes past the bound are refused, not grown.
    let mut buffer: BoundedVec<&str, 1, 3> = BoundedVec::new(vec!["first"]).unwrap();
    buffer.push("second").unwrap();
    buffer.push("third").unwrap();
    assert!(buffer.push("fourth").is_err());

    // Keep the 3 most recent events; the oldest is evicted.
    let mut recent: RingBuffer<u32> = RingBuffer::new(3).unwrap();
    for n in 1..=5 {
        let _evicted = recent.push(n);
    }
    assert_eq!(recent.len(), 3);

    // Unique ids from a request: at most 10,000, duplicates rejected.
    let ids: Vec<u64> = (0..10_000).rev().collect();
    let unique: BoundedOrdSet<u64, 0, 10_000> = BoundedOrdSet::new(ids).unwrap();
    assert!(unique.contains(&42));
}
```

For maps and sets there are two families with the same bounds and errors:

- `BoundedOrdMap` and `BoundedOrdSet` (keys implement `Ord`, backed by a
  B-tree): `new` is `O(n log n)` and each lookup, insert or remove is
  `O(log n)`. Use them for untrusted input or large data; iteration is in
  ascending order.
- `BoundedMap` and `BoundedSet` (keys only need `PartialEq`, backed by a `Vec`):
  `new` compares every pair (`O(n²)`) and each lookup scans (`O(n)`). Keep them
  for small bounds or keys without an ordering; they keep insertion order.

All of them are single-threaded values; share them behind a lock.

## Deterministic encoding for hashing or signing

```rust
use reliakit_codec::{decode_from_slice_exact, encode_to_vec, CodecError};

fn main() -> Result<(), CodecError> {
    let bytes = encode_to_vec("api")?;
    assert_eq!(bytes, [3, 0, 0, 0, b'a', b'p', b'i']); // u32 length + bytes

    assert_eq!(decode_from_slice_exact::<String>(&bytes)?, "api");
    // Hash or sign `bytes`, never a formatted string.
    Ok(())
}
```

Floats, `HashMap` and `usize` are excluded by design. For untrusted input use
`decode_from_slice_with_limits` or `decode_from_slice_exact_with_limits`. The
layout is fixed; it is not a schema-evolution format.
