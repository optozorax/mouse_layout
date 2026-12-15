//! What the mouse sends while the Live page is open: one record per millisecond from the sensor,
//! contact changes of the wheel, and pictures. ../DAREU/firmware/features/telemetry.c and video.c, and firmware/wheel.c.

use std::collections::VecDeque;

pub const SIDE: usize = 36;
const PARTS: usize = 24;
const PART: usize = 54;
/// Records are kept for this long, in milliseconds.
pub const KEPT: u64 = 6000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Surface {
    Touching,
    Lifted,
    /// The sensor makes pictures instead of tracking.
    Unknown,
}

#[derive(Clone, Copy, Debug)]
pub struct Record {
    pub ms: u64,
    /// In millimeters, to the right and toward the hand.
    pub x: f32,
    pub y: f32,
    pub quality: u8,
    pub exposure: u16,
    pub surface: Surface,
}

/// Both contacts of the wheel as bits, true where one is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contacts {
    pub us: u64,
    pub filtered: u8,
    pub raw: u8,
}

#[derive(Default)]
pub struct Live {
    pub records: VecDeque<Record>,
    pub contacts: VecDeque<Contacts>,
    /// Raw changes that the filter removed since the page was opened.
    pub removed: u32,
    /// 36 rows from the top, 0 to 127.
    pub picture: Option<(u16, Vec<u8>)>,
    stamps: VecDeque<u16>,
    parts: Vec<u8>,
    arrived: u32,
    number: u16,
    pub video: bool,
    pub cpi: u32,
    clock: Option<(u16, u64)>,
    contact_clock: Option<(u32, u64)>,
}

fn word(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}

impl Live {
    /// Extends the 16-bit milliseconds of the mouse.
    fn time(&mut self, ms: u16) -> u64 {
        let now = self.clock.map_or(0, |(last, time)| time + ms.wrapping_sub(last) as u64);
        self.clock = Some((ms, now));
        now
    }

    /// The whole packet, PLY 0x90.
    pub fn add_records(&mut self, data: &[u8; 64]) {
        let count = (data[14] as usize).min(6);
        if count == 0 {
            return;
        }
        let first = self.time(word(data, 4));
        let last = self.time(word(data, 6)).max(first);
        let millimeters = 25.4 / self.cpi.max(50) as f32;
        for k in 0..count {
            let record = &data[16 + 8 * k..24 + 8 * k];
            let motion = record[5];
            self.records.push_back(Record {
                ms: first + (last - first) * k as u64 / (count as u64 - 1).max(1),
                x: word(record, 0) as i16 as f32 * millimeters,
                y: word(record, 2) as i16 as f32 * millimeters,
                quality: record[4],
                exposure: u16::from_be_bytes([record[6], record[7]]),
                surface: match motion {
                    0xff => Surface::Unknown,
                    _ if motion & 8 != 0 => Surface::Lifted,
                    _ => Surface::Touching,
                },
            });
        }
        while self.records.front().is_some_and(|record| record.ms + KEPT < last) {
            self.records.pop_front();
        }
    }

    /// The whole packet, PLY 0x93.
    pub fn add_contacts(&mut self, data: &[u8; 64]) {
        for entry in data[8..].chunks_exact(4).take(data[4] as usize) {
            let word = u32::from_le_bytes(entry.try_into().unwrap());
            let stamp = word >> 4; // microseconds, 28 bits
            let us = self.contact_clock.map_or(0, |(last, time)| time + (stamp.wrapping_sub(last) & 0x0fff_ffff) as u64);
            self.contact_clock = Some((stamp, us));
            let now = Contacts { us, filtered: (word >> 2 & 3) as u8, raw: (word & 3) as u8 };
            if let Some(last) = self.contacts.back() {
                self.removed += (now.raw != last.raw && now.filtered == last.filtered) as u32;
            }
            self.contacts.push_back(now);
        }
        while self.contacts.len() > 400 {
            self.contacts.pop_front();
        }
    }

    /// The whole packet, PLY 0x95.
    pub fn add_picture(&mut self, data: &[u8; 64]) {
        let (part, number) = (data[4] as usize, word(data, 5));
        if part >= PARTS {
            return;
        }
        if number != self.number || self.parts.is_empty() {
            (self.number, self.arrived) = (number, 0);
            self.parts = vec![0; PARTS * PART];
        }
        self.parts[part * PART..(part + 1) * PART].copy_from_slice(&data[7..7 + PART]);
        self.arrived |= 1 << part;
        if self.arrived != (1 << PARTS) - 1 {
            return;
        }
        // The sensor sends columns from the left, each from the bottom up.
        let upright = |k: usize| self.parts[k % SIDE * SIDE + SIDE - 1 - k / SIDE] & 0x7f;
        self.picture = Some((number, (0..SIDE * SIDE).map(upright).collect()));
        self.arrived = 0;
        self.stamps.push_back(word(data, 61));
        if self.stamps.len() > 30 {
            self.stamps.pop_front();
        }
    }

    pub fn start_video(&mut self) {
        (self.video, self.picture) = (true, None);
        self.stamps.clear();
        self.parts.clear();
    }

    pub fn pictures_per_second(&self) -> Option<f32> {
        let span = self.stamps.back()?.wrapping_sub(*self.stamps.front()?);
        (span > 0).then(|| (self.stamps.len() - 1) as f32 * 1000.0 / span as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records() {
        let mut live = Live { cpi: 2540, ..Live::default() };
        let mut data = [0u8; 64];
        data[4..8].copy_from_slice(&[0xfe, 0xff, 0x01, 0x00]); // the clock wraps in between
        data[14] = 2;
        data[16..24].copy_from_slice(&[100, 0, 0xce, 0xff, 80, 0x80, 1, 2]);
        data[24..32].copy_from_slice(&[0, 0, 0, 0, 0, 0x08, 0x0f, 0xf0]);
        live.add_records(&data);
        assert_eq!(live.records.len(), 2);
        let (a, b) = (live.records[0], live.records[1]);
        assert_eq!((a.ms, b.ms), (0, 3));
        assert!((a.x - 1.0).abs() < 1e-4 && (a.y + 0.5).abs() < 1e-4);
        assert_eq!((a.quality, a.exposure, a.surface), (80, 258, Surface::Touching));
        assert_eq!((b.exposure, b.surface), (4080, Surface::Lifted));
    }

    #[test]
    fn pictures_stand_upright() {
        let mut live = Live::default();
        let send = |live: &mut Live, number: u8, parts: std::ops::Range<usize>| {
            for part in parts {
                let mut data = [0u8; 64];
                (data[4], data[5], data[61]) = (part as u8, number, number * 33);
                for k in 0..PART {
                    let index = part * PART + k; // column times 36 plus height above the bottom
                    data[7 + k] = if index / SIDE == 2 && index % SIDE == 35 { 99 } else { 1 };
                }
                live.add_picture(&data);
            }
        };
        send(&mut live, 1, 3..24); // joined in the middle
        assert!(live.picture.is_none());
        send(&mut live, 2, 0..24);
        send(&mut live, 3, 0..24);
        let (number, pixels) = live.picture.clone().unwrap();
        assert_eq!(number, 3);
        assert_eq!(pixels.iter().position(|&pixel| pixel == 99), Some(2), "third column, top row");
        assert!((live.pictures_per_second().unwrap() - 30.3).abs() < 0.1);
    }

    #[test]
    fn removed_flicker() {
        let mut live = Live::default();
        let mut data = [0u8; 64];
        data[4] = 4;
        for (k, (us, filtered, raw)) in [(10u32, 3u32, 3u32), (20, 3, 1), (30, 3, 3), (40, 1, 3)].iter().enumerate() {
            data[8 + 4 * k..12 + 4 * k].copy_from_slice(&(us << 4 | filtered << 2 | raw).to_le_bytes());
        }
        live.add_contacts(&data);
        assert_eq!((live.removed, live.contacts.len(), live.contacts[3].us), (2, 4, 30));
    }
}
