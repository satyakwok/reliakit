use crate::{CollectionError, CollectionResult};
use alloc::collections::BTreeMap;
use alloc::collections::btree_map;
use alloc::vec::Vec;
use core::borrow::Borrow;
use core::mem;
use core::ops::Deref;

/// Owned, ordered key-value map constrained by inclusive entry-count bounds.
///
/// `BoundedOrdMap<K, V, MIN, MAX>` has the bound rules and operations of
/// [`BoundedMap`](crate::BoundedMap), for keys that implement [`Ord`]. It is
/// backed by a [`BTreeMap<K, V>`], so:
///
/// - [`new`](Self::new) takes `O(n log n)` comparisons, not `O(n²)`.
/// - [`get`](Self::get), [`get_mut`](Self::get_mut),
///   [`contains_key`](Self::contains_key), [`insert`](Self::insert), and
///   [`remove`](Self::remove) take `O(log n)`, not `O(n)`.
/// - Iteration is in ascending key order, not insertion order. It is still
///   deterministic, and equality compares the entries regardless of the order
///   they were inserted in.
///
/// Prefer it over `BoundedMap` for untrusted input and for large `MAX`.
///
/// Mutations that would violate the bounds return a [`CollectionError`] instead
/// of panicking. Construction rejects duplicate keys with
/// [`CollectionError::Duplicate`].
///
/// # Const parameters
///
/// - `MIN`: minimum number of entries (inclusive). Use `0` for no lower bound.
/// - `MAX`: maximum number of entries (inclusive).
///
/// Construction fails with [`CollectionError::InvalidBounds`] if `MIN > MAX`.
///
/// # Examples
///
/// ```
/// use reliakit_collections::BoundedOrdMap;
///
/// // At most 8 feature flags, keys unique, iterated in key order.
/// let mut flags = BoundedOrdMap::<String, bool, 0, 8>::new(vec![]).unwrap();
///
/// assert_eq!(flags.insert("dark_mode".into(), true).unwrap(), None);
/// assert_eq!(flags.insert("dark_mode".into(), false).unwrap(), Some(true)); // replaces
/// assert_eq!(flags.get("dark_mode"), Some(&false));
/// assert_eq!(flags.len(), 1);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BoundedOrdMap<K, V, const MIN: usize, const MAX: usize>(BTreeMap<K, V>);

impl<K, V, const MIN: usize, const MAX: usize> BoundedOrdMap<K, V, MIN, MAX> {
    /// Returns the number of entries.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Returns `true` if the map contains no entries.
    ///
    /// Always returns `false` when `MIN > 0`, since construction guarantees at
    /// least `MIN` entries.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Returns an iterator over the entries in ascending key order.
    pub fn iter(&self) -> btree_map::Iter<'_, K, V> {
        self.0.iter()
    }

    /// Returns an iterator over the keys in ascending order.
    pub fn keys(&self) -> btree_map::Keys<'_, K, V> {
        self.0.keys()
    }

    /// Returns an iterator over the values in ascending key order.
    pub fn values(&self) -> btree_map::Values<'_, K, V> {
        self.0.values()
    }

    /// Returns the entries as a `BTreeMap`.
    pub fn as_map(&self) -> &BTreeMap<K, V> {
        &self.0
    }

    /// Consumes the wrapper and returns the inner `BTreeMap<K, V>`.
    pub fn into_inner(self) -> BTreeMap<K, V> {
        self.0
    }

    /// Returns the minimum allowed number of entries.
    pub const fn min_len() -> usize {
        MIN
    }

    /// Returns the maximum allowed number of entries.
    pub const fn max_len() -> usize {
        MAX
    }
}

impl<K: Ord, V, const MIN: usize, const MAX: usize> BoundedOrdMap<K, V, MIN, MAX> {
    /// Creates a `BoundedOrdMap` from a vector of entries.
    ///
    /// Returns an error if the bounds are invalid (`MIN > MAX`), the entry
    /// count is out of range, or two entries share a key, checked in that
    /// order, like [`BoundedMap::new`](crate::BoundedMap::new). A vector longer
    /// than `MAX` is rejected before any key is compared.
    pub fn new(entries: Vec<(K, V)>) -> CollectionResult<Self> {
        if MIN > MAX {
            return Err(CollectionError::InvalidBounds { min: MIN, max: MAX });
        }
        let actual = entries.len();
        if actual < MIN {
            return Err(CollectionError::TooFew { min: MIN, actual });
        }
        if actual > MAX {
            return Err(CollectionError::TooMany { max: MAX, actual });
        }
        let mut map = BTreeMap::new();
        for (key, value) in entries {
            match map.entry(key) {
                btree_map::Entry::Vacant(entry) => {
                    entry.insert(value);
                }
                btree_map::Entry::Occupied(_) => return Err(CollectionError::Duplicate),
            }
        }
        Ok(Self(map))
    }

    /// Inserts a key-value pair.
    ///
    /// If the key already exists, its value is replaced and the old value is
    /// returned as `Ok(Some(old))` (the entry count does not change, and the
    /// stored key is kept). If the key is new, it is added and `Ok(None)` is
    /// returned, unless the map is already at capacity (`len == MAX`), in which
    /// case [`CollectionError::TooMany`] is returned and nothing changes.
    pub fn insert(&mut self, key: K, value: V) -> CollectionResult<Option<V>> {
        if let Some(existing) = self.0.get_mut(&key) {
            return Ok(Some(mem::replace(existing, value)));
        }
        if self.0.len() >= MAX {
            return Err(CollectionError::TooMany {
                max: MAX,
                actual: self.0.len().saturating_add(1),
            });
        }
        self.0.insert(key, value);
        Ok(None)
    }

    /// Removes the entry for `key`, returning its value.
    ///
    /// Returns `Ok(None)` if the key is absent (no change). Returns
    /// [`CollectionError::TooFew`] if removing would bring the entry count below
    /// `MIN`, leaving the map unchanged.
    pub fn remove<Q>(&mut self, key: &Q) -> CollectionResult<Option<V>>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        if !self.0.contains_key(key) {
            return Ok(None);
        }
        let after_remove = self.0.len() - 1;
        if after_remove < MIN {
            return Err(CollectionError::TooFew {
                min: MIN,
                actual: after_remove,
            });
        }
        Ok(self.0.remove(key))
    }

    /// Retains only the entries for which `op` returns `true` on the `key`, `value`.
    ///
    /// Counts survivors first; if keeping them would leave fewer than `MIN`
    /// entries, returns [`CollectionError::TooFew`] and leaves the map unchanged.
    /// *Note: The closure `op` is evaluated twice per element to guarantee atomicity.*
    pub fn retain<F>(&mut self, op: F) -> CollectionResult<()>
    where
        F: Fn(&K, &V) -> bool,
    {
        let actual = self.0.iter().filter(|(key, value)| op(key, value)).count();

        if actual < MIN {
            return Err(CollectionError::TooFew { min: MIN, actual });
        }

        self.0.retain(|key, value| op(key, value));
        Ok(())
    }

    /// Returns a reference to the value for `key`, or `None` if absent.
    pub fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.0.get(key)
    }

    /// Returns a mutable reference to the value for `key`, or `None` if absent.
    pub fn get_mut<Q>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.0.get_mut(key)
    }

    /// Returns `true` if the map contains `key`.
    pub fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.0.contains_key(key)
    }
}

/// `drain` is only available when `MIN == 0`. With `MIN > 0`, draining
/// would always violate the bounds, so the operation is excluded by the
/// type system entirely.
impl<K, V, const MAX: usize> BoundedOrdMap<K, V, 0, MAX> {
    /// Removes all entries from the map and returns them as a `Vec<(K, V)>`
    /// in ascending key order.
    pub fn drain(&mut self) -> Vec<(K, V)> {
        mem::take(&mut self.0).into_iter().collect()
    }
}

impl<K, V, const MIN: usize, const MAX: usize> Deref for BoundedOrdMap<K, V, MIN, MAX> {
    type Target = BTreeMap<K, V>;

    fn deref(&self) -> &Self::Target {
        self.as_map()
    }
}

impl<K: Ord, V, const MIN: usize, const MAX: usize> TryFrom<Vec<(K, V)>>
    for BoundedOrdMap<K, V, MIN, MAX>
{
    type Error = CollectionError;

    fn try_from(entries: Vec<(K, V)>) -> Result<Self, Self::Error> {
        Self::new(entries)
    }
}

impl<K, V, const MIN: usize, const MAX: usize> From<BoundedOrdMap<K, V, MIN, MAX>>
    for BTreeMap<K, V>
{
    fn from(value: BoundedOrdMap<K, V, MIN, MAX>) -> Self {
        value.into_inner()
    }
}

#[cfg(test)]
mod tests {
    use super::BoundedOrdMap;
    use crate::CollectionError;
    use alloc::collections::BTreeMap;
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;

    fn map_3() -> BoundedOrdMap<&'static str, i32, 0, 3> {
        BoundedOrdMap::new(vec![("b", 2), ("a", 1)]).unwrap()
    }

    #[test]
    fn accepts_valid_entries() {
        let m = map_3();
        assert_eq!(m.len(), 2);
        assert!(!m.is_empty());
        assert_eq!(m.get("a"), Some(&1));
        assert_eq!(m.get("b"), Some(&2));
        assert_eq!(m.get("z"), None);
        assert!(m.contains_key("a"));
        assert!(!m.contains_key("z"));
        assert!(
            BoundedOrdMap::<i32, i32, 0, 3>::new(vec![])
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn rejects_in_the_same_order_as_bounded_map() {
        assert_eq!(
            BoundedOrdMap::<&str, i32, 0, 5>::new(vec![("a", 1), ("a", 2)]).unwrap_err(),
            CollectionError::Duplicate
        );
        assert_eq!(
            BoundedOrdMap::<&str, i32, 2, 5>::new(vec![("a", 1)]).unwrap_err(),
            CollectionError::TooFew { min: 2, actual: 1 }
        );
        assert_eq!(
            BoundedOrdMap::<&str, i32, 0, 1>::new(vec![("a", 1), ("a", 2)]).unwrap_err(),
            CollectionError::TooMany { max: 1, actual: 2 }
        );
        assert_eq!(
            BoundedOrdMap::<&str, i32, 5, 3>::new(vec![]).unwrap_err(),
            CollectionError::InvalidBounds { min: 5, max: 3 }
        );
    }

    #[test]
    fn exact_bounds_are_inclusive() {
        assert!(BoundedOrdMap::<&str, i32, 2, 2>::new(vec![("a", 1), ("b", 2)]).is_ok());
        assert!(BoundedOrdMap::<&str, i32, 2, 2>::new(vec![("a", 1)]).is_err());
        assert_eq!(BoundedOrdMap::<&str, i32, 2, 8>::min_len(), 2);
        assert_eq!(BoundedOrdMap::<&str, i32, 2, 8>::max_len(), 8);
    }

    #[test]
    fn insert_adds_replaces_and_rejects() {
        let mut m = map_3();
        assert_eq!(m.insert("a", 99).unwrap(), Some(1));
        assert_eq!(m.len(), 2);
        assert_eq!(m.insert("c", 3).unwrap(), None);
        assert_eq!(m.len(), 3);
        assert_eq!(
            m.insert("d", 4).unwrap_err(),
            CollectionError::TooMany { max: 3, actual: 4 }
        );
        // Replacing an existing key still works at capacity.
        assert_eq!(m.insert("c", 30).unwrap(), Some(3));
        assert_eq!(m.get("c"), Some(&30));
    }

    #[test]
    fn remove_respects_the_minimum() {
        let mut m =
            BoundedOrdMap::<&str, i32, 2, 5>::new(vec![("a", 1), ("b", 2), ("c", 3)]).unwrap();
        assert_eq!(m.remove("z").unwrap(), None);
        assert_eq!(m.remove("b").unwrap(), Some(2));
        assert_eq!(
            m.remove("a").unwrap_err(),
            CollectionError::TooFew { min: 2, actual: 1 }
        );
        assert_eq!(m.len(), 2);
        // An absent key is a no-op even at the minimum.
        assert_eq!(m.remove("z").unwrap(), None);
    }

    #[test]
    fn get_mut_updates_in_place() {
        let mut m = BoundedOrdMap::<String, i32, 0, 3>::new(vec![(String::from("b"), 2)]).unwrap();
        *m.get_mut("b").unwrap() += 10;
        assert_eq!(m.get("b"), Some(&12));
        assert!(m.get_mut("z").is_none());
    }

    #[test]
    fn retain_is_all_or_nothing() {
        let mut m =
            BoundedOrdMap::<&str, i32, 2, 10>::new(vec![("d", 4), ("a", 1), ("c", 3), ("b", 2)])
                .unwrap();
        m.retain(|k, v| k != &"b" && *v >= 2).unwrap();
        assert_eq!(m.keys().copied().collect::<Vec<_>>(), ["c", "d"]);
        assert_eq!(
            m.retain(|_, v| *v == 3).unwrap_err(),
            CollectionError::TooFew { min: 2, actual: 1 }
        );
        assert_eq!(m.values().copied().collect::<Vec<_>>(), [3, 4]);
    }

    #[test]
    fn views_and_conversions() {
        let m = map_3();
        let expected = BTreeMap::from([("a", 1), ("b", 2)]);
        assert_eq!(
            m.iter().map(|(k, v)| (*k, *v)).collect::<Vec<_>>(),
            [("a", 1), ("b", 2)]
        );
        assert_eq!(m.first_key_value(), Some((&"a", &1))); // through Deref
        assert_eq!(m.as_map(), &expected);
        assert_eq!(BTreeMap::from(m.clone()), expected);
        assert_eq!(m.into_inner(), expected);
        assert!(BoundedOrdMap::<&str, i32, 1, 3>::try_from(vec![("a", 1)]).is_ok());
        assert_eq!(
            BoundedOrdMap::<&str, i32, 1, 3>::try_from(vec![("a", 1), ("a", 2)]).unwrap_err(),
            CollectionError::Duplicate
        );
    }

    #[test]
    fn equality_ignores_insertion_order() {
        let a = BoundedOrdMap::<&str, i32, 0, 3>::new(vec![("a", 1), ("b", 2)]).unwrap();
        let b = BoundedOrdMap::<&str, i32, 0, 3>::new(vec![("b", 2), ("a", 1)]).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn drain_returns_ascending_and_empties() {
        let mut m = BoundedOrdMap::<&str, i32, 0, 10>::new(vec![("z", 1), ("a", 2)]).unwrap();
        assert_eq!(m.drain(), [("a", 2), ("z", 1)]);
        assert!(m.is_empty());
        assert!(m.drain().is_empty());
        m.insert("b", 3).unwrap();
        assert_eq!(m.drain(), [("b", 3)]);
    }
}
