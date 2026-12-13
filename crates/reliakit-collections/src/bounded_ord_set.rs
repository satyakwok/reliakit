use crate::{CollectionError, CollectionResult};
use alloc::collections::BTreeSet;
use alloc::collections::btree_set;
use alloc::vec::Vec;
use core::borrow::Borrow;
use core::ops::Deref;

/// Owned, ordered set of unique elements constrained by inclusive count bounds.
///
/// `BoundedOrdSet<T, MIN, MAX>` has the bound rules and operations of
/// [`BoundedSet`](crate::BoundedSet), for elements that implement [`Ord`]. It
/// is backed by a [`BTreeSet<T>`], so:
///
/// - [`new`](Self::new) takes `O(n log n)` comparisons, not `O(n²)`.
/// - [`insert`](Self::insert), [`remove`](Self::remove), and
///   [`contains`](Self::contains) take `O(log n)`, not `O(n)`.
/// - Iteration is in ascending order, not insertion order. It is still
///   deterministic: the same elements always iterate the same way.
///
/// Prefer it over `BoundedSet` for untrusted input and for large `MAX`.
///
/// Mutations that would violate the bounds return a [`CollectionError`] instead
/// of panicking. Construction rejects duplicate elements with
/// [`CollectionError::Duplicate`].
///
/// # Const parameters
///
/// - `MIN`: minimum number of elements (inclusive). Use `0` for no lower bound.
/// - `MAX`: maximum number of elements (inclusive).
///
/// Construction fails with [`CollectionError::InvalidBounds`] if `MIN > MAX`.
///
/// # Examples
///
/// ```
/// use reliakit_collections::BoundedOrdSet;
///
/// // Up to 3 active sessions; duplicates are ignored, overflow is rejected.
/// let mut sessions = BoundedOrdSet::<u32, 0, 3>::new(vec![7, 2]).unwrap();
///
/// assert!(sessions.insert(5).unwrap()); // added
/// assert!(!sessions.insert(2).unwrap()); // already present, no-op
/// assert!(sessions.insert(9).is_err()); // at capacity
/// assert_eq!(sessions.iter().copied().collect::<Vec<_>>(), [2, 5, 7]);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BoundedOrdSet<T, const MIN: usize, const MAX: usize>(BTreeSet<T>);

impl<T, const MIN: usize, const MAX: usize> BoundedOrdSet<T, MIN, MAX> {
    /// Returns the number of elements.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Returns `true` if the set contains no elements.
    ///
    /// Always returns `false` when `MIN > 0`, since construction guarantees at
    /// least `MIN` elements.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Returns an iterator over the elements in ascending order.
    pub fn iter(&self) -> btree_set::Iter<'_, T> {
        self.0.iter()
    }

    /// Returns the elements as a `BTreeSet`.
    pub fn as_set(&self) -> &BTreeSet<T> {
        &self.0
    }

    /// Consumes the wrapper and returns the inner `BTreeSet<T>`.
    pub fn into_inner(self) -> BTreeSet<T> {
        self.0
    }

    /// Returns the minimum allowed number of elements.
    pub const fn min_len() -> usize {
        MIN
    }

    /// Returns the maximum allowed number of elements.
    pub const fn max_len() -> usize {
        MAX
    }
}

impl<T: Ord, const MIN: usize, const MAX: usize> BoundedOrdSet<T, MIN, MAX> {
    /// Creates a `BoundedOrdSet` from a vector of elements.
    ///
    /// Returns an error if the bounds are invalid (`MIN > MAX`), the element
    /// count is out of range, or the vector contains duplicates, checked in
    /// that order, like [`BoundedSet::new`](crate::BoundedSet::new). A vector
    /// longer than `MAX` is rejected before any element is compared.
    pub fn new(items: Vec<T>) -> CollectionResult<Self> {
        if MIN > MAX {
            return Err(CollectionError::InvalidBounds { min: MIN, max: MAX });
        }
        let actual = items.len();
        if actual < MIN {
            return Err(CollectionError::TooFew { min: MIN, actual });
        }
        if actual > MAX {
            return Err(CollectionError::TooMany { max: MAX, actual });
        }
        let mut set = BTreeSet::new();
        for item in items {
            if !set.insert(item) {
                return Err(CollectionError::Duplicate);
            }
        }
        Ok(Self(set))
    }

    /// Inserts an element.
    ///
    /// Returns `Ok(true)` if the element was added, or `Ok(false)` if it was
    /// already present (no change). Returns [`CollectionError::TooMany`] if the
    /// element is new and the set is already at capacity (`len == MAX`), leaving
    /// the set unchanged.
    pub fn insert(&mut self, item: T) -> CollectionResult<bool> {
        if self.0.contains(&item) {
            return Ok(false);
        }
        if self.0.len() >= MAX {
            return Err(CollectionError::TooMany {
                max: MAX,
                actual: self.0.len().saturating_add(1),
            });
        }
        self.0.insert(item);
        Ok(true)
    }

    /// Removes an element.
    ///
    /// Returns `Ok(true)` if the element was present and removed, or `Ok(false)`
    /// if it was absent (no change). Returns [`CollectionError::TooFew`] if
    /// removing would bring the count below `MIN`, leaving the set unchanged.
    pub fn remove<Q>(&mut self, item: &Q) -> CollectionResult<bool>
    where
        T: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        if !self.0.contains(item) {
            return Ok(false);
        }
        let after_remove = self.0.len() - 1;
        if after_remove < MIN {
            return Err(CollectionError::TooFew {
                min: MIN,
                actual: after_remove,
            });
        }
        self.0.remove(item);
        Ok(true)
    }

    /// Retains only the elements for which `op` returns `true`.
    ///
    /// Counts survivors first; if keeping them would leave fewer than `MIN`
    /// elements, returns [`CollectionError::TooFew`] and leaves the set unchanged.
    /// *Note: The closure `op` is evaluated twice per element to guarantee atomicity.*
    pub fn retain<F>(&mut self, op: F) -> CollectionResult<()>
    where
        F: Fn(&T) -> bool,
    {
        let actual = self.0.iter().filter(|v| op(v)).count();

        if actual < MIN {
            return Err(CollectionError::TooFew { min: MIN, actual });
        }

        self.0.retain(op);
        Ok(())
    }

    /// Returns `true` if the set contains `item`.
    pub fn contains<Q>(&self, item: &Q) -> bool
    where
        T: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.0.contains(item)
    }
}

/// `drain` is only available when `MIN == 0`. With `MIN > 0`, draining
/// would always violate the bounds, so the operation is excluded by the
/// type system entirely.
impl<T, const MAX: usize> BoundedOrdSet<T, 0, MAX> {
    /// Removes all elements from the set and returns them as a `Vec<T>` in
    /// ascending order.
    pub fn drain(&mut self) -> Vec<T> {
        core::mem::take(&mut self.0).into_iter().collect()
    }
}

impl<T, const MIN: usize, const MAX: usize> Deref for BoundedOrdSet<T, MIN, MAX> {
    type Target = BTreeSet<T>;

    fn deref(&self) -> &Self::Target {
        self.as_set()
    }
}

impl<T: Ord, const MIN: usize, const MAX: usize> TryFrom<Vec<T>> for BoundedOrdSet<T, MIN, MAX> {
    type Error = CollectionError;

    fn try_from(items: Vec<T>) -> Result<Self, Self::Error> {
        Self::new(items)
    }
}

impl<T, const MIN: usize, const MAX: usize> From<BoundedOrdSet<T, MIN, MAX>> for BTreeSet<T> {
    fn from(value: BoundedOrdSet<T, MIN, MAX>) -> Self {
        value.into_inner()
    }
}

#[cfg(test)]
mod tests {
    use super::BoundedOrdSet;
    use crate::CollectionError;
    use alloc::collections::BTreeSet;
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;

    fn set_5() -> BoundedOrdSet<i32, 0, 5> {
        BoundedOrdSet::new(vec![3, 1, 2]).unwrap()
    }

    #[test]
    fn accepts_unique_elements() {
        let s = set_5();
        assert_eq!(s.len(), 3);
        assert!(!s.is_empty());
        assert!(s.contains(&2));
        assert!(!s.contains(&9));
        assert!(BoundedOrdSet::<i32, 0, 5>::new(vec![]).unwrap().is_empty());
    }

    #[test]
    fn rejects_in_the_same_order_as_bounded_set() {
        assert_eq!(
            BoundedOrdSet::<i32, 0, 5>::new(vec![1, 2, 2]).unwrap_err(),
            CollectionError::Duplicate
        );
        assert_eq!(
            BoundedOrdSet::<i32, 2, 5>::new(vec![1]).unwrap_err(),
            CollectionError::TooFew { min: 2, actual: 1 }
        );
        // Too many wins over a duplicate, as in `BoundedSet`.
        assert_eq!(
            BoundedOrdSet::<i32, 0, 2>::new(vec![1, 1, 1]).unwrap_err(),
            CollectionError::TooMany { max: 2, actual: 3 }
        );
        assert_eq!(
            BoundedOrdSet::<i32, 5, 3>::new(vec![]).unwrap_err(),
            CollectionError::InvalidBounds { min: 5, max: 3 }
        );
    }

    #[test]
    fn exact_bounds_are_inclusive() {
        assert!(BoundedOrdSet::<i32, 3, 3>::new(vec![1, 2, 3]).is_ok());
        assert!(BoundedOrdSet::<i32, 3, 3>::new(vec![1, 2]).is_err());
        assert!(BoundedOrdSet::<i32, 3, 3>::new(vec![1, 2, 3, 4]).is_err());
        assert_eq!(BoundedOrdSet::<i32, 2, 8>::min_len(), 2);
        assert_eq!(BoundedOrdSet::<i32, 2, 8>::max_len(), 8);
    }

    #[test]
    fn insert_adds_ignores_and_rejects() {
        let mut s = BoundedOrdSet::<i32, 0, 4>::new(vec![3, 1, 2]).unwrap();
        assert!(!s.insert(2).unwrap());
        assert!(s.insert(4).unwrap());
        assert_eq!(s.len(), 4);
        assert_eq!(
            s.insert(5).unwrap_err(),
            CollectionError::TooMany { max: 4, actual: 5 }
        );
        // Re-inserting an existing element at capacity is still a no-op Ok(false).
        assert!(!s.insert(1).unwrap());
        assert_eq!(s.len(), 4);
    }

    #[test]
    fn remove_respects_the_minimum() {
        let mut s = BoundedOrdSet::<i32, 2, 5>::new(vec![1, 2, 3]).unwrap();
        assert!(!s.remove(&9).unwrap());
        assert!(s.remove(&2).unwrap());
        assert!(!s.contains(&2));
        assert_eq!(
            s.remove(&1).unwrap_err(),
            CollectionError::TooFew { min: 2, actual: 1 }
        );
        assert_eq!(s.len(), 2);
        // An absent element is a no-op even at the minimum.
        assert!(!s.remove(&9).unwrap());
    }

    #[test]
    fn lookups_accept_borrowed_forms() {
        let mut s =
            BoundedOrdSet::<String, 0, 4>::new(vec![String::from("b"), String::from("a")]).unwrap();
        assert!(s.contains("a"));
        assert!(s.remove("b").unwrap());
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn retain_is_all_or_nothing() {
        let mut s = BoundedOrdSet::<i32, 2, 10>::new(vec![4, 1, 3, 2]).unwrap();
        s.retain(|x| *x >= 2).unwrap();
        assert_eq!(s.iter().copied().collect::<Vec<_>>(), [2, 3, 4]);
        s.retain(|x| *x >= 3).unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(
            s.retain(|x| *x == 3).unwrap_err(),
            CollectionError::TooFew { min: 2, actual: 1 }
        );
        assert_eq!(s.iter().copied().collect::<Vec<_>>(), [3, 4]);
    }

    #[test]
    fn views_and_conversions() {
        let s = set_5();
        assert_eq!(s.iter().copied().collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(s.first(), Some(&1)); // through Deref
        assert_eq!(s.as_set(), &BTreeSet::from([1, 2, 3]));
        assert_eq!(BTreeSet::from(s.clone()), BTreeSet::from([1, 2, 3]));
        assert_eq!(s.into_inner(), BTreeSet::from([1, 2, 3]));
        assert!(BoundedOrdSet::<i32, 1, 3>::try_from(vec![2, 1]).is_ok());
        assert_eq!(
            BoundedOrdSet::<i32, 1, 3>::try_from(vec![1, 1]).unwrap_err(),
            CollectionError::Duplicate
        );
    }

    #[test]
    fn drain_returns_ascending_and_empties() {
        let mut s = BoundedOrdSet::<i32, 0, 10>::new(vec![3, 1, 2]).unwrap();
        assert_eq!(s.drain(), [1, 2, 3]);
        assert!(s.is_empty());
        assert!(s.drain().is_empty());
        assert!(s.insert(7).unwrap());
        assert_eq!(s.drain(), [7]);
    }
}
