//! `reliakit_json::parse` on arbitrary bytes: never panics, and an accepted
//! document stays within the `JsonLimits` it was parsed with.

#![no_main]

use libfuzzer_sys::arbitrary::{Result, Unstructured};
use libfuzzer_sys::fuzz_target;
use reliakit_json::{JsonLimits, JsonValue, parse, parse_with_limits};

fuzz_target!(|data: &[u8]| {
    // The default limits, on the whole input.
    if let Ok(value) = parse(data) {
        check(&value, data, &JsonLimits::new());
    }
    // Small limits taken from the first bytes, so the fuzzer reaches each one.
    let mut u = Unstructured::new(data);
    let Ok(limits) = small_limits(&mut u) else {
        return;
    };
    let input = u.take_rest();
    if let Ok(value) = parse_with_limits(input, limits) {
        check(&value, input, &limits);
    }
});

fn small_limits(u: &mut Unstructured<'_>) -> Result<JsonLimits> {
    Ok(JsonLimits::new()
        .with_max_input_bytes(u.int_in_range(0..=4096)?)
        .with_max_depth(u.int_in_range(0..=64)?)
        .with_max_string_bytes(u.int_in_range(0..=64)?)
        .with_max_key_bytes(u.int_in_range(0..=64)?)
        .with_max_number_bytes(u.int_in_range(0..=32)?)
        .with_max_array_items(u.int_in_range(0..=64)?)
        .with_max_object_members(u.int_in_range(0..=64)?)
        .with_max_total_nodes(u.int_in_range(0..=256)?)
        .with_max_total_decoded_string_bytes(u.int_in_range(0..=512)?))
}

/// What a parsed document uses of each limit.
#[derive(Default)]
struct Usage {
    depth: usize,
    nodes: usize,
    decoded_string_bytes: usize,
}

fn check(value: &JsonValue, input: &[u8], limits: &JsonLimits) {
    assert!(input.len() <= limits.max_input_bytes());
    let mut usage = Usage::default();
    walk(value, 0, limits, &mut usage);
    assert!(usage.depth <= limits.max_depth(), "depth {}", usage.depth);
    assert!(
        usage.nodes <= limits.max_total_nodes(),
        "nodes {}",
        usage.nodes
    );
    assert!(
        usage.decoded_string_bytes <= limits.max_total_decoded_string_bytes(),
        "decoded string bytes {}",
        usage.decoded_string_bytes
    );
}

fn walk(value: &JsonValue, depth: usize, limits: &JsonLimits, usage: &mut Usage) {
    usage.nodes += 1;
    match value {
        JsonValue::Null | JsonValue::Bool(_) => {}
        JsonValue::Number(n) => assert!(n.as_str().len() <= limits.max_number_bytes()),
        JsonValue::String(s) => {
            assert!(s.len() <= limits.max_string_bytes());
            usage.decoded_string_bytes += s.len();
        }
        JsonValue::Array(items) => {
            let depth = depth + 1;
            usage.depth = usage.depth.max(depth);
            assert!(items.len() <= limits.max_array_items());
            for item in items {
                walk(item, depth, limits, usage);
            }
        }
        JsonValue::Object(object) => {
            let depth = depth + 1;
            usage.depth = usage.depth.max(depth);
            assert!(object.len() <= limits.max_object_members());
            for member in object.iter() {
                assert!(member.key().len() <= limits.max_key_bytes());
                usage.decoded_string_bytes += member.key().len();
                walk(member.value(), depth, limits, usage);
            }
        }
    }
}
