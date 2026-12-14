use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

pub struct Queue {
    tracks: Vec<String>,
    order: Vec<usize>,     // playback order as indices into `tracks`
    cursor: Option<usize>, // current position inside `order`
    shuffle: bool,
    repeat: RepeatMode,
}

impl Queue {
    pub fn new() -> Self {
        Self {
            tracks: Vec::new(),
            order: Vec::new(),
            cursor: None,
            shuffle: false,
            repeat: RepeatMode::Off,
        }
    }

    pub fn add(&mut self, paths: Vec<String>) {
        let start = self.tracks.len();
        self.tracks.extend(paths);
        let mut added: Vec<usize> = (start..self.tracks.len()).collect();
        if self.shuffle {
            shuffle_slice(&mut added, clock_seed());
        }
        self.order.extend(added);
    }

    pub fn current(&self) -> Option<usize> {
        self.cursor.and_then(|pos| self.order.get(pos).copied())
    }

    // Path of the current track, if there is one.
    pub fn current_path(&self) -> Option<String> {
        let index = self.current()?;
        self.tracks.get(index).cloned()
    }

    pub fn set_repeat(&mut self, mode: RepeatMode) {
        self.repeat = mode;
    }

    pub fn set_shuffle(&mut self, enabled: bool) {
        self.set_shuffle_with_seed(enabled, clock_seed());
    }

    fn set_shuffle_with_seed(&mut self, enabled: bool, seed: u64) {
        if self.shuffle == enabled {
            return;
        }
        self.shuffle = enabled;
        let current_track = self.current();

        if enabled {
            self.order = (0..self.tracks.len()).collect();
            if let Some(curr) = current_track {
                // Keep the playing track at position 0 and shuffle everything after it
                self.order.swap(0, curr);
                shuffle_slice(&mut self.order[1..], seed);
                self.cursor = Some(0);
            } else {
                shuffle_slice(&mut self.order, seed);
                self.cursor = None;
            }
        } else {
            self.order = (0..self.tracks.len()).collect();
            self.cursor = current_track;
        }
    }

    // Makes `index` the current track and returns its path.
    // When shuffle is on, puts `index` first and shuffles the remaining tracks after it.
    pub fn select(&mut self, index: usize) -> Option<String> {
        let path = self.tracks.get(index)?.clone();
        if self.shuffle {
            self.order = (0..self.tracks.len()).collect();
            self.order.swap(0, index);
            shuffle_slice(&mut self.order[1..], clock_seed());
            self.cursor = Some(0);
        } else {
            self.cursor = Some(index);
        }
        Some(path)
    }

    // Picks a random starting track when shuffle is enabled.
    pub fn start_shuffled(&mut self) -> Option<String> {
        self.start_shuffled_with_seed(clock_seed())
    }

    fn start_shuffled_with_seed(&mut self, seed: u64) -> Option<String> {
        if self.tracks.is_empty() {
            return None;
        }
        self.order = (0..self.tracks.len()).collect();
        shuffle_slice(&mut self.order, seed);
        self.cursor = Some(0);
        self.current_path()
    }

    // Moves to the next track (manual skip). Wraps around in RepeatMode::All;
    // returns None at the end of the queue otherwise.
    pub fn next(&mut self) -> Option<String> {
        if self.order.is_empty() {
            return None;
        }
        let next_pos = match self.cursor {
            Some(pos) if pos + 1 < self.order.len() => pos + 1,
            Some(_) => {
                if self.repeat == RepeatMode::All {
                    if self.shuffle {
                        shuffle_slice(&mut self.order, clock_seed());
                    }
                    0
                } else {
                    return None;
                }
            }
            None => 0,
        };
        self.cursor = Some(next_pos);
        self.current_path()
    }

    // Advances automatically when a song ends: repeats the current track in
    // RepeatMode::One, otherwise behaves like `next()`.
    pub fn auto_next(&mut self) -> Option<String> {
        if self.cursor.is_some() && self.repeat == RepeatMode::One {
            return self.current_path();
        }
        self.next()
    }

    // Moves to the previous track (restarts the first one, or wraps in RepeatMode::All).
    pub fn previous(&mut self) -> Option<String> {
        if self.order.is_empty() {
            return None;
        }
        let prev_pos = match self.cursor {
            Some(0) => {
                if self.repeat == RepeatMode::All {
                    self.order.len() - 1
                } else {
                    0
                }
            }
            Some(pos) => pos - 1,
            None => return None,
        };
        self.cursor = Some(prev_pos);
        self.current_path()
    }

    // Removes any track found in `removed`. Keeps `current` pointing at the
    // same song if it survived, or returns `true` if the current song was removed.
    pub fn remove_paths(&mut self, removed: &HashSet<String>) -> bool {
        if removed.is_empty() {
            return false;
        }
        let current_track = self.current();
        let mut remap = vec![None; self.tracks.len()];
        let mut kept = Vec::with_capacity(self.tracks.len());
        for (old_idx, track) in self.tracks.drain(..).enumerate() {
            if !removed.contains(&track) {
                remap[old_idx] = Some(kept.len());
                kept.push(track);
            }
        }
        self.tracks = kept;

        let current_removed = current_track.is_some_and(|idx| remap[idx].is_none());
        let old_cursor = self.cursor;
        let mut new_cursor = None;
        let mut new_order = Vec::with_capacity(self.order.len());
        for (pos, old_idx) in self.order.iter().copied().enumerate() {
            if let Some(new_idx) = remap[old_idx] {
                if old_cursor == Some(pos) && !current_removed {
                    new_cursor = Some(new_order.len());
                }
                new_order.push(new_idx);
            }
        }
        self.order = new_order;
        self.cursor = new_cursor;
        current_removed
    }
}

fn clock_seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
}

// Fisher-Yates shuffle driven by a tiny SplitMix64 PRNG (no external crate needed).
fn shuffle_slice<T>(items: &mut [T], mut state: u64) {
    if items.len() <= 1 {
        return;
    }
    if state == 0 {
        state = 0x9e37_79b9_7f4a_7c15;
    }
    for i in (1..items.len()).rev() {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        let j = (z as usize) % (i + 1);
        items.swap(i, j);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue_with(names: &[&str], current: Option<usize>) -> Queue {
        let mut queue = Queue::new();
        queue.add(names.iter().map(|n| n.to_string()).collect());
        if let Some(i) = current {
            queue.select(i);
        }
        queue
    }

    #[test]
    fn removing_earlier_track_keeps_current_track_aligned() {
        let mut queue = queue_with(&["a.mp3", "b.mp3", "c.mp3"], Some(2));
        let removed = HashSet::from(["a.mp3".to_string()]);
        assert!(!queue.remove_paths(&removed));
        assert_eq!(queue.current(), Some(1));
        assert_eq!(queue.current_path().as_deref(), Some("c.mp3"));
        assert_eq!(queue.tracks, vec!["b.mp3", "c.mp3"]);
    }

    #[test]
    fn removing_current_track_clears_current_and_reports_it() {
        let mut queue = queue_with(&["a.mp3", "b.mp3", "c.mp3"], Some(1));
        let removed = HashSet::from(["b.mp3".to_string()]);
        assert!(queue.remove_paths(&removed));
        assert_eq!(queue.current(), None);
        assert_eq!(queue.tracks, vec!["a.mp3", "c.mp3"]);
    }

    #[test]
    fn shuffle_keeps_current_track_first_and_unshuffle_restores_order() {
        let mut queue = queue_with(&["0", "1", "2", "3", "4"], Some(2));
        queue.set_shuffle_with_seed(true, 42);
        assert_eq!(queue.current_path().as_deref(), Some("2"));

        // Collect all songs reachable via `next()`: every song plays once
        let mut played = vec![queue.current_path().unwrap()];
        while let Some(path) = queue.next() {
            played.push(path);
        }
        assert_eq!(played.len(), 5);
        let unique: HashSet<&String> = played.iter().collect();
        assert_eq!(unique.len(), 5);

        // Turning shuffle off restores sequential order from the current track
        queue.select(3);
        queue.set_shuffle_with_seed(false, 42);
        assert_eq!(queue.current_path().as_deref(), Some("3"));
        assert_eq!(queue.next().as_deref(), Some("4"));
        assert_eq!(queue.next(), None);
    }

    #[test]
    fn repeat_all_wraps_and_repeat_one_loops_on_auto_next() {
        let mut queue = queue_with(&["a", "b"], Some(1));
        queue.set_repeat(RepeatMode::All);
        assert_eq!(queue.next().as_deref(), Some("a"));
        assert_eq!(queue.previous().as_deref(), Some("b"));

        queue.set_repeat(RepeatMode::One);
        assert_eq!(queue.auto_next().as_deref(), Some("b"));
        assert_eq!(queue.next(), None); // manual next at end still stops
    }

    #[test]
    fn start_shuffled_picks_a_track_and_plays_all() {
        let mut queue = queue_with(&["a", "b", "c", "d"], None);
        queue.set_shuffle_with_seed(true, 99);
        assert!(queue.start_shuffled_with_seed(99).is_some());
        let mut count = 1;
        while queue.next().is_some() {
            count += 1;
        }
        assert_eq!(count, 4);
    }
}