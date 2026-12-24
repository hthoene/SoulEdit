//! How much time a slice may take, and what writing costs.

use crate::common::pos::SECTION_BLOCKS;

/// The figures that decide between speed and tick time.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// The most time per tick, in nanoseconds.
    pub budget_ns: u64,
    /// The least time per tick, so that edits end on an overloaded server too.
    pub min_budget_ns: u64,
    /// Ticks shall not get longer than this: with less left of them the budget shrinks.
    pub target_tick_ns: u64,
    /// The engine reads as much ahead as it can write in so many ticks.
    pub read_ahead_ticks: u32,
}

/// The budget of a world, controlled by what is left of its ticks.
#[derive(Debug)]
pub(super) struct Budget {
    settings: Settings,
    current_ns: u64,
}

/// What writing a section costs, learned from what it did cost.
#[derive(Debug)]
pub(super) struct Cost {
    /// Picoseconds per unit of [`units`].
    unit_ps: u64,
}

/// The length of a tick up to which the server counts what is left of it: 80 % of the usual one.
const SERVER_TARGET_NS: u64 = 40_000_000;

/// A changed block costs about eight times as much as one that is only looked at.
pub(super) const fn units(changed: u32) -> u64 {
    SECTION_BLOCKS as u64 + 7 * changed as u64
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            budget_ns: 8_000_000,
            min_budget_ns: 1_000_000,
            target_tick_ns: SERVER_TARGET_NS,
            read_ahead_ticks: 10,
        }
    }
}

impl Budget {
    pub(super) const fn new(settings: Settings) -> Self {
        Self {
            settings,
            current_ns: settings.budget_ns,
        }
    }

    /// The budget for a slice in a tick that has so much time left: at most half of it, since other
    /// plugins want some too.
    pub(super) fn for_tick(&mut self, left_ns: u64) -> u64 {
        let Settings {
            budget_ns,
            min_budget_ns,
            target_tick_ns,
            ..
        } = self.settings;
        let left_ns = left_ns.saturating_add(target_tick_ns);
        let share = left_ns.saturating_sub(SERVER_TARGET_NS) / 2;
        self.current_ns = share.min(budget_ns).max(min_budget_ns);
        self.current_ns
    }

    /// The time that interactive edits get at least. They are small and somebody waits for them,
    /// so after slow ticks only the others step back further.
    pub(super) const fn least_urgent_ns(&self) -> u64 {
        self.settings.budget_ns / 2
    }

    /// The writing time that may be read ahead.
    pub(super) fn ahead_ns(&self) -> u64 {
        self.current_ns * u64::from(self.settings.read_ahead_ticks)
    }
}

impl Cost {
    pub(super) const fn new() -> Self {
        Self { unit_ps: 7_000 }
    }

    pub(super) const fn ns(&self, units: u64) -> u64 {
        units.saturating_mul(self.unit_ps) / 1_000
    }

    /// Learns from a write. A single one counts little: the thread may have been interrupted.
    pub(super) fn learn(&mut self, units: u64, took_ns: u64) {
        let sample = took_ns.saturating_mul(1_000) / units.max(1);
        let sample = sample.clamp(self.unit_ps / 4, self.unit_ps * 4);
        self.unit_ps = ((self.unit_ps * 7 + sample) / 8).max(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_budget_is_half_of_what_is_left() {
        let mut settings = Settings::default();
        let budget = |settings, left_ms: u64| Budget::new(settings).for_tick(left_ms * 1_000_000);
        assert_eq!(budget(settings, 30), settings.budget_ns);
        assert_eq!(budget(settings, 10), 5_000_000);
        assert_eq!(budget(settings, 0), settings.min_budget_ns);
        settings.target_tick_ns = 30_000_000;
        assert_eq!(budget(settings, 20), 5_000_000);
        settings.target_tick_ns = 100_000_000;
        assert_eq!(budget(settings, 0), settings.budget_ns);
    }

    #[test]
    fn the_cost_follows_what_writing_takes() {
        let mut cost = Cost::new();
        for _ in 0..100 {
            cost.learn(units(4096), 327_680);
        }
        let ns = cost.ns(units(4096));
        assert!((320_000..335_000).contains(&ns), "{ns}");
    }
}
