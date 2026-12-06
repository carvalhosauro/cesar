//! Which loaded tabs should be put to sleep (their page unloaded) to save memory.

use std::time::{Duration, Instant};

use crate::model::TabId;

pub struct SleepPolicy {
    /// A tab unused for this long goes to sleep.
    pub idle_after: Duration,
    /// At most this many tabs stay loaded; the least recently used beyond it sleep.
    pub max_awake: usize,
}

impl Default for SleepPolicy {
    fn default() -> Self {
        SleepPolicy {
            idle_after: Duration::from_secs(5 * 60),
            max_awake: 4,
        }
    }
}

/// System memory pressure, as the desktop reports it (GIO memory monitor).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressure {
    None,
    Low,
    Critical,
}

/// Machines above this keep more tabs awake, for longer.
const BIG_RAM_MB: u64 = 8 * 1024;

/// The policy for this machine and moment. Under critical pressure only the protected
/// tabs (active, audio) stay loaded.
pub fn policy_for(total_ram_mb: u64, pressure: Pressure) -> SleepPolicy {
    let (max_awake, idle_secs) = match pressure {
        Pressure::Critical => (0, 0),
        Pressure::Low => (2, 60),
        Pressure::None if total_ram_mb > BIG_RAM_MB => (6, 10 * 60),
        Pressure::None => (4, 5 * 60),
    };
    SleepPolicy {
        idle_after: Duration::from_secs(idle_secs),
        max_awake,
    }
}

/// `MemTotal` from the text of /proc/meminfo, in MB.
pub fn total_ram_mb(meminfo: &str) -> Option<u64> {
    meminfo
        .lines()
        .find_map(|l| l.strip_prefix("MemTotal:"))
        .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
        .map(|kb| kb / 1024)
}

/// A tab whose page is currently loaded.
pub struct AwakeTab {
    pub id: TabId,
    pub last_used: Instant,
    pub playing_audio: bool,
}

/// The active tab and tabs playing audio never sleep (they still count towards the limit).
pub fn tabs_to_sleep(policy: &SleepPolicy, now: Instant, awake: &[AwakeTab], active: Option<TabId>) -> Vec<TabId> {
    let keep = |t: &AwakeTab| Some(t.id) == active || t.playing_audio;
    let mut sleep: Vec<TabId> = awake
        .iter()
        .filter(|t| !keep(t) && now.duration_since(t.last_used) >= policy.idle_after)
        .map(|t| t.id)
        .collect();
    let mut candidates: Vec<&AwakeTab> = awake.iter().filter(|t| !keep(t) && !sleep.contains(&t.id)).collect();
    let still_awake = awake.len() - sleep.len();
    if still_awake > policy.max_awake {
        candidates.sort_by_key(|t| t.last_used);
        sleep.extend(candidates.iter().take(still_awake - policy.max_awake).map(|t| t.id));
    }
    sleep
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn policy() -> SleepPolicy {
        SleepPolicy {
            idle_after: Duration::from_secs(300),
            max_awake: 3,
        }
    }

    fn awake(id: u64, idle_secs: u64, audio: bool, now: Instant) -> AwakeTab {
        AwakeTab {
            id: TabId(id),
            last_used: now - Duration::from_secs(idle_secs),
            playing_audio: audio,
        }
    }

    #[test]
    fn policy_scales_with_ram() {
        let small = policy_for(7_680, Pressure::None);
        assert_eq!((small.max_awake, small.idle_after), (4, Duration::from_secs(300)));
        // Exactly 8 GB counts as small.
        assert_eq!(policy_for(8 * 1024, Pressure::None).max_awake, 4);
        let big = policy_for(16_384, Pressure::None);
        assert_eq!((big.max_awake, big.idle_after), (6, Duration::from_secs(600)));
    }

    #[test]
    fn pressure_tightens_policy() {
        let low = policy_for(16_384, Pressure::Low);
        assert_eq!((low.max_awake, low.idle_after), (2, Duration::from_secs(60)));
        let critical = policy_for(16_384, Pressure::Critical);
        assert_eq!((critical.max_awake, critical.idle_after), (0, Duration::ZERO));
    }

    #[test]
    fn pressure_never_sleeps_active_or_audio() {
        let now = Instant::now();
        let tabs = [awake(1, 0, false, now), awake(2, 0, true, now), awake(3, 0, false, now)];
        let slept = tabs_to_sleep(&policy_for(8_000, Pressure::Critical), now, &tabs, Some(TabId(1)));
        assert_eq!(slept, vec![TabId(3)]);
    }

    #[test]
    fn total_ram_reads_meminfo() {
        let meminfo = "MemTotal:        7864320 kB\nMemFree:          123456 kB\n";
        assert_eq!(total_ram_mb(meminfo), Some(7680));
        assert_eq!(total_ram_mb("garbage"), None);
    }

    #[test]
    fn idle_tabs_sleep_and_recent_ones_stay() {
        let now = Instant::now();
        let tabs = [awake(1, 10, false, now), awake(2, 400, false, now)];
        assert_eq!(tabs_to_sleep(&policy(), now, &tabs, None), vec![TabId(2)]);
    }

    #[test]
    fn active_tab_never_sleeps() {
        let now = Instant::now();
        let tabs = [awake(1, 9999, false, now)];
        assert!(tabs_to_sleep(&policy(), now, &tabs, Some(TabId(1))).is_empty());
    }

    #[test]
    fn tab_playing_audio_never_sleeps() {
        let now = Instant::now();
        let tabs = [awake(1, 9999, true, now)];
        assert!(tabs_to_sleep(&policy(), now, &tabs, None).is_empty());
    }

    #[test]
    fn over_the_limit_the_least_recently_used_sleep_first() {
        let now = Instant::now();
        let tabs = [
            awake(1, 5, false, now),
            awake(2, 50, false, now),
            awake(3, 20, false, now),
            awake(4, 30, false, now),
            awake(5, 40, false, now),
        ];
        let mut slept = tabs_to_sleep(&policy(), now, &tabs, Some(TabId(1)));
        slept.sort();
        assert_eq!(slept, vec![TabId(2), TabId(5)]);
    }

    #[test]
    fn audio_and_active_count_towards_the_limit_but_are_kept() {
        let now = Instant::now();
        let tabs = [
            awake(1, 100, true, now),
            awake(2, 90, false, now),
            awake(3, 80, false, now),
            awake(4, 1, false, now),
        ];
        assert_eq!(tabs_to_sleep(&policy(), now, &tabs, Some(TabId(4))), vec![TabId(2)]);
    }
}
