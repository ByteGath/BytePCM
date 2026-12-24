// SPDX-License-Identifier: AGPL-3.0-only

//! Play-order queue state for a local music player.
//!
//! Manages track order (preserving duplicates), active selection, repeat modes,
//! and upcoming-only shuffle with best-effort restoration of the original order.

use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Repeat behavior when advancing or stepping backward in a [`Queue`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    /// Stop at queue boundaries without wrapping.
    #[default]
    Off,
    /// Wrap from the end to the start and from the start to the end.
    All,
    /// Repeat the current track on natural track end only.
    One,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct ShuffleEntry {
    id: i64,
    rank: usize,
}

/// Persistent play-order queue storing stable track IDs in playback order.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Queue {
    /// Track IDs in current play order. Duplicates are preserved.
    pub items: Vec<i64>,
    /// Index of the currently selected track in `items`.
    pub index: Option<usize>,
    /// Whether upcoming items are shuffled.
    pub shuffle: bool,
    /// Repeat policy for track progression.
    pub repeat: Repeat,
    #[serde(skip_serializing_if = "Option::is_none")]
    shuffle_state: Option<Vec<ShuffleEntry>>,
}

impl Queue {
    /// Returns the currently selected track ID, or `None` if empty or invalid.
    pub fn current(&self) -> Option<i64> {
        self.index.and_then(|i| self.items.get(i).copied())
    }

    /// Replaces the queue contents and selects `index` while preserving
    /// `shuffle` and `repeat` preferences.
    ///
    /// If `items` is empty, `index` becomes `None`. Otherwise, an out-of-bounds
    /// `index` is clamped to the last track. When `shuffle` is enabled, items
    /// after the selected track are shuffled.
    pub fn replace(&mut self, items: Vec<i64>, index: usize) {
        self.items = items;
        self.shuffle_state = None;
        if self.items.is_empty() {
            self.index = None;
            return;
        }
        self.index = Some(index.min(self.items.len() - 1));
        if self.shuffle {
            self.init_and_shuffle_upcoming();
        }
    }

    /// Appends track IDs to the end of the queue without changing selection.
    pub fn append(&mut self, ids: Vec<i64>) {
        self.normalize_stale_index();
        if ids.is_empty() {
            return;
        }
        if self.shuffle && self.is_shuffle_state_valid() {
            let needs_compact = match self.shuffle_state.as_ref() {
                Some(s) => s.iter().any(|e| e.rank > usize::MAX - ids.len()),
                None => false,
            };
            if needs_compact {
                self.compact_shuffle_ranks();
            }
            if let Some(state) = self.shuffle_state.as_mut() {
                let mut next_rank = state
                    .iter()
                    .map(|e| e.rank)
                    .max()
                    .map(|m| m.saturating_add(1))
                    .unwrap_or(0);
                for &id in &ids {
                    state.push(ShuffleEntry {
                        id,
                        rank: next_rank,
                    });
                    next_rank = next_rank.saturating_add(1);
                }
            }
        } else {
            self.shuffle_state = None;
        }
        self.items.extend(ids);
    }

    /// Inserts track IDs immediately after the currently selected track, or at
    /// the front if nothing is selected. Preserves the selected track index.
    pub fn play_next(&mut self, ids: Vec<i64>) {
        self.normalize_stale_index();
        if ids.is_empty() {
            return;
        }
        let insert_at = match self.index {
            Some(i) => i + 1,
            None => 0,
        };
        let count = ids.len();
        if self.shuffle && self.is_shuffle_state_valid() {
            let needs_compact = match self.shuffle_state.as_ref() {
                Some(s) => s.iter().any(|e| e.rank > usize::MAX - count),
                None => false,
            };
            if needs_compact {
                self.compact_shuffle_ranks();
            }
            let anchor = self
                .index
                .and_then(|i| self.shuffle_state.as_ref()?.get(i))
                .map(|e| e.rank.saturating_add(1))
                .unwrap_or(0);
            if let Some(state) = self.shuffle_state.as_mut() {
                for entry in state.iter_mut() {
                    if entry.rank >= anchor {
                        entry.rank = entry.rank.saturating_add(count);
                    }
                }
                let new_entries: Vec<ShuffleEntry> = ids
                    .iter()
                    .enumerate()
                    .map(|(offset, &id)| ShuffleEntry {
                        id,
                        rank: anchor.saturating_add(offset),
                    })
                    .collect();
                state.splice(insert_at..insert_at, new_entries);
            }
        } else {
            self.shuffle_state = None;
        }
        self.items.splice(insert_at..insert_at, ids);
    }

    /// Selects the track at `index`. Returns `false` without changing state if
    /// `index` is out of bounds.
    pub fn jump(&mut self, index: usize) -> bool {
        if index >= self.items.len() {
            return false;
        }
        self.index = Some(index);
        true
    }

    /// Advances playback selection and returns the newly selected track ID.
    ///
    /// When `natural` is `true` and `repeat` is [`Repeat::One`], the current
    /// track is returned again. Manual skips (`natural == false`) bypass
    /// [`Repeat::One`]. At the end of the queue, [`Repeat::All`] wraps to index
    /// `0`, while [`Repeat::Off`] and bypassed [`Repeat::One`] return `None`
    /// and preserve the last selection.
    pub fn advance(&mut self, natural: bool) -> Option<i64> {
        if self.items.is_empty() {
            self.index = None;
            return None;
        }
        let len = self.items.len();
        match self.valid_index() {
            None => {
                self.index = Some(0);
                Some(self.items[0])
            }
            Some(i) => {
                if natural && self.repeat == Repeat::One {
                    self.index = Some(i);
                    return Some(self.items[i]);
                }
                if i + 1 < len {
                    self.index = Some(i + 1);
                    Some(self.items[i + 1])
                } else if self.repeat == Repeat::All {
                    self.index = Some(0);
                    Some(self.items[0])
                } else {
                    self.index = Some(i);
                    None
                }
            }
        }
    }

    /// Moves playback selection backward and returns the newly selected track ID.
    ///
    /// At index `0`, returns `None` (preserving index `0`) unless `repeat` is
    /// [`Repeat::All`], which wraps to the last track.
    pub fn previous(&mut self) -> Option<i64> {
        if self.items.is_empty() {
            self.index = None;
            return None;
        }
        match self.valid_index() {
            Some(0) => {
                if self.repeat == Repeat::All {
                    let last = self.items.len() - 1;
                    self.index = Some(last);
                    Some(self.items[last])
                } else {
                    self.index = Some(0);
                    None
                }
            }
            Some(i) => {
                self.index = Some(i - 1);
                Some(self.items[i - 1])
            }
            None => {
                self.index = None;
                None
            }
        }
    }

    /// Enables or disables shuffle for upcoming tracks only.
    ///
    /// Enabling shuffle preserves already-played history and the current track
    /// while reordering upcoming items. Disabling shuffle restores the original
    /// upcoming order when valid saved ordering state is available; otherwise
    /// it falls back safely to the current order.
    pub fn set_shuffle(&mut self, on: bool) {
        self.normalize_stale_index();
        if on == self.shuffle {
            return;
        }
        if on {
            self.shuffle = true;
            self.init_and_shuffle_upcoming();
        } else {
            self.shuffle = false;
            self.restore_upcoming_order();
        }
    }

    /// Cycles repeat mode in order: `Off -> All -> One -> Off`.
    pub fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
    }

    /// Moves the item at `from` to `to`, updating `index` so the selected track
    /// remains selected. Returns `false` if either index is out of bounds.
    pub fn move_item(&mut self, from: usize, to: usize) -> bool {
        let len = self.items.len();
        if from >= len || to >= len {
            return false;
        }
        self.normalize_stale_index();
        if from == to {
            return true;
        }
        let keep_shuffle = self.shuffle && self.is_shuffle_state_valid();
        let item = self.items.remove(from);
        self.items.insert(to, item);
        if keep_shuffle {
            if let Some(state) = self.shuffle_state.as_mut() {
                let entry = state.remove(from);
                state.insert(to, entry);
            }
        } else {
            self.shuffle_state = None;
        }
        if let Some(idx) = self.index {
            self.index = Some(if idx == from {
                to
            } else if from < idx && idx <= to {
                idx - 1
            } else if to <= idx && idx < from {
                idx + 1
            } else {
                idx
            });
        }
        true
    }

    /// Removes the item at `index`, updating `index` to keep the selected track
    /// selected (or falling back to the next/last valid track if the selected
    /// item itself is removed). Returns `false` if `index` is out of bounds.
    pub fn remove_at(&mut self, index: usize) -> bool {
        if index >= self.items.len() {
            return false;
        }
        self.normalize_stale_index();
        let keep_shuffle = self.shuffle && self.is_shuffle_state_valid();
        self.items.remove(index);
        if keep_shuffle {
            if let Some(state) = self.shuffle_state.as_mut() {
                state.remove(index);
            }
        } else {
            self.shuffle_state = None;
        }
        self.index = if self.items.is_empty() {
            None
        } else {
            self.index.map(|idx| {
                if index < idx {
                    idx - 1
                } else if index == idx {
                    idx.min(self.items.len() - 1)
                } else {
                    idx
                }
            })
        };
        true
    }

    /// Retains only tracks whose IDs are contained in `valid`, keeping order
    /// and duplicates while updating `index` safely.
    pub fn retain_valid(&mut self, valid: &HashSet<i64>) {
        let old_index = self.valid_index();
        let old_state = if self.shuffle && self.is_shuffle_state_valid() {
            self.shuffle_state.take()
        } else {
            self.shuffle_state = None;
            None
        };
        let mut new_items = Vec::with_capacity(self.items.len());
        let mut new_state = old_state.as_ref().map(|s| Vec::with_capacity(s.len()));
        let mut retained_before = 0usize;
        for (i, &id) in self.items.iter().enumerate() {
            if valid.contains(&id) {
                if let Some(old_idx) = old_index {
                    if i < old_idx {
                        retained_before += 1;
                    }
                }
                new_items.push(id);
                if let (Some(src), Some(dst)) = (old_state.as_ref(), new_state.as_mut()) {
                    if let Some(&entry) = src.get(i) {
                        dst.push(entry);
                    }
                }
            }
        }
        self.items = new_items;
        self.shuffle_state = new_state;
        self.index = match (old_index, self.items.is_empty()) {
            (Some(_), false) => Some(retained_before.min(self.items.len() - 1)),
            _ => None,
        };
    }

    /// Clears all items and the active selection while preserving `shuffle` and
    /// `repeat` preferences.
    pub fn clear(&mut self) {
        self.items.clear();
        self.index = None;
        self.shuffle_state = None;
    }

    fn valid_index(&self) -> Option<usize> {
        self.index.filter(|&i| i < self.items.len())
    }

    fn normalize_stale_index(&mut self) {
        self.index = self.valid_index();
    }

    fn is_shuffle_state_valid(&self) -> bool {
        let Some(state) = self.shuffle_state.as_ref() else {
            return false;
        };
        state.len() == self.items.len()
            && state
                .iter()
                .zip(self.items.iter())
                .all(|(entry, &id)| entry.id == id)
    }

    fn compact_shuffle_ranks(&mut self) {
        if let Some(state) = self.shuffle_state.as_mut() {
            let mut order: Vec<usize> = (0..state.len()).collect();
            order.sort_by_key(|&i| state[i].rank);
            for (new_rank, idx) in order.into_iter().enumerate() {
                state[idx].rank = new_rank;
            }
        }
    }

    fn init_and_shuffle_upcoming(&mut self) {
        let len = self.items.len();
        let mut state: Vec<ShuffleEntry> = self
            .items
            .iter()
            .enumerate()
            .map(|(rank, &id)| ShuffleEntry { id, rank })
            .collect();
        let split = match self.index {
            Some(i) if i < len => i + 1,
            _ => 0,
        };
        if len.saturating_sub(split) > 1 {
            let mut order: Vec<usize> = (split..len).collect();
            let mut rng = rand::rng();
            order.shuffle(&mut rng);
            let shuffled_items: Vec<i64> = order.iter().map(|&idx| self.items[idx]).collect();
            let shuffled_state: Vec<ShuffleEntry> = order.iter().map(|&idx| state[idx]).collect();
            self.items[split..].copy_from_slice(&shuffled_items);
            state[split..].copy_from_slice(&shuffled_state);
        }
        self.shuffle_state = Some(state);
    }

    fn restore_upcoming_order(&mut self) {
        let Some(mut state) = self.shuffle_state.take() else {
            return;
        };
        if state.len() != self.items.len()
            || !state
                .iter()
                .zip(self.items.iter())
                .all(|(entry, &id)| entry.id == id)
        {
            return;
        }
        let split = match self.index {
            Some(i) if i < self.items.len() => i + 1,
            _ => 0,
        };
        if self.items.len().saturating_sub(split) > 1 {
            let upcoming = &mut state[split..];
            upcoming.sort_by_key(|entry| entry.rank);
            for (dst, entry) in self.items[split..].iter_mut().zip(upcoming.iter()) {
                *dst = entry.id;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted_copy(items: &[i64]) -> Vec<i64> {
        let mut copy = items.to_vec();
        copy.sort_unstable();
        copy
    }

    #[test]
    fn default_state_and_empty_operations() {
        let mut q = Queue::default();
        assert!(q.items.is_empty());
        assert_eq!(q.index, None);
        assert!(!q.shuffle);
        assert_eq!(q.repeat, Repeat::Off);
        assert_eq!(q.current(), None);
        assert_eq!(q.advance(true), None);
        assert_eq!(q.advance(false), None);
        assert_eq!(q.previous(), None);
        assert!(!q.jump(0));
        assert!(!q.move_item(0, 0));
        assert!(!q.remove_at(0));
        q.set_shuffle(true);
        assert!(q.shuffle);
        q.set_shuffle(false);
        assert!(!q.shuffle);
        q.retain_valid(&HashSet::new());
        q.clear();
        assert_eq!(q.index, None);
    }

    #[test]
    fn replace_clamps_index_and_handles_empty() {
        let mut q = Queue::default();
        q.replace(vec![10, 20, 30], 99);
        assert_eq!(q.index, Some(2));
        assert_eq!(q.current(), Some(30));

        q.replace(Vec::new(), 5);
        assert!(q.items.is_empty());
        assert_eq!(q.index, None);
        assert_eq!(q.current(), None);
    }

    #[test]
    fn advance_and_previous_repeat_off() {
        let mut q = Queue::default();
        q.replace(vec![10, 20, 30], 0);
        assert_eq!(q.previous(), None);
        assert_eq!(q.index, Some(0));
        assert_eq!(q.advance(true), Some(20));
        assert_eq!(q.advance(false), Some(30));
        assert_eq!(q.advance(true), None);
        assert_eq!(q.index, Some(2));
        assert_eq!(q.current(), Some(30));
        assert_eq!(q.advance(false), None);
        assert_eq!(q.index, Some(2));
        assert_eq!(q.previous(), Some(20));
        assert_eq!(q.previous(), Some(10));
        assert_eq!(q.previous(), None);
        assert_eq!(q.index, Some(0));
    }

    #[test]
    fn advance_repeat_one_natural_vs_manual() {
        let mut q = Queue::default();
        q.replace(vec![10, 20], 0);
        q.repeat = Repeat::One;
        assert_eq!(q.advance(true), Some(10));
        assert_eq!(q.index, Some(0));
        assert_eq!(q.previous(), None);
        assert_eq!(q.index, Some(0));
        assert_eq!(q.advance(false), Some(20));
        assert_eq!(q.advance(true), Some(20));
        assert_eq!(q.advance(false), None);
        assert_eq!(q.index, Some(1));
        assert_eq!(q.previous(), Some(10));
    }

    #[test]
    fn advance_and_previous_repeat_all_wrap() {
        let mut q = Queue::default();
        q.replace(vec![1, 2, 3], 0);
        q.repeat = Repeat::All;
        assert_eq!(q.previous(), Some(3));
        assert_eq!(q.index, Some(2));
        assert_eq!(q.advance(true), Some(1));
        assert_eq!(q.index, Some(0));
        assert_eq!(q.advance(false), Some(2));
        assert_eq!(q.advance(false), Some(3));
        assert_eq!(q.advance(false), Some(1));

        q.replace(vec![42], 0);
        assert_eq!(q.advance(true), Some(42));
        assert_eq!(q.previous(), Some(42));
        assert_eq!(q.index, Some(0));
    }

    #[test]
    fn cycle_repeat_order() {
        let mut q = Queue::default();
        assert_eq!(q.repeat, Repeat::Off);
        q.cycle_repeat();
        assert_eq!(q.repeat, Repeat::All);
        q.cycle_repeat();
        assert_eq!(q.repeat, Repeat::One);
        q.cycle_repeat();
        assert_eq!(q.repeat, Repeat::Off);
    }

    #[test]
    fn jump_valid_and_invalid() {
        let mut q = Queue::default();
        q.replace(vec![5, 6, 7], 0);
        assert!(q.jump(2));
        assert_eq!(q.current(), Some(7));
        assert!(!q.jump(3));
        assert_eq!(q.index, Some(2));
        assert_eq!(q.current(), Some(7));
    }

    #[test]
    fn append_and_play_next_preserve_selection_and_duplicates() {
        let mut q = Queue::default();
        q.append(vec![1, 2, 1]);
        assert_eq!(q.items, vec![1, 2, 1]);
        assert_eq!(q.index, None);

        q.play_next(vec![9, 9]);
        assert_eq!(q.items, vec![9, 9, 1, 2, 1]);
        assert_eq!(q.index, None);

        assert!(q.jump(2));
        assert_eq!(q.current(), Some(1));

        q.play_next(vec![7, 8]);
        assert_eq!(q.items, vec![9, 9, 1, 7, 8, 2, 1]);
        assert_eq!(q.index, Some(2));
        assert_eq!(q.current(), Some(1));

        q.append(vec![]);
        q.play_next(vec![]);
        assert_eq!(q.items, vec![9, 9, 1, 7, 8, 2, 1]);
    }

    #[test]
    fn move_item_tracks_selected_index() {
        let mut q = Queue::default();
        q.replace(vec![10, 20, 30, 40, 50], 2);
        assert!(q.move_item(2, 2));
        assert_eq!(q.index, Some(2));
        assert!(!q.move_item(0, 5));
        assert!(!q.move_item(5, 0));

        assert!(q.move_item(0, 4));
        assert_eq!(q.items, vec![20, 30, 40, 50, 10]);
        assert_eq!(q.index, Some(1));
        assert_eq!(q.current(), Some(30));

        assert!(q.move_item(4, 0));
        assert_eq!(q.items, vec![10, 20, 30, 40, 50]);
        assert_eq!(q.index, Some(2));
        assert_eq!(q.current(), Some(30));

        assert!(q.move_item(2, 4));
        assert_eq!(q.items, vec![10, 20, 40, 50, 30]);
        assert_eq!(q.index, Some(4));
        assert_eq!(q.current(), Some(30));
    }

    #[test]
    fn remove_at_tracks_selected_index() {
        let mut q = Queue::default();
        q.replace(vec![10, 20, 30, 40], 2);
        assert!(!q.remove_at(4));
        assert!(q.remove_at(0));
        assert_eq!(q.items, vec![20, 30, 40]);
        assert_eq!(q.index, Some(1));
        assert_eq!(q.current(), Some(30));

        assert!(q.remove_at(2));
        assert_eq!(q.items, vec![20, 30]);
        assert_eq!(q.index, Some(1));
        assert_eq!(q.current(), Some(30));

        assert!(q.remove_at(1));
        assert_eq!(q.items, vec![20]);
        assert_eq!(q.index, Some(0));
        assert_eq!(q.current(), Some(20));

        assert!(q.remove_at(0));
        assert!(q.items.is_empty());
        assert_eq!(q.index, None);
    }

    #[test]
    fn retain_valid_preserves_selection_and_duplicates() {
        let mut q = Queue::default();
        q.replace(vec![1, 2, 3, 2, 4, 5], 3);
        let valid: HashSet<i64> = [2, 4].into_iter().collect();
        q.retain_valid(&valid);
        assert_eq!(q.items, vec![2, 2, 4]);
        assert_eq!(q.index, Some(1));
        assert_eq!(q.current(), Some(2));

        let valid_without_current: HashSet<i64> = [4].into_iter().collect();
        q.retain_valid(&valid_without_current);
        assert_eq!(q.items, vec![4]);
        assert_eq!(q.index, Some(0));
        assert_eq!(q.current(), Some(4));

        q.retain_valid(&HashSet::new());
        assert!(q.items.is_empty());
        assert_eq!(q.index, None);
    }

    #[test]
    fn clear_preserves_preferences() {
        let mut q = Queue::default();
        q.replace(vec![1, 2, 3], 1);
        q.set_shuffle(true);
        q.cycle_repeat();
        q.clear();
        assert!(q.items.is_empty());
        assert_eq!(q.index, None);
        assert!(q.shuffle);
        assert_eq!(q.repeat, Repeat::All);
    }

    #[test]
    fn shuffle_preserves_history_and_current_and_restores_upcoming() {
        let original: Vec<i64> = (1..=24).collect();
        let mut q = Queue::default();
        q.replace(original.clone(), 3);
        q.set_shuffle(true);
        assert!(q.shuffle);
        assert_eq!(&q.items[..=3], &original[..=3]);
        assert_eq!(q.index, Some(3));
        assert_eq!(q.current(), Some(4));
        assert_eq!(sorted_copy(&q.items[4..]), sorted_copy(&original[4..]));
        // 20 upcoming items: probability of keeping original order is 1/20!
        assert_ne!(&q.items[4..], &original[4..]);

        let snapshot = q.items.clone();
        q.set_shuffle(true);
        assert_eq!(q.items, snapshot);

        q.set_shuffle(false);
        assert!(!q.shuffle);
        assert_eq!(q.items, original);
        assert_eq!(q.index, Some(3));
        assert_eq!(q.current(), Some(4));
    }

    #[test]
    fn shuffle_with_duplicates_and_edits_restores_cleanly() {
        let mut q = Queue::default();
        q.replace(vec![10, 20, 10, 30, 20, 40, 10, 50], 0);
        q.set_shuffle(true);
        assert_eq!(q.items[0], 10);
        assert_eq!(sorted_copy(&q.items), vec![10, 10, 10, 20, 20, 30, 40, 50]);

        q.play_next(vec![99, 100]);
        q.append(vec![200]);
        let pos_30 = q.items.iter().position(|&id| id == 30).unwrap();
        assert!(q.remove_at(pos_30));
        assert_eq!(q.index, Some(0));

        q.set_shuffle(false);
        assert_eq!(q.items, vec![10, 99, 100, 20, 10, 20, 40, 10, 50, 200]);
    }

    #[test]
    fn shuffle_persists_across_replace() {
        let mut q = Queue::default();
        q.set_shuffle(true);
        let original: Vec<i64> = (100..124).collect();
        q.replace(original.clone(), 2);
        assert_eq!(&q.items[..=2], &original[..=2]);
        assert_eq!(sorted_copy(&q.items[3..]), sorted_copy(&original[3..]));
        q.set_shuffle(false);
        assert_eq!(q.items, original);
    }

    #[test]
    fn repeat_serde_lowercase_and_queue_persistence() {
        assert_eq!(serde_json::to_string(&Repeat::Off).unwrap(), "\"off\"");
        assert_eq!(serde_json::to_string(&Repeat::All).unwrap(), "\"all\"");
        assert_eq!(serde_json::to_string(&Repeat::One).unwrap(), "\"one\"");
        assert_eq!(
            serde_json::from_str::<Repeat>("\"one\"").unwrap(),
            Repeat::One
        );

        let original: Vec<i64> = (1..=20).collect();
        let mut q = Queue::default();
        q.replace(original.clone(), 1);
        q.repeat = Repeat::All;
        q.set_shuffle(true);

        let json = serde_json::to_string(&q).unwrap();
        let mut restored: Queue = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.items, q.items);
        assert_eq!(restored.index, Some(1));
        assert!(restored.shuffle);
        assert_eq!(restored.repeat, Repeat::All);

        restored.set_shuffle(false);
        assert_eq!(restored.items, original);
    }

    #[test]
    fn stale_and_invalid_persisted_state_never_panics() {
        let mut empty: Queue = serde_json::from_str("{}").unwrap();
        assert_eq!(empty.current(), None);
        assert_eq!(empty.advance(false), None);

        let mut bad_idx: Queue =
            serde_json::from_str(r#"{"items":[1,2,3],"index":99,"repeat":"off"}"#).unwrap();
        assert_eq!(bad_idx.current(), None);
        assert_eq!(bad_idx.previous(), None);
        assert_eq!(bad_idx.advance(false), Some(1));
        assert_eq!(bad_idx.index, Some(0));

        let mut missing_state: Queue =
            serde_json::from_str(r#"{"items":[5,4,3,2,1],"index":0,"shuffle":true}"#).unwrap();
        missing_state.set_shuffle(false);
        assert_eq!(missing_state.items, vec![5, 4, 3, 2, 1]);
        assert!(!missing_state.shuffle);

        let mut max_rank: Queue = serde_json::from_str(&format!(
            r#"{{"items":[1,2],"index":0,"shuffle":true,"shuffle_state":[{{"id":1,"rank":{}}},{{"id":2,"rank":{}}}]}}"#,
            usize::MAX,
            usize::MAX - 1
        ))
        .unwrap();
        max_rank.append(vec![3]);
        max_rank.play_next(vec![4]);
        max_rank.set_shuffle(false);
        assert_eq!(max_rank.items, vec![1, 2, 4, 3]);

        // External direct mutation of public items invalidates saved shuffle state cleanly.
        let mut mutated = Queue::default();
        mutated.replace(vec![10, 20, 30, 40], 0);
        mutated.set_shuffle(true);
        mutated.items[1] = 999;
        let expected = mutated.items.clone();
        mutated.set_shuffle(false);
        assert_eq!(mutated.items, expected);
    }
}
