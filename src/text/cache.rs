//! A small least-recently-used cache from input text to processed text.
//!
//! O(1) `get`/`put` through a hash map into a slab with an intrusive doubly linked list.
//! `defaults.lru-cache-size` sets the capacity. Keys longer than [`MAX_KEY_BYTES`] are never
//! stored, so a few huge lines cannot pin a lot of memory.

use std::collections::HashMap;

/// Longest key (in bytes) that is cached.
pub const MAX_KEY_BYTES: usize = 4096;

const NIL: usize = usize::MAX;

#[derive(Debug)]
struct Node {
    key: String,
    value: String,
    prev: usize,
    next: usize,
}

/// The cache. Not synchronised; wrap it in a `Mutex`.
#[derive(Debug)]
pub struct LruCache {
    capacity: usize,
    map: HashMap<String, usize>,
    nodes: Vec<Node>,
    free: Vec<usize>,
    /// Most recently used.
    head: usize,
    /// Least recently used.
    tail: usize,
}

impl LruCache {
    /// A cache holding at most `capacity` entries (a capacity of 0 caches nothing).
    #[must_use]
    pub fn new(capacity: usize) -> LruCache {
        LruCache {
            capacity,
            map: HashMap::new(),
            nodes: Vec::new(),
            free: Vec::new(),
            head: NIL,
            tail: NIL,
        }
    }

    /// The capacity.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// The number of entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Whether nothing is cached.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Drops everything.
    pub fn clear(&mut self) {
        self.map.clear();
        self.nodes.clear();
        self.free.clear();
        self.head = NIL;
        self.tail = NIL;
    }

    /// The cached value; marks the entry as most recently used.
    pub fn get(&mut self, key: &str) -> Option<&str> {
        let idx = *self.map.get(key)?;
        self.detach(idx);
        self.push_front(idx);
        Some(self.nodes[idx].value.as_str())
    }

    /// Whether `key` is cached (does not touch the order).
    #[must_use]
    pub fn contains(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }

    /// Stores a value, evicting the least recently used entry when full.
    pub fn put(&mut self, key: &str, value: String) {
        if self.capacity == 0 || key.len() > MAX_KEY_BYTES {
            return;
        }
        if let Some(&idx) = self.map.get(key) {
            self.nodes[idx].value = value;
            self.detach(idx);
            self.push_front(idx);
            return;
        }
        if self.map.len() >= self.capacity {
            self.evict_tail();
        }
        let node = Node {
            key: key.to_owned(),
            value,
            prev: NIL,
            next: NIL,
        };
        let idx = match self.free.pop() {
            Some(i) => {
                self.nodes[i] = node;
                i
            }
            None => {
                self.nodes.push(node);
                self.nodes.len() - 1
            }
        };
        self.map.insert(key.to_owned(), idx);
        self.push_front(idx);
    }

    fn evict_tail(&mut self) {
        let idx = self.tail;
        if idx == NIL {
            return;
        }
        self.detach(idx);
        let key = std::mem::take(&mut self.nodes[idx].key);
        self.nodes[idx].value = String::new();
        self.map.remove(&key);
        self.free.push(idx);
    }

    fn detach(&mut self, idx: usize) {
        let (prev, next) = (self.nodes[idx].prev, self.nodes[idx].next);
        if prev == NIL {
            if self.head == idx {
                self.head = next;
            }
        } else {
            self.nodes[prev].next = next;
        }
        if next == NIL {
            if self.tail == idx {
                self.tail = prev;
            }
        } else {
            self.nodes[next].prev = prev;
        }
        self.nodes[idx].prev = NIL;
        self.nodes[idx].next = NIL;
    }

    fn push_front(&mut self, idx: usize) {
        self.nodes[idx].prev = NIL;
        self.nodes[idx].next = self.head;
        if self.head != NIL {
            self.nodes[self.head].prev = idx;
        }
        self.head = idx;
        if self.tail == NIL {
            self.tail = idx;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys_in_order(c: &LruCache) -> Vec<String> {
        let mut out = Vec::new();
        let mut i = c.head;
        while i != NIL {
            out.push(c.nodes[i].key.clone());
            i = c.nodes[i].next;
        }
        out
    }

    #[test]
    fn stores_and_returns() {
        let mut c = LruCache::new(3);
        assert!(c.is_empty());
        c.put("a", "1".into());
        assert_eq!(c.get("a"), Some("1"));
        assert_eq!(c.get("b"), None);
        assert_eq!(c.len(), 1);
        assert!(c.contains("a"));
    }

    #[test]
    fn evicts_least_recently_used() {
        let mut c = LruCache::new(3);
        for k in ["a", "b", "c"] {
            c.put(k, k.to_uppercase());
        }
        assert_eq!(c.get("a"), Some("A"));
        c.put("d", "D".into());
        assert!(!c.contains("b"));
        assert_eq!(keys_in_order(&c), vec!["d", "a", "c"]);
        assert_eq!(c.len(), 3);
    }

    #[test]
    fn overwrite_keeps_size_and_refreshes() {
        let mut c = LruCache::new(2);
        c.put("a", "1".into());
        c.put("b", "2".into());
        c.put("a", "9".into());
        assert_eq!(c.len(), 2);
        c.put("c", "3".into());
        assert!(c.contains("a") && c.contains("c") && !c.contains("b"));
        assert_eq!(c.get("a"), Some("9"));
    }

    #[test]
    fn capacity_one_and_zero() {
        let mut c = LruCache::new(1);
        c.put("a", "1".into());
        c.put("b", "2".into());
        assert_eq!(c.len(), 1);
        assert_eq!(c.get("b"), Some("2"));
        let mut z = LruCache::new(0);
        z.put("a", "1".into());
        assert!(z.is_empty());
        assert_eq!(z.get("a"), None);
    }

    #[test]
    fn size_is_respected_under_churn() {
        let mut c = LruCache::new(5);
        for i in 0..1000 {
            c.put(&format!("k{i}"), format!("v{i}"));
            assert!(c.len() <= 5);
        }
        assert_eq!(c.len(), 5);
        assert!(c.nodes.len() <= 5);
        for i in 995..1000 {
            assert_eq!(c.get(&format!("k{i}")), Some(format!("v{i}").as_str()));
        }
        assert!(!c.contains("k994"));
    }

    #[test]
    fn huge_keys_are_not_cached_and_unicode_works() {
        let mut c = LruCache::new(4);
        c.put(&"x".repeat(MAX_KEY_BYTES + 1), "v".into());
        assert!(c.is_empty());
        c.put(&"y".repeat(MAX_KEY_BYTES), "v".into());
        assert_eq!(c.len(), 1);
        c.put("ünï€", "ok".into());
        assert_eq!(c.get("ünï€"), Some("ok"));
        c.put("", "empty".into());
        assert_eq!(c.get(""), Some("empty"));
    }

    #[test]
    fn clear_resets() {
        let mut c = LruCache::new(2);
        c.put("a", "1".into());
        c.clear();
        assert!(c.is_empty());
        c.put("b", "2".into());
        assert_eq!(c.get("b"), Some("2"));
        assert_eq!(c.capacity(), 2);
    }
}
