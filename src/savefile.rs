//! One file holding the whole plan, pictures included, to keep as a backup or
//! move to another computer.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

use crate::files;
use crate::model::{Content, Trip};

pub const EXTENSION: &str = "jplan";
const FORMAT: &str = "japan-planner";

#[derive(Serialize, Deserialize)]
struct SaveFile {
    format: String,
    trip: Trip,
    /// Picture name to base64.
    pictures: BTreeMap<String, String>,
    /// Stored attachment name to base64.
    #[serde(default)]
    attachments: BTreeMap<String, String>,
}

/// Every attachment the trip refers to.
fn attachments(trip: &Trip) -> BTreeSet<&String> {
    let mut names = BTreeSet::new();
    for plan in std::iter::once(&trip.plan).chain(&trip.others) {
        names.extend(plan.flights.iter().flat_map(|f| &f.attachments));
        names.extend(plan.hotels.iter().flat_map(|h| &h.attachments));
        names.extend(plan.transport.iter().flat_map(|l| &l.attachments));
        names.extend(plan.days.values().flat_map(|d| &d.activities).flat_map(|a| &a.attachments));
    }
    names
}

/// Every picture the trip refers to.
fn pictures(trip: &Trip) -> BTreeSet<&String> {
    let mut names = BTreeSet::new();
    for plan in std::iter::once(&trip.plan).chain(&trip.others) {
        names.extend(plan.flights.iter().flat_map(|f| &f.screenshots));
        names.extend(plan.hotels.iter().flat_map(|h| &h.screenshots));
        names.extend(plan.transport.iter().flat_map(|l| &l.screenshots));
    }
    names.extend(trip.wishes.iter().flat_map(|w| &w.screenshots));
    for item in trip.ideas.iter().flat_map(|p| &p.items) {
        if let Content::Picture(name) = &item.content {
            names.insert(name);
        }
    }
    names
}

/// A save file may come from someone else, so a picture name must not be able
/// to point outside the pictures folder.
fn safe_name(name: &str) -> bool {
    !name.starts_with('.')
        && name.ends_with(".png")
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// Returns the number of pictures and attachments that could not be read and
/// were left out.
pub fn write(file: &Path, trip: &Trip, shots: &Path) -> Result<usize, String> {
    let mut stored = BTreeMap::new();
    let mut missing = 0;
    for name in pictures(trip) {
        match std::fs::read(shots.join(name)) {
            Ok(bytes) => {
                stored.insert(name.clone(), STANDARD.encode(bytes));
            }
            Err(_) => missing += 1,
        }
    }
    let mut attached = BTreeMap::new();
    for name in attachments(trip) {
        match std::fs::read(files::folder(shots).join(name)) {
            Ok(bytes) => {
                attached.insert(name.clone(), STANDARD.encode(bytes));
            }
            Err(_) => missing += 1,
        }
    }
    let save = SaveFile {
        attachments: attached,
        format: FORMAT.into(),
        trip: trip.clone(),
        pictures: stored,
    };
    let text = serde_json::to_string(&save).map_err(|e| e.to_string())?;
    std::fs::write(file, text).map_err(|e| e.to_string())?;
    Ok(missing)
}

/// Reads a save file and puts its pictures in `shots`, its attachments beside
/// them. Existing files are never overwritten.
pub fn read(file: &Path, shots: &Path) -> Result<Trip, String> {
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let save: SaveFile = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|_| "This is not a Trip Planner save file.".to_string())?;
    if save.format != FORMAT {
        return Err("This is not a Trip Planner save file.".into());
    }
    std::fs::create_dir_all(shots).map_err(|e| e.to_string())?;
    for (name, data) in &save.pictures {
        let target = shots.join(name);
        if safe_name(name) && !target.exists() {
            let bytes = STANDARD.decode(data).map_err(|e| e.to_string())?;
            std::fs::write(target, bytes).map_err(|e| e.to_string())?;
        }
    }
    let folder = files::folder(shots);
    for (name, data) in &save.attachments {
        let target = folder.join(name);
        if files::safe_name(name) && !target.exists() {
            std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            let bytes = STANDARD.decode(data).map_err(|e| e.to_string())?;
            std::fs::write(target, bytes).map_err(|e| e.to_string())?;
        }
    }
    Ok(save.trip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_restores_pictures() {
        let dir = std::env::temp_dir().join(format!("jp-save-{}", std::process::id()));
        let (from, to, file) = (dir.join("a/screenshots"), dir.join("b/screenshots"), dir.join("trip.jplan"));
        let name = crate::shots::store(&from, 2, 2, vec![9; 16]).unwrap();
        let mut trip = crate::export::sample_trip();
        trip.plan.hotels[0].screenshots.push(name.clone());

        let source = from.join(&name);
        let ticket = files::store(&files::folder(&from), &source, "ticket.png").unwrap();
        trip.plan.hotels[0].attachments.push(ticket.clone());

        assert_eq!(write(&file, &trip, &from), Ok(0));
        let loaded = read(&file, &to).unwrap();
        assert_eq!(loaded, trip);
        assert_eq!(std::fs::read(to.join(&name)).unwrap(), std::fs::read(from.join(&name)).unwrap());

        assert!(files::folder(&to).join(&ticket).exists());

        std::fs::write(&file, "{}").unwrap();
        assert!(read(&file, &to).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names_cannot_escape_the_folder() {
        for name in ["../x.png", "a\\b.png", "C:x.png", ".png", "run.exe"] {
            assert!(!safe_name(name), "{name}");
        }
        assert!(safe_name("shot-17-0.png"));
    }
}
