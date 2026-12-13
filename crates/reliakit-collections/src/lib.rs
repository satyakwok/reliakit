//! Bounded and reliability-oriented collection types for Rust.
//!
//! `reliakit-collections` provides collection types with enforced size
//! constraints. The bounds are expressed as const generic parameters and
//! checked at construction time. Mutations that would violate the bounds
//! return errors rather than panicking.
//!
//! # Types
//!
//! - [`BoundedVec<T, MIN, MAX>`], an owned `Vec<T>` constrained to hold
//!   between `MIN` and `MAX` elements inclusive.
//! - [`BoundedMap<K, V, MIN, MAX>`], an insertion-ordered key-value map with
//!   unique keys and an enforced entry-count range.
//! - [`BoundedSet<T, MIN, MAX>`], an insertion-ordered set of unique elements
//!   with an enforced count range.
//! - [`BoundedOrdMap<K, V, MIN, MAX>`] and [`BoundedOrdSet<T, MIN, MAX>`], the
//!   same bounded map and set for `Ord` keys and elements, backed by a
//!   `BTreeMap` and `BTreeSet` and iterated in ascending order.
//! - [`RingBuffer<T>`], a fixed-capacity circular buffer that overwrites the
//!   oldest element when full (a rolling window that never fails to push).
//!
//! [`BoundedMap`] and [`BoundedSet`] need only `PartialEq`. They are backed by
//! a `Vec` and use linear scans: `new` compares every pair, `O(n²)`, and each
//! lookup, insert, or remove is `O(n)`. They are meant for the small sizes
//! their bounds describe. For untrusted input or a large `MAX`, use
//! [`BoundedOrdMap`] and [`BoundedOrdSet`]: `new` is `O(n log n)` and each
//! lookup, insert, or remove is `O(log n)`.
//!
//! # Examples
//!
//! ```
//! use reliakit_collections::BoundedVec;
//!
//! // A list that must have between 1 and 10 recipients
//! type RecipientList = BoundedVec<String, 1, 10>;
//!
//! let mut recipients = RecipientList::new(vec!["alice@example.com".into()]).unwrap();
//! recipients.push("bob@example.com".into()).unwrap();
//! assert_eq!(recipients.len(), 2);
//! ```
//!
//! Mutations that would violate bounds are rejected:
//!
//! ```
//! use reliakit_collections::BoundedVec;
//!
//! let mut v = BoundedVec::<i32, 1, 2>::new(vec![1, 2]).unwrap();
//! assert!(v.push(3).is_err()); // at capacity
//! assert!(v.pop().is_ok());    // still above minimum
//! assert!(v.pop().is_err());   // would go below minimum
//! ```
//!
//! # Feature flags
//!
//! - `std` (default) enables `std::error::Error` for [`CollectionError`] and
//!   implies `alloc`.
//! - `alloc` enables the collection types, which allocate: [`BoundedVec`],
//!   [`BoundedMap`], [`BoundedSet`], [`BoundedOrdMap`], [`BoundedOrdSet`], and
//!   [`RingBuffer`].
//!
//! # `no_std`
//!
//! The crate supports `no_std`. The collection types require the `alloc`
//! feature (enabled by default via `std`). The error types ([`CollectionError`],
//! [`CollectionResult`]) are available without `alloc`.

#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

#[cfg(feature = "alloc")]
extern crate alloc;

#[cfg(feature = "alloc")]
mod bounded_map;
#[cfg(feature = "alloc")]
mod bounded_ord_map;
#[cfg(feature = "alloc")]
mod bounded_ord_set;
#[cfg(feature = "alloc")]
mod bounded_set;
#[cfg(feature = "alloc")]
mod bounded_vec;
mod error;
#[cfg(feature = "alloc")]
mod ring_buffer;

#[cfg(feature = "alloc")]
pub use bounded_map::BoundedMap;
#[cfg(feature = "alloc")]
pub use bounded_ord_map::BoundedOrdMap;
#[cfg(feature = "alloc")]
pub use bounded_ord_set::BoundedOrdSet;
#[cfg(feature = "alloc")]
pub use bounded_set::BoundedSet;
#[cfg(feature = "alloc")]
pub use bounded_vec::BoundedVec;
pub use error::{CollectionError, CollectionResult};
#[cfg(feature = "alloc")]
pub use ring_buffer::RingBuffer;
