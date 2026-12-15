//! Which pixels of the screen the pointer went over, and where buttons were pressed, for all time.
//! Every pass over a pixel counts once, however fast it was. Resting adds nothing.

use eframe::egui::Color32;
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;

/// One pixel of the small picture stands for this many of the screen, each way.
pub const SMALL: usize = 3;
const MAGIC: &[u8; 8] = b"OPTOMAP1";

pub struct ScreenMap {
    pub width: usize,
    pub height: usize,
    passes: Vec<u32>,
    /// By pixel, then by button: left, right, wheel button, back, forward.
    clicks: HashMap<(u32, u8), u32>,
    small: Vec<u32>,
    /// Grows with every change.
    pub version: u64,
    saved: u64,
}

impl ScreenMap {
    pub fn new(width: usize, height: usize) -> Self {
        let small = vec![0; width.div_ceil(SMALL) * height.div_ceil(SMALL)];
        Self { width, height, passes: vec![0; width * height], clicks: HashMap::new(), small, version: 0, saved: 0 }
    }

    pub fn small_size(&self) -> [usize; 2] {
        [self.width.div_ceil(SMALL), self.height.div_ceil(SMALL)]
    }

    pub fn contains(&self, (x, y): (i32, i32)) -> bool {
        (0..self.width as i32).contains(&x) && (0..self.height as i32).contains(&y)
    }

    pub fn pass(&mut self, (x, y): (i32, i32)) {
        if !self.contains((x, y)) {
            return;
        }
        let (x, y) = (x as usize, y as usize);
        let cell = &mut self.passes[y * self.width + x];
        *cell = cell.saturating_add(1);
        let cell = &mut self.small[y / SMALL * self.width.div_ceil(SMALL) + x / SMALL];
        *cell = cell.saturating_add(1);
        self.version += 1;
    }

    /// Counts every pixel on the straight way between two positions, without the first one.
    pub fn line(&mut self, from: (i32, i32), to: (i32, i32)) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let steps = dx.abs().max(dy.abs());
        for step in 1..=steps {
            let part = |d: i32| (d as f64 * step as f64 / steps as f64).round() as i32;
            self.pass((from.0 + part(dx), from.1 + part(dy)));
        }
    }

    pub fn click(&mut self, place: (i32, i32), button: u8) {
        if self.contains(place) {
            let index = (place.1 as usize * self.width + place.0 as usize) as u32;
            *self.clicks.entry((index, button)).or_default() += 1;
            self.version += 1;
        }
    }

    #[cfg(test)]
    pub fn clicks(&self) -> u64 {
        self.clicks.values().map(|&count| count as u64).sum()
    }

    /// Share of the screen that the pointer has been on.
    pub fn visited(&self) -> f64 {
        self.passes.iter().filter(|&&count| count > 0).count() as f64 / self.passes.len() as f64
    }

    pub fn small_picture(&self, clicks: bool) -> Vec<Color32> {
        if clicks {
            return self.click_picture(SMALL, 3);
        }
        paint(&self.small, &BLUE)
    }

    pub fn full_picture(&self, clicks: bool) -> Vec<Color32> {
        if clicks {
            return self.click_picture(1, 9);
        }
        paint(&self.passes, &BLUE)
    }

    /// A press is one pixel, far too small to see, so each becomes a soft spot.
    fn click_picture(&self, shrink: usize, radius: i32) -> Vec<Color32> {
        let (width, height) = (self.width.div_ceil(shrink) as i32, self.height.div_ceil(shrink) as i32);
        let mut heat = vec![0f32; (width * height) as usize];
        for (&(index, _), &count) in &self.clicks {
            let x = (index as usize % self.width / shrink) as i32;
            let y = (index as usize / self.width / shrink) as i32;
            for v in (y - radius).max(0)..(y + radius + 1).min(height) {
                for u in (x - radius).max(0)..(x + radius + 1).min(width) {
                    let away = ((u - x).pow(2) + (v - y).pow(2)) as f32 / (radius * radius) as f32;
                    heat[(v * width + u) as usize] += count as f32 * (1.0 - away).max(0.0).powi(2);
                }
            }
        }
        // Counts in eighths, so that the soft edges survive as whole numbers.
        let heat: Vec<u32> = heat.iter().map(|value| (value * 8.0) as u32).collect();
        paint(&heat, &ORANGE)
    }

    pub fn load(path: &Path, width: usize, height: usize) -> std::io::Result<Self> {
        let data = match std::fs::read(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Self::new(width, height)),
            data => data?,
        };
        if let Some(map) = Self::parse(&data, width, height) {
            return Ok(map);
        }
        // Never write over counts that this version cannot read.
        std::fs::rename(path, path.with_extension("unreadable"))?;
        Ok(Self::new(width, height))
    }

    fn parse(data: &[u8], width: usize, height: usize) -> Option<Self> {
        let words = data.strip_prefix(MAGIC)?;
        if words.len() % 4 != 0 {
            return None;
        }
        let mut words = words.chunks_exact(4).map(|word| u32::from_le_bytes(word.try_into().unwrap()));
        if (words.next()? as usize, words.next()? as usize) != (width, height) {
            return None;
        }
        let mut map = Self::new(width, height);
        for cell in &mut map.passes {
            *cell = words.next()?;
        }
        for (index, &count) in map.passes.iter().enumerate() {
            let cell = &mut map.small[index / width / SMALL * width.div_ceil(SMALL) + index % width / SMALL];
            *cell = cell.saturating_add(count);
        }
        for _ in 0..words.next()? {
            let (index, button, count) = (words.next()?, words.next()?, words.next()?);
            if index as usize >= map.passes.len() {
                return None;
            }
            map.clicks.insert((index, button as u8), count);
        }
        words.next().is_none().then_some(map)
    }

    /// Writes a new file and puts it in the place of the old one, so a crash in between loses
    /// nothing. Does nothing without changes.
    pub fn save(&mut self, path: &Path) -> std::io::Result<()> {
        if self.version == self.saved {
            return Ok(());
        }
        let mut data = Vec::with_capacity(self.passes.len() * 4 + self.clicks.len() * 12 + 20);
        data.extend_from_slice(MAGIC);
        let sizes = [self.width as u32, self.height as u32];
        let clicks = self.clicks.iter().flat_map(|(&(index, button), &count)| [index, button as u32, count]);
        let words = sizes.into_iter().chain(self.passes.iter().copied());
        for word in words.chain([self.clicks.len() as u32]).chain(clicks) {
            data.extend_from_slice(&word.to_le_bytes());
        }
        replace(path, &data)?;
        self.saved = self.version;
        Ok(())
    }
}

/// Puts a complete new file in the place of the old one.
pub fn replace(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let fresh = path.with_extension("new");
    let mut file = std::fs::File::create(&fresh)?;
    file.write_all(data)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(fresh, path)
}

type Ramp = [[u8; 3]; 4];
const EMPTY: Color32 = Color32::from_rgb(11, 13, 19);
const BLUE: Ramp = [[20, 44, 92], [42, 120, 214], [150, 200, 255], [255, 255, 255]];
const ORANGE: Ramp = [[92, 36, 14], [235, 104, 52], [255, 190, 150], [255, 255, 255]];

/// Logarithmic, because a few pixels are crossed hundreds of times and most only once or twice.
/// The busiest thousandth of the used pixels is white.
fn paint(counts: &[u32], ramp: &Ramp) -> Vec<Color32> {
    const TOP: usize = 1 << 16;
    let mut histogram = vec![0u32; TOP + 1];
    let mut used = 0;
    for &count in counts.iter().filter(|&&count| count > 0) {
        histogram[(count as usize).min(TOP)] += 1;
        used += 1;
    }
    let (mut brightest, mut above) = (TOP, 0);
    while brightest > 8 && above + histogram[brightest] <= used / 1000 {
        above += histogram[brightest];
        brightest -= 1;
    }
    let full = (1.0 + brightest as f32).ln();
    let colors: Vec<Color32> = (0..=brightest)
        .map(|count| {
            let place = (1.0 + count as f32).ln() / full * 3.0;
            let (low, rest) = ((place as usize).min(2), place - (place as usize).min(2) as f32);
            let mix = |k: usize| (ramp[low][k] as f32 * (1.0 - rest) + ramp[low + 1][k] as f32 * rest) as u8;
            Color32::from_rgb(mix(0), mix(1), mix(2))
        })
        .collect();
    counts.iter().map(|&count| if count == 0 { EMPTY } else { colors[(count as usize).min(brightest)] }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_passes_each_pixel_once() {
        let mut map = ScreenMap::new(100, 50);
        map.line((10, 10), (30, 15));
        assert_eq!(map.passes.iter().sum::<u32>(), 20);
        assert_eq!(map.passes.iter().max(), Some(&1));
        assert_eq!((map.passes[10 * 100 + 10], map.passes[15 * 100 + 30]), (0, 1));
        map.line((30, 15), (10, 10));
        assert_eq!(map.passes[10 * 100 + 10], 1);
        map.line((90, 45), (120, 70)); // leaves the screen
        assert_eq!(map.small.iter().sum::<u32>(), map.passes.iter().sum::<u32>());
        let before = map.version;
        map.line((5, 5), (5, 5));
        assert_eq!(map.version, before);
    }

    #[test]
    fn files_come_back_complete() {
        let folder = std::env::temp_dir().join(format!("optomouse-map-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("screen-100x50.map");
        let mut map = ScreenMap::load(&path, 100, 50).unwrap();
        map.save(&path).unwrap();
        assert!(!path.exists(), "nothing to save yet");
        map.line((0, 0), (99, 49));
        map.click((99, 49), 0);
        map.click((99, 49), 0);
        map.click((3, 4), 2);
        map.save(&path).unwrap();
        let read = ScreenMap::load(&path, 100, 50).unwrap();
        assert_eq!((&read.passes, &read.clicks, &read.small), (&map.passes, &map.clicks, &map.small));
        assert_eq!(read.clicks(), 3);
        std::fs::write(&path, b"OPTOMAP1 cut short").unwrap();
        assert_eq!(ScreenMap::load(&path, 100, 50).unwrap().clicks(), 0);
        assert!(path.with_extension("unreadable").exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn more_passes_are_brighter() {
        let picture = paint(&[0, 1, 2, 5, 8, 400], &BLUE);
        assert_eq!(picture[0], EMPTY);
        assert!(picture[1..5].windows(2).all(|pair| pair[0].intensity() < pair[1].intensity()));
        let mut map = ScreenMap::new(60, 60);
        map.click((30, 30), 0);
        let spots = map.full_picture(true);
        assert!(spots[30 * 60 + 30].intensity() > spots[30 * 60 + 35].intensity());
        assert_eq!(spots[0], EMPTY);
    }
}
