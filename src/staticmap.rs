//! A picture of the route for the exports, assembled from OpenStreetMap tiles.

use std::path::Path;
use std::time::{Duration, SystemTime};

use image::{Rgba, RgbaImage, imageops};

use crate::model::Plan;
use crate::route::{Pins, locate};

pub const WIDTH: u32 = 1000;
pub const HEIGHT: u32 = 700;
const TILE: f64 = 256.0;

const NAVY: Rgba<u8> = Rgba([29, 42, 74, 255]);
const ACCENT: Rgba<u8> = Rgba([183, 55, 43, 255]);
pub const TRIP: Rgba<u8> = Rgba([52, 140, 84, 255]);
const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);

type Point = (f64, f64);

/// What goes on the map, as (latitude, longitude).
#[derive(Default)]
pub struct Drawing {
    /// Number in the stop list and position.
    pub stops: Vec<(usize, Point)>,
    /// Day trips: base and destination.
    pub trips: Vec<(Option<Point>, Point)>,
}

impl Drawing {
    pub fn of(plan: &Plan, pins: &Pins) -> Self {
        Drawing {
            stops: plan
                .stops()
                .iter()
                .enumerate()
                .filter_map(|(i, stop)| locate(pins, &stop.name).map(|at| (i + 1, at)))
                .collect(),
            trips: plan
                .daytrips()
                .into_iter()
                .filter_map(|t| {
                    let base = t.base.and_then(|b| locate(pins, &b));
                    locate(pins, &t.to).map(|to| (base, to))
                })
                .collect(),
        }
    }
}

/// Position in pixels on the whole-world map at `zoom`.
fn world(at: Point, zoom: u32) -> Point {
    let size = TILE * f64::from(1u32 << zoom);
    let lat = at.0.to_radians();
    let x = (at.1 + 180.0) / 360.0 * size;
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * size;
    (x, y)
}

/// The closest zoom at which everything fits, and the centre in world pixels.
fn view(points: &[Point]) -> Option<(u32, Point)> {
    if points.is_empty() {
        return None;
    }
    let bounds = |zoom| {
        points.iter().map(|p| world(*p, zoom)).fold(
            (f64::MAX, f64::MIN, f64::MAX, f64::MIN),
            |(l, r, t, b), (x, y)| (l.min(x), r.max(x), t.min(y), b.max(y)),
        )
    };
    let zoom = (4..=11)
        .rev()
        .find(|z| {
            let (l, r, t, b) = bounds(*z);
            r - l <= f64::from(WIDTH) * 0.8 && b - t <= f64::from(HEIGHT) * 0.8
        })
        .unwrap_or(4);
    let (l, r, t, b) = bounds(zoom);
    Some((zoom, ((l + r) / 2.0, (t + b) / 2.0)))
}

fn disc(img: &mut RgbaImage, at: Point, radius: f64, colour: Rgba<u8>) {
    let r = radius.ceil() as i64;
    for dy in -r..=r {
        for dx in -r..=r {
            let (x, y) = (at.0.round() as i64 + dx, at.1.round() as i64 + dy);
            let inside = ((dx * dx + dy * dy) as f64) <= radius * radius;
            if inside && x >= 0 && y >= 0 && x < i64::from(img.width()) && y < i64::from(img.height()) {
                img.put_pixel(x as u32, y as u32, colour);
            }
        }
    }
}

fn line(img: &mut RgbaImage, a: Point, b: Point, radius: f64, colour: Rgba<u8>, dashed: bool) {
    let length = (b.0 - a.0).hypot(b.1 - a.1);
    for step in 0..=length as u32 {
        if dashed && step % 20 >= 11 {
            continue;
        }
        let t = f64::from(step) / length.max(1.0);
        disc(img, (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t), radius, colour);
    }
}

/// 3 × 5 pixel digits, one row per three bits.
const DIGITS: [u16; 10] = [
    0b111_101_101_101_111, 0b010_110_010_010_111, 0b111_001_111_100_111, 0b111_001_111_001_111,
    0b101_101_111_001_001, 0b111_100_111_001_111, 0b111_100_111_101_111, 0b111_001_001_001_001,
    0b111_101_111_101_111, 0b111_101_111_001_111,
];

fn number(img: &mut RgbaImage, centre: Point, value: usize) {
    const DOT: i64 = 3;
    let text = value.to_string();
    let width = text.len() as i64 * 4 * DOT - DOT;
    let left = centre.0.round() as i64 - width / 2;
    let top = centre.1.round() as i64 - 5 * DOT / 2;
    for (i, digit) in text.bytes().enumerate() {
        let bits = DIGITS[usize::from(digit - b'0')];
        for cell in 0..15 {
            if bits & (1 << (14 - cell)) == 0 {
                continue;
            }
            let x = left + i as i64 * 4 * DOT + (cell % 3) * DOT;
            let y = top + (cell / 3) * DOT;
            for (dx, dy) in (0..DOT).flat_map(|dx| (0..DOT).map(move |dy| (dx, dy))) {
                let (px, py) = (x + dx, y + dy);
                if px >= 0 && py >= 0 && px < i64::from(img.width()) && py < i64::from(img.height()) {
                    img.put_pixel(px as u32, py as u32, WHITE);
                }
            }
        }
    }
}

/// Puts the map together. `tile` supplies the picture for (zoom, x, y).
fn compose(
    drawing: &Drawing,
    tile: &mut dyn FnMut(u32, u32, u32) -> Result<RgbaImage, String>,
) -> Result<RgbaImage, String> {
    let points: Vec<Point> = drawing
        .stops
        .iter()
        .map(|s| s.1)
        .chain(drawing.trips.iter().flat_map(|t| t.0.into_iter().chain([t.1])))
        .collect();
    let (zoom, centre) = view(&points).ok_or("No stop is on the map yet.")?;
    let origin = (centre.0 - f64::from(WIDTH) / 2.0, centre.1 - f64::from(HEIGHT) / 2.0);
    let mut img = RgbaImage::from_pixel(WIDTH, HEIGHT, Rgba([170, 211, 223, 255]));
    let tiles = 1i64 << zoom;
    let span = |from: f64, size: u32| {
        (from / TILE).floor() as i64..=((from + f64::from(size)) / TILE).floor() as i64
    };
    for ty in span(origin.1, HEIGHT).filter(|y| (0..tiles).contains(y)) {
        for tx in span(origin.0, WIDTH) {
            let picture = tile(zoom, tx.rem_euclid(tiles) as u32, ty as u32)?;
            imageops::overlay(
                &mut img,
                &picture,
                (tx as f64 * TILE - origin.0).round() as i64,
                (ty as f64 * TILE - origin.1).round() as i64,
            );
        }
    }

    let screen = |p: Point| {
        let w = world(p, zoom);
        (w.0 - origin.0, w.1 - origin.1)
    };
    for (base, to) in &drawing.trips {
        if let Some(base) = base {
            line(&mut img, screen(*base), screen(*to), 2.0, TRIP, true);
        }
        disc(&mut img, screen(*to), 9.0, WHITE);
        disc(&mut img, screen(*to), 7.0, TRIP);
    }
    for pair in drawing.stops.windows(2) {
        let (a, b) = (screen(pair[0].1), screen(pair[1].1));
        line(&mut img, a, b, 4.0, WHITE, false);
        line(&mut img, a, b, 2.5, ACCENT, false);
        // Arrow head half way.
        let length = (b.0 - a.0).hypot(b.1 - a.1);
        if length > 60.0 {
            let dir = ((b.0 - a.0) / length, (b.1 - a.1) / length);
            let tip = ((a.0 + b.0) / 2.0 + dir.0 * 8.0, (a.1 + b.1) / 2.0 + dir.1 * 8.0);
            for side in [-1.0, 1.0] {
                let back = (tip.0 - dir.0 * 14.0 - dir.1 * 8.0 * side, tip.1 - dir.1 * 14.0 + dir.0 * 8.0 * side);
                line(&mut img, tip, back, 2.5, ACCENT, false);
            }
        }
    }
    // One marker per place, carrying its first number.
    let mut drawn: Vec<Point> = Vec::new();
    for (n, at) in &drawing.stops {
        if !drawn.contains(at) {
            drawn.push(*at);
            disc(&mut img, screen(*at), 16.0, WHITE);
            disc(&mut img, screen(*at), 14.0, NAVY);
            number(&mut img, screen(*at), *n);
        }
    }
    Ok(img)
}

/// Downloads the tiles (keeping them for a week) and returns the map.
/// Takes a few seconds the first time, so call it off the UI thread.
pub fn render(drawing: &Drawing, cache: &Path) -> Result<RgbaImage, String> {
    let dir = cache.join("export");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create the map cache: {e}"))?;
    let mut client = None;
    compose(drawing, &mut |z, x, y| {
        let file = dir.join(format!("{z}-{x}-{y}.png"));
        let fresh = std::fs::metadata(&file)
            .and_then(|m| m.modified())
            .is_ok_and(|t| SystemTime::now().duration_since(t).unwrap_or_default() < Duration::from_secs(7 * 86400));
        if fresh && let Ok(picture) = image::open(&file) {
            return Ok(picture.to_rgba8());
        }
        if client.is_none() {
            let built = reqwest::blocking::Client::builder()
                .user_agent("TripPlanner/0.1 (desktop trip planner)")
                .timeout(Duration::from_secs(15))
                .build();
            client = Some(built.map_err(|e| e.to_string())?);
        }
        let url = format!("https://tile.openstreetmap.org/{z}/{x}/{y}.png");
        let bytes = client
            .as_ref()
            .expect("set above")
            .get(url)
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.bytes())
            .map_err(|e| format!("Could not download the map: {e}"))?;
        let picture = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
        let _ = std::fs::write(&file, &bytes);
        Ok(picture.to_rgba8())
    })
}

/// The map as PNG bytes.
pub fn png(img: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_and_lines_are_drawn_without_network() {
        let drawing = Drawing {
            stops: vec![(1, (35.68, 139.77)), (12, (35.01, 135.77))],
            trips: vec![(Some((35.01, 135.77)), (34.69, 135.80))],
        };
        let img = compose(&drawing, &mut |_, _, _| Ok(RgbaImage::new(256, 256))).unwrap();
        for colour in [NAVY, ACCENT, TRIP, WHITE] {
            assert!(img.pixels().any(|p| *p == colour));
        }
        assert!(compose(&Drawing::default(), &mut |_, _, _| Err("unused".into())).is_err());
    }
}
