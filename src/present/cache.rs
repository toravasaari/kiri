//! `Lru`, a least-recently-used cache with a budget in bytes, for the slices
//! kiri has encoded and the pictures it prepared them from. A value can be
//! pinned, which keeps it through the shrinking: the frames of an animation
//! that plays are, so that a loop finds them.

use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;
use std::rc::Rc;

/// Values held by key, each with a weight in bytes; the budget is the sum of
/// the weights. When an insert goes over it, the values used longest ago go,
/// except those that are pinned: they stay until they are unpinned, and they
/// may take half the budget at most.
pub struct Lru<K, V> {
    budget: usize,
    weight: usize,
    /// The bytes of the values that are pinned, which are at most half the
    /// budget: the rest of it is for the values that come and go.
    pinned: usize,
    tick: u64,
    entries: HashMap<K, Entry<V>>,
}

struct Entry<V> {
    value: Rc<V>,
    weight: usize,
    used: u64,
    /// How many times it is pinned: while it is, it is not let go of.
    pins: u32,
}

impl<K: Hash + Eq + Clone, V> Lru<K, V> {
    /// An empty cache that holds at most `budget` bytes, one value over it
    /// at most: a value heavier than the budget is still kept, alone.
    pub fn new(budget: usize) -> Self {
        Self {
            budget,
            weight: 0,
            pinned: 0,
            tick: 0,
            entries: HashMap::new(),
        }
    }

    /// The value held for `key`, which counts as used now.
    pub fn get(&mut self, key: &K) -> Option<Rc<V>> {
        self.tick += 1;
        let entry = self.entries.get_mut(key)?;
        entry.used = self.tick;
        Some(Rc::clone(&entry.value))
    }

    /// Holds `value`, of `weight` bytes, for `key`, and lets go of the values
    /// used longest ago while the cache is over its budget.
    pub fn put(&mut self, key: K, value: V, weight: usize) -> Rc<V> {
        self.tick += 1;
        let value = Rc::new(value);
        let mut entry = Entry {
            value: Rc::clone(&value),
            weight,
            used: self.tick,
            pins: 0,
        };
        if let Some(old) = self.entries.get(&key) {
            // A value put again stays pinned, with its new weight.
            entry.pins = old.pins;
            self.weight -= old.weight;
            if old.pins > 0 {
                self.pinned = self.pinned - old.weight + weight;
            }
        }
        self.entries.insert(key, entry);
        self.weight += weight;
        if self.weight > self.budget {
            self.shrink();
        }
        value
    }

    /// Lets go of the oldest values until three quarters of the budget are
    /// left, so that the next puts do not each have to.
    fn shrink(&mut self) {
        let mut by_age: Vec<(u64, K)> = (self.entries.iter())
            .filter(|(_, entry)| entry.pins == 0)
            .map(|(key, entry)| (entry.used, key.clone()))
            .collect();
        by_age.sort_by_key(|(used, _)| *used);
        let target = self.budget / 4 * 3;
        // The newest value stays, though it alone may be over the budget.
        for (_, key) in by_age.iter().take(by_age.len().saturating_sub(1)) {
            if self.weight <= target {
                break;
            }
            if let Some(entry) = self.entries.remove(key) {
                self.weight -= entry.weight;
            }
        }
    }

    /// Pins the values held for `keys`, so that they stay while they are
    /// pinned: all of them, or none when the pinned bytes would pass the
    /// pin limit. A key that is not held is skipped. Whether they are
    /// pinned.
    pub fn pin_all(&mut self, keys: &[K]) -> bool {
        let mut new = std::collections::HashSet::new();
        let mut more = 0;
        for key in keys {
            if let Some(entry) = self.entries.get(key)
                && entry.pins == 0
                && new.insert(key)
            {
                more += entry.weight;
            }
        }
        if self.pinned + more > self.pin_share(1) {
            return false;
        }
        for key in keys {
            if let Some(entry) = self.entries.get_mut(key) {
                entry.pins += 1;
            }
        }
        self.pinned += more;
        true
    }

    /// Lets go of one pin of each of the values held for `keys`.
    pub fn unpin_all(&mut self, keys: &[K]) {
        for key in keys {
            if let Some(entry) = self.entries.get_mut(key)
                && entry.pins > 0
            {
                entry.pins -= 1;
                if entry.pins == 0 {
                    self.pinned -= entry.weight;
                }
            }
        }
    }

    /// What each of `share` holders may pin: its part of half the budget.
    pub fn pin_share(&self, share: usize) -> usize {
        self.budget / 2 / share.max(1)
    }

    /// Holds the values not held yet, from `values` as (key, value, weight),
    /// and pins them all as one group when `pinned`, as [`Lru::pin_all`]
    /// does.
    pub fn adopt(&mut self, values: Vec<(K, V, usize)>, pinned: bool) {
        let mut keys = Vec::with_capacity(values.len());
        for (key, value, weight) in values {
            keys.push(key.clone());
            if self.get(&key).is_some() {
                continue;
            }
            self.put(key, value, weight);
        }
        if pinned {
            self.pin_all(&keys);
        }
    }

    /// The keys held of each of `wanted`, by the part of the key that `of`
    /// gives, in the order of `wanted`: a value that nothing is held of has
    /// no keys and is left out.
    pub fn keys_of<I: Eq + Hash>(&self, wanted: &[I], of: impl Fn(&K) -> I) -> Vec<Vec<K>> {
        let mut by_part: HashMap<I, Vec<K>> = HashMap::new();
        for key in self.entries.keys() {
            by_part.entry(of(key)).or_default().push(key.clone());
        }
        (wanted.iter())
            .filter_map(|part| by_part.get(part).cloned())
            .collect()
    }

    /// Lets go of every value, pinned or not, and keeps the budget.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.weight = 0;
        self.pinned = 0;
    }

    /// The bytes of the values that are pinned.
    #[cfg(test)]
    pub fn pinned(&self) -> usize {
        self.pinned
    }

    /// How many values are held.
    #[cfg(test)]
    #[allow(clippy::len_without_is_empty, reason = "only tests ask for the count")]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// The bytes held.
    #[cfg(test)]
    pub fn weight(&self) -> usize {
        self.weight
    }
}

impl<K, V> Default for Lru<K, V> {
    fn default() -> Self {
        Self {
            budget: 0,
            weight: 0,
            pinned: 0,
            tick: 0,
            entries: HashMap::new(),
        }
    }
}

impl<K, V> fmt::Debug for Lru<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Lru")
            .field("values", &self.entries.len())
            .field("bytes", &self.weight)
            .field("budget", &self.budget)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_values_used_longest_ago_go_first_when_the_budget_is_passed() {
        let mut cache: Lru<u32, &str> = Lru::new(100);
        cache.put(1, "a", 30);
        cache.put(2, "b", 30);
        cache.put(3, "c", 30);
        // Using 1 makes 2 the oldest, then 3.
        assert!(cache.get(&1).is_some());
        cache.put(4, "d", 30);
        assert!(cache.get(&2).is_none() && cache.get(&3).is_none());
        assert!(cache.get(&1).is_some() && cache.get(&4).is_some());
        assert!(cache.weight() <= 100);
    }

    #[test]
    fn a_value_heavier_than_the_budget_is_kept_alone() {
        let mut cache: Lru<u32, &str> = Lru::new(10);
        cache.put(1, "a", 4);
        cache.put(2, "b", 50);
        assert_eq!(cache.len(), 1);
        assert!(cache.get(&2).is_some());
    }

    #[test]
    fn putting_under_a_key_again_replaces_its_weight() {
        let mut cache: Lru<u32, &str> = Lru::new(100);
        cache.put(1, "a", 40);
        cache.put(1, "b", 10);
        assert_eq!((cache.len(), cache.weight()), (1, 10));
        assert_eq!(*cache.get(&1).unwrap(), "b");
    }

    #[test]
    fn a_pinned_value_stays_when_the_budget_is_passed() {
        let mut cache: Lru<u32, &str> = Lru::new(100);
        cache.put(1, "a", 30);
        assert!(cache.pin_all(&[1]));
        for key in 2..8 {
            cache.put(key, "x", 30);
        }
        assert!(cache.get(&1).is_some(), "the oldest value is pinned");
        assert!(cache.weight() <= 100);
        assert_eq!(cache.pinned(), 30);
    }

    #[test]
    fn pins_stop_at_half_the_budget_and_a_group_is_pinned_whole_or_not_at_all() {
        let mut cache: Lru<u32, &str> = Lru::new(100);
        for key in 1..=4 {
            cache.put(key, "a", 20);
        }
        cache.put(5, "small", 10);
        assert!(cache.pin_all(&[1, 2]), "40 of 50 bytes");
        assert!(!cache.pin_all(&[3, 4]), "the group would make 80");
        assert_eq!(cache.pinned(), 40, "none of the group is pinned");
        assert!(!cache.pin_all(&[3]), "60 is over half");
        assert!(cache.pin_all(&[5]), "one that fits is pinned alone");
        assert_eq!(cache.pinned(), 50);

        // Adopting a group holds the values not held yet and pins them as one
        // group, or none of them when the group does not fit.
        let mut cache: Lru<u32, &str> = Lru::new(100);
        cache.put(1, "a", 20);
        cache.adopt(vec![(1, "a", 20), (2, "b", 20)], true);
        assert_eq!(cache.len(), 2, "1 is held already, 2 is put");
        assert_eq!(cache.pinned(), 40, "both are pinned as one group");
        cache.adopt(vec![(1, "z", 20)], false);
        assert_eq!(cache.get(&1).as_deref(), Some(&"a"), "a held value is kept");
        cache.adopt(vec![(3, "c", 30), (4, "d", 30)], true);
        assert_eq!(cache.pinned(), 40, "the group would make 100");
        assert_eq!(cache.len(), 4);
    }

    #[test]
    fn a_value_that_is_unpinned_goes_like_any_other() {
        let mut cache: Lru<u32, &str> = Lru::new(100);
        cache.put(1, "a", 30);
        cache.pin_all(&[1]);
        cache.pin_all(&[1]);
        cache.unpin_all(&[1]);
        assert_eq!(cache.pinned(), 30, "pinned twice, let go once");
        cache.unpin_all(&[1]);
        assert_eq!(cache.pinned(), 0);
        for key in 2..8 {
            cache.put(key, "x", 30);
        }
        assert!(cache.get(&1).is_none());
    }

    #[test]
    fn values_put_beside_a_full_pin_budget_still_find_room() {
        let mut cache: Lru<u32, &str> = Lru::new(100);
        for key in 1..=5 {
            cache.put(key, "pinned", 10);
        }
        assert!(cache.pin_all(&[1, 2, 3, 4, 5]), "a full pin budget of 50");
        for key in 10..40 {
            cache.put(key, "still", 10);
        }
        assert!(cache.weight() <= 100, "{}", cache.weight());
        assert!(cache.get(&39).is_some() && cache.get(&38).is_some());
        assert!((1..=5).all(|key| cache.get(&key).is_some()));
    }

    #[test]
    fn clear_lets_go_of_every_value_and_keeps_the_budget() {
        let mut cache: Lru<u32, &str> = Lru::new(100);
        cache.put(1, "a", 30);
        cache.put(2, "b", 30);
        cache.pin_all(&[1]);
        cache.clear();
        assert_eq!((cache.len(), cache.weight(), cache.pinned()), (0, 0, 0));
        // The budget is still 100: a fourth value of 30 lets the oldest go.
        for key in 3..=6 {
            cache.put(key, "x", 30);
        }
        assert_eq!((cache.len(), cache.weight()), (2, 60));
    }

    #[test]
    fn a_pinned_value_put_again_stays_pinned_with_its_new_weight() {
        let mut cache: Lru<u32, &str> = Lru::new(100);
        cache.put(1, "a", 30);
        cache.pin_all(&[1]);
        cache.put(1, "b", 10);
        assert_eq!(cache.pinned(), 10);
        cache.unpin_all(&[1]);
        assert_eq!(cache.pinned(), 0);
    }
}
