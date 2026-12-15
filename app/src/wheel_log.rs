//! Scroll speeds from the mouse's contact log, to show the latest rolls on the boost curve.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Roll {
    pub notches: u32,
    /// Notches per second at the fastest moment.
    pub speed: f32,
}

/// Follows the filtered contacts. The wheel rests at 0 and 3. Away from the hand it goes
/// 0, 1, 3, 2, 0. ../DAREU/firmware/wheel.c has more rules for the rare unclear changes; for a picture of
/// the speed it is enough to start over there.
#[derive(Default)]
pub struct WheelLog {
    pins: Option<u8>,
    rest: u8,
    last: Option<(u64, i8)>,
    before: Option<u64>,
    clock: Option<(u32, u64)>,
    pub rolls: Vec<Roll>,
}

const NEW_ROLL: u64 = 250_000;

impl WheelLog {
    /// The contacts at the moment when the log was switched on.
    pub fn start(&mut self, pins: u8) {
        if self.pins.is_none() {
            (self.pins, self.rest) = (Some(pins), pins);
        }
    }

    pub fn add(&mut self, report: &[u8; 64]) {
        for entry in report[8..].chunks_exact(4).take(report[4] as usize) {
            let word = u32::from_le_bytes(entry.try_into().unwrap());
            let stamp = word >> 4; // microseconds, 28 bits
            let now = match self.clock {
                Some((previous, time)) => time + (stamp.wrapping_sub(previous) & 0x0fff_ffff) as u64,
                None => 0,
            };
            self.clock = Some((stamp, now));
            self.change(now, (word >> 2 & 3) as u8);
        }
    }

    fn change(&mut self, now: u64, pins: u8) {
        let Some(from) = self.pins.replace(pins) else {
            self.rest = pins;
            return;
        };
        if from == pins {
            return;
        }
        if from ^ pins == 3 {
            self.rest = pins;
        } else if pins == 0 || pins == 3 {
            let whole = self.rest ^ pins == 3;
            self.rest = pins;
            if whole {
                self.notch(now, if from ^ pins == 2 { 1 } else { -1 });
            }
        }
    }

    fn notch(&mut self, now: u64, direction: i8) {
        match self.last {
            Some((last, way)) if way == direction && now - last < NEW_ROLL => {
                // Two gaps, because the two contacts do not close evenly.
                let (time, count) = self.before.map_or((now - last, 1.0), |before| (now - before, 2.0));
                let speed = count * 1e6 / time.max(1) as f32;
                let roll = self.rolls.last_mut().unwrap();
                roll.notches += 1;
                roll.speed = roll.speed.max(speed);
                self.before = Some(last);
            }
            _ => {
                self.before = None;
                self.rolls.push(Roll { notches: 1, speed: 0.0 });
                if self.rolls.len() > 60 {
                    self.rolls.remove(0);
                }
            }
        }
        self.last = Some((now, direction));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(entries: &[(u32, u32)]) -> [u8; 64] {
        let mut out = [0; 64];
        out[4] = entries.len() as u8;
        for (slot, (time, pins)) in out[8..].chunks_exact_mut(4).zip(entries) {
            slot.copy_from_slice(&(time << 4 | pins << 2).to_le_bytes());
        }
        out
    }

    #[test]
    fn speed_of_a_roll() {
        let mut log = WheelLog::default();
        log.start(3);
        // Six notches, one every 10 ms, then a pause and one notch back.
        let order = [2, 0, 1, 3];
        let changes: Vec<_> = (0..12).map(|k| (1000 + k * 5000, order[k as usize % 4])).collect();
        for part in changes.chunks(5) {
            log.add(&report(part));
        }
        assert_eq!(log.rolls.len(), 1);
        assert_eq!(log.rolls[0].notches, 6);
        assert!((log.rolls[0].speed - 100.0).abs() < 1.0);
        log.add(&report(&[(900_000, 1), (905_000, 0)]));
        assert_eq!(log.rolls.len(), 2);
    }

    #[test]
    fn the_clock_may_wrap() {
        let mut log = WheelLog::default();
        log.start(3);
        log.add(&report(&[(0x0fff_fff0, 2), (0x0fff_fff8, 0), (2000, 1), (4000, 3)]));
        assert_eq!(log.rolls.len(), 1);
        assert_eq!(log.rolls[0].notches, 2);
    }
}
