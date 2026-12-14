//! Hybrid logical clock versions: `"{millis:013}:{counter:05}:{node}"`.
//!
//! They sort lexicographically in causal order, tolerate clock skew between devices
//! (a device that saw a newer version never issues an older one) and break ties by node id,
//! giving deterministic last-writer-wins merges on every device.

use crate::clock::Millis;

pub struct Hlc {
    last_ms: Millis,
    counter: u32,
    node: String,
}

const MAX_COUNTER: u32 = 99_999;

impl Hlc {
    pub fn new(node: String) -> Self {
        Self { last_ms: 0, counter: 0, node }
    }

    pub fn tick(&mut self, now: Millis) -> String {
        if now > self.last_ms {
            self.last_ms = now;
            self.counter = 0;
        } else if self.counter >= MAX_COUNTER {
            self.last_ms += 1;
            self.counter = 0;
        } else {
            self.counter += 1;
        }
        format!("{:013}:{:05}:{}", self.last_ms, self.counter, self.node)
    }

    /// Advances the clock past a version received from another device.
    pub fn observe(&mut self, version: &str) {
        if let Some((ms, counter, _)) = parse(version) {
            if (ms, counter) > (self.last_ms, self.counter) {
                self.last_ms = ms;
                self.counter = counter;
            }
        }
    }
}

pub fn parse(version: &str) -> Option<(Millis, u32, &str)> {
    let mut it = version.splitn(3, ':');
    let ms = it.next()?.parse().ok()?;
    let counter = it.next()?.parse().ok()?;
    let node = it.next()?;
    Some((ms, counter, node))
}

pub fn node_of(version: &str) -> Option<&str> {
    parse(version).map(|(_, _, n)| n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monotonic_and_sortable() {
        let mut h = Hlc::new("a".into());
        let v1 = h.tick(1000);
        let v2 = h.tick(1000);
        let v3 = h.tick(999); // clock went backwards
        let v4 = h.tick(2000);
        assert!(v1 < v2 && v2 < v3 && v3 < v4, "{v1} {v2} {v3} {v4}");
        assert_eq!(node_of(&v4), Some("a"));
    }

    #[test]
    fn observe_remote_future() {
        let mut h = Hlc::new("a".into());
        h.observe("0000000005000:00003:b");
        let v = h.tick(1000);
        assert!(v.as_str() > "0000000005000:00003:b", "{v}");
    }
}
