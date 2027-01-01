//! Render-only stack for transient centre HUD callouts.

use crate::{lap_callout::CalloutKind, launch::Rating};

pub const FADE_SECS: f32 = 0.15;
pub const TOP: f32 = 36.0;
pub const GAP: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Id {
    Launch(Rating),
    Boost,
    Lap(CalloutKind),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Callout {
    pub id: Id,
    /// Elapsed time of a lap banner, used to distinguish repeated banners.
    pub age: f32,
    pub boost_level: f32,
    pub pad: bool,
    pub finish_time: Option<f32>,
}

impl Callout {
    pub fn new(id: Id) -> Self {
        Self {
            id,
            age: 0.0,
            boost_level: 0.0,
            pad: false,
            finish_time: None,
        }
    }

    fn same_event(&self, next: &Self) -> bool {
        self.id == next.id && next.age >= self.age
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub callout: Callout,
    order: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Fading {
    pub callout: Callout,
    started: f32,
}

#[derive(Clone, Debug, Default)]
pub struct CalloutStack {
    pub slots: [Option<Entry>; 2],
    fading: [Option<Fading>; 2],
    previous: [Option<Callout>; 3],
    sequence: u64,
    last_time: f32,
}

impl CalloutStack {
    /// Reconcile with the callouts whose existing timers say they are active.
    pub fn sync(&mut self, now: f32, active: [Option<Callout>; 3]) {
        if now < self.last_time {
            *self = Self::default();
        }
        self.last_time = now;
        for fading in &mut self.fading {
            if fading.is_some_and(|f| now - f.started >= FADE_SECS) {
                *fading = None;
            }
        }

        let mut fresh = [false; 3];
        for (i, (previous, next)) in self.previous.iter().zip(&active).enumerate() {
            fresh[i] = match (*previous, *next) {
                (Some(old), Some(new)) => !old.same_event(&new),
                (None, Some(_)) => true,
                (_, None) => false,
            };
        }

        // Each source has one channel. Drop ended or superseded channel contents.
        for slot in &mut self.slots {
            if let Some(entry) = slot.as_mut() {
                let i = channel(entry.callout.id);
                match active[i] {
                    Some(next) if !fresh[i] => entry.callout = next,
                    _ => *slot = None,
                }
            }
        }

        for (callout, is_new) in active.into_iter().zip(fresh) {
            if let (Some(callout), true) = (callout, is_new) {
                self.push(callout, now);
            }
        }
        self.previous = active;
    }

    pub fn push(&mut self, callout: Callout, now: f32) -> usize {
        self.sequence += 1;
        let slot = match self.slots.iter().position(Option::is_none) {
            Some(slot) => slot,
            None => {
                let order = |slot: usize| self.slots[slot].map_or(0, |entry| entry.order);
                let oldest = if order(0) <= order(1) { 0 } else { 1 };
                if let Some(entry) = self.slots[oldest] {
                    self.fading[oldest] = Some(Fading {
                        callout: entry.callout,
                        started: now,
                    });
                }
                oldest
            }
        };
        self.slots[slot] = Some(Entry {
            callout,
            order: self.sequence,
        });
        slot
    }

    /// Outgoing callout and its remaining opacity, from 1 to 0.
    pub fn fading(&self, slot: usize, now: f32) -> Option<(Callout, f32)> {
        let fading = self.fading[slot]?;
        let opacity = (1.0 - (now - fading.started) / FADE_SECS).clamp(0.0, 1.0);
        (opacity > 0.0).then_some((fading.callout, opacity))
    }
}

fn channel(id: Id) -> usize {
    match id {
        Id::Launch(_) => 0,
        Id::Boost => 1,
        Id::Lap(_) => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: Id) -> Option<Callout> {
        Some(Callout::new(id))
    }

    fn ids(stack: &CalloutStack) -> [Option<Id>; 2] {
        stack.slots.map(|slot| slot.map(|entry| entry.callout.id))
    }

    #[test]
    fn assigns_free_slots_and_replaces_the_oldest() {
        let launch = Id::Launch(Rating::Perfect);
        let boost = Id::Boost;
        let sector = Id::Lap(CalloutKind::SectorBest { sector_time: 1.32 });
        let mut s = CalloutStack::default();

        s.sync(1.0, [c(launch), None, None]);
        assert_eq!(ids(&s), [Some(launch), None]);
        s.sync(1.1, [c(launch), c(boost), None]);
        assert_eq!(ids(&s), [Some(launch), Some(boost)]);

        // A freed slot is reused without moving the other callout.
        s.sync(1.2, [None, c(boost), None]);
        assert_eq!(ids(&s), [None, Some(boost)]);
        s.sync(1.3, [c(launch), c(boost), None]);
        assert_eq!(ids(&s), [Some(launch), Some(boost)]);

        // Boost is now the oldest, so the sector callout replaces the second slot.
        s.sync(1.4, [c(launch), c(boost), c(sector)]);
        assert_eq!(ids(&s), [Some(launch), Some(sector)]);
        let (old, opacity) = s.fading(1, 1.4).unwrap();
        assert_eq!(old.id, boost);
        assert_eq!(opacity, 1.0);
        let (_, halfway) = s.fading(1, 1.4 + FADE_SECS * 0.5).unwrap();
        assert!((halfway - 0.5).abs() < 0.001);

        // The evicted callout stays hidden while its source remains active.
        s.sync(1.6, [c(launch), c(boost), c(sector)]);
        assert_eq!(ids(&s), [Some(launch), Some(sector)]);
        assert!(s.fading(1, 1.6).is_none());

        // A later boost is a new callout and can take a free slot.
        s.sync(1.7, [c(launch), None, c(sector)]);
        s.sync(1.8, [None, c(boost), c(sector)]);
        assert_eq!(ids(&s), [Some(boost), Some(sector)]);
    }
}
