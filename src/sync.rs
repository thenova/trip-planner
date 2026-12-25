//! Keeping two devices in step through one shared save file.
//!
//! Each device remembers the plan as it was after its last sync (the "base").
//! Comparing that with what it has now and with what is in the shared file shows
//! who changed what, so both sets of changes can be kept.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::model::Trip;

/// What this device remembers about the shared file.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Link {
    /// A path on a PC, a document address on Android.
    pub file: String,
    /// The plan both sides agreed on last; `None` before the first sync.
    pub base: Option<Trip>,
}

pub fn link_path(data_file: &Path) -> PathBuf {
    data_file.with_file_name("sync.json")
}

impl Link {
    pub fn load(path: &Path) -> Option<Link> {
        serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_string(self)?)?;
        std::fs::rename(&tmp, path)
    }
}

/// The plan with all proposals in one list, so that which one a device happens
/// to be looking at does not count as a change.
fn canonical(trip: &Trip) -> Value {
    let mut trip = trip.clone();
    // These belong to the device.
    trip.dark = None;
    trip.onenote_section = String::new();
    let mut plans = vec![std::mem::take(&mut trip.plan)];
    plans.append(&mut trip.others);
    plans.sort_by_key(|p| p.uid);
    let plans = serde_json::to_value(plans).unwrap_or_default();
    let mut value = serde_json::to_value(trip).unwrap_or_default();
    if let Value::Object(map) = &mut value {
        map.insert("others".into(), plans);
    }
    value
}

pub enum Outcome {
    /// The plan to use here; `write` says the shared file is behind.
    Done { trip: Box<Trip>, write: bool, clashes: usize },
    /// The first sync, and the file already holds a different plan.
    Choose { theirs: Box<Trip> },
}

/// What to do with this device's plan given what the shared file holds.
pub fn step(base: Option<&Trip>, mine: &Trip, theirs: Option<Trip>) -> Result<Outcome, String> {
    let done = |trip: Trip, write, clashes| Outcome::Done { trip: Box::new(trip), write, clashes };
    Ok(match (base, theirs) {
        (_, None) => done(mine.clone(), true, 0),
        (_, Some(theirs)) if same(mine, &theirs) => done(mine.clone(), false, 0),
        (None, Some(theirs)) => Outcome::Choose { theirs: Box::new(theirs) },
        (Some(base), Some(theirs)) => {
            let (trip, clashes) = merge(base, mine, &theirs)?;
            let write = !same(&trip, &theirs);
            done(trip, write, clashes)
        }
    })
}

/// Whether two trips hold the same plan.
pub fn same(a: &Trip, b: &Trip) -> bool {
    canonical(a) == canonical(b)
}

/// Both sides' changes since `base`. Where the two changed the very same thing,
/// `mine` wins and the count of such clashes is returned.
pub fn merge(base: &Trip, mine: &Trip, theirs: &Trip) -> Result<(Trip, usize), String> {
    let mut clashes = 0;
    let value = merge_value(
        Some(&canonical(base)),
        Some(&canonical(mine)),
        Some(&canonical(theirs)),
        &mut clashes,
    )
    .unwrap_or_default();
    let mut trip: Trip = serde_json::from_value(value).map_err(|e| format!("Could not combine the plans: {e}"))?;

    // The list read back holds every proposal (the top-level one is a blank
    // placeholder). Show the one that was open.
    let mut plans = std::mem::take(&mut trip.others);
    if plans.is_empty() {
        plans.push(mine.plan.clone());
    }
    let open = plans.iter().position(|p| p.uid == mine.plan.uid).unwrap_or(0);
    trip.plan = plans.remove(open);
    trip.others = plans;
    trip.dark = mine.dark;
    trip.onenote_section = mine.onenote_section.clone();
    Ok((trip, clashes))
}

/// The id of a list entry, if it has one.
fn id(v: &Value) -> Option<u64> {
    v.get("uid").or_else(|| v.get("id"))?.as_u64().filter(|n| *n != 0)
}

/// Parts that only make sense as a whole.
fn atomic(map: &Map<String, Value>) -> bool {
    (map.len() == 2 && map.contains_key("amount"))
        || map.contains_key("Text")
        || map.contains_key("Picture")
}

fn merge_value(base: Option<&Value>, mine: Option<&Value>, theirs: Option<&Value>, clashes: &mut usize) -> Option<Value> {
    if mine == theirs || theirs == base {
        return mine.cloned();
    }
    if mine == base {
        return theirs.cloned();
    }
    match (mine, theirs) {
        (Some(Value::Object(m)), Some(Value::Object(t))) if !atomic(m) && !atomic(t) => {
            let empty = Map::new();
            let b = base.and_then(Value::as_object).unwrap_or(&empty);
            let keys: BTreeSet<&String> = m.keys().chain(t.keys()).collect();
            let merged = keys
                .into_iter()
                .filter_map(|k| merge_value(b.get(k), m.get(k), t.get(k), clashes).map(|v| (k.clone(), v)))
                .collect();
            Some(Value::Object(merged))
        }
        (Some(Value::Array(m)), Some(Value::Array(t))) => {
            let b = base.and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
            let all = || b.iter().chain(m).chain(t);
            if all().all(|v| id(v).is_some()) {
                Some(Value::Array(merge_entries(b, m, t, clashes)))
            } else if all().all(Value::is_string) {
                // Picture and attachment names, day trips.
                let mut out: Vec<Value> = m.iter().filter(|v| t.contains(v) || !b.contains(v)).cloned().collect();
                out.extend(t.iter().filter(|v| !m.contains(v) && !b.contains(v)).cloned());
                Some(Value::Array(out))
            } else {
                *clashes += 1;
                mine.cloned()
            }
        }
        // Removed on one side and edited on the other: keep the edit.
        (None, Some(_)) => theirs.cloned(),
        (Some(_), None) => mine.cloned(),
        _ => {
            *clashes += 1;
            mine.cloned()
        }
    }
}

fn merge_entries(base: &[Value], mine: &[Value], theirs: &[Value], clashes: &mut usize) -> Vec<Value> {
    let find = |list: &'_ [Value], wanted: u64| -> Option<usize> { list.iter().position(|v| id(v) == Some(wanted)) };
    let order = |list: &[Value], other: &[Value]| -> Vec<u64> {
        list.iter().filter_map(id).filter(|i| find(other, *i).is_some()).collect()
    };
    // Follow their order if only they rearranged.
    let (first, second) = if order(mine, base) == order(base, mine) { (theirs, mine) } else { (mine, theirs) };
    let mut ids: Vec<u64> = first.iter().filter_map(id).collect();
    for (at, entry) in second.iter().enumerate() {
        let Some(new) = id(entry) else { continue };
        if !ids.contains(&new) {
            // After the neighbour it follows on the other side.
            let after = second[..at]
                .iter()
                .rev()
                .filter_map(id)
                .find_map(|prev| ids.iter().position(|i| *i == prev));
            ids.insert(after.map_or(0, |p| p + 1), new);
        }
    }
    ids.into_iter()
        .filter_map(|i| {
            let get = |list: &'_ [Value]| find(list, i).map(|at| list[at].clone());
            merge_value(get(base).as_ref(), get(mine).as_ref(), get(theirs).as_ref(), clashes)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;
    use crate::model::{Activity, Day, Hotel, Plan};

    fn start() -> Trip {
        let mut trip = Trip::default();
        for name in ["Inn", "Ryokan"] {
            trip.plan.hotels.push(Hotel { name: name.into(), ..Hotel::default() });
        }
        trip.add_proposal(Plan { label: "May".into(), ..Plan::default() });
        trip.open_proposal(0);
        trip.assign_ids();
        trip
    }

    #[test]
    fn changes_from_both_devices_are_kept() {
        let base = start();
        let (mut pc, mut phone) = (base.clone(), base.clone());
        let d = date(2027, 4, 2);
        let visit = |what: &str| Day { activities: vec![Activity { what: what.into(), ..Activity::default() }], ..Day::default() };

        pc.plan.hotels[0].booking_ref = "PC".into();
        pc.plan.hotels.remove(1);
        pc.plan.days.insert(d, visit("Temple"));
        phone.plan.hotels[0].address = "Phone street".into();
        phone.plan.days.insert(d, visit("Museum"));
        phone.checklist[0].done = true;
        phone.plan.hotels.push(Hotel { name: "New".into(), ..Hotel::default() });
        pc.assign_ids();
        phone.assign_ids();
        // The phone happens to be looking at the other proposal.
        phone.open_proposal(0);
        phone.others[0].label = phone.others[0].label.clone();

        let (merged, clashes) = merge(&base, &pc, &phone).unwrap();
        assert_eq!(clashes, 0);
        assert_eq!(merged.others.len(), 1);
        assert_eq!(merged.plan.uid, pc.plan.uid);
        let names: Vec<_> = merged.plan.hotels.iter().map(|h| h.name.as_str()).collect();
        assert_eq!(names, ["Inn", "New"]);
        assert_eq!(merged.plan.hotels[0].booking_ref, "PC");
        assert_eq!(merged.plan.hotels[0].address, "Phone street");
        assert_eq!(merged.plan.days[&d].activities.len(), 2);
        assert!(merged.checklist[0].done);

        // Syncing the other way round afterwards changes nothing.
        let (again, _) = merge(&phone, &phone, &merged).unwrap();
        assert!(same(&again, &merged));
    }

    #[test]
    fn a_clash_keeps_this_device_and_is_counted() {
        let base = start();
        let (mut pc, mut phone) = (base.clone(), base.clone());
        pc.name = "PC".into();
        phone.name = "Phone".into();
        let (merged, clashes) = merge(&base, &pc, &phone).unwrap();
        assert_eq!((merged.name.as_str(), clashes), ("PC", 1));
    }

    #[test]
    fn looking_at_another_proposal_is_not_a_change() {
        let a = start();
        let mut b = a.clone();
        b.open_proposal(0);
        b.dark = Some(true);
        assert!(same(&a, &b));
    }
}
