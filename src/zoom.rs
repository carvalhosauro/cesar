//! Page zoom steps (Chrome-like) for Ctrl+= / Ctrl+- / Ctrl+0.

pub const STEPS: [f64; 13] = [0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];
const EPSILON: f64 = 1e-6;

/// Next zoom step up (`dir > 0`) or down (`dir < 0`) from `current`; values between steps
/// snap to the nearest step in that direction; stops at the ends.
pub fn step(current: f64, dir: i32) -> f64 {
    if dir > 0 {
        STEPS
            .iter()
            .copied()
            .find(|&s| s > current + EPSILON)
            .unwrap_or(STEPS[STEPS.len() - 1])
    } else if dir < 0 {
        STEPS
            .iter()
            .rev()
            .copied()
            .find(|&s| s < current - EPSILON)
            .unwrap_or(STEPS[0])
    } else {
        current
    }
}

pub fn percent(level: f64) -> u32 {
    (level * 100.0).round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_up_and_down() {
        assert_eq!(step(1.0, 1), 1.1);
        assert_eq!(step(1.0, -1), 0.9);
        assert_eq!(step(0.9, -1), 0.8);
    }

    #[test]
    fn zero_direction_keeps_the_level() {
        assert_eq!(step(1.0, 0), 1.0);
        assert_eq!(step(1.05, 0), 1.05);
    }

    #[test]
    fn clamps_at_ends() {
        assert_eq!(step(3.0, 1), 3.0);
        assert_eq!(step(0.5, -1), 0.5);
    }

    #[test]
    fn off_grid_value_snaps_in_direction() {
        assert_eq!(step(1.05, 1), 1.1);
        assert_eq!(step(1.05, -1), 1.0);
    }

    #[test]
    fn percent_rounds() {
        assert_eq!(percent(0.67), 67);
        assert_eq!(percent(1.25), 125);
    }
}
