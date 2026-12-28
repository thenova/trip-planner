//! Undo for anything removed.
//!
//! The plan from just before a removal is kept. Undo merges what that one still
//! had back into the present plan, so later edits stay.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::model::Trip;
use crate::sync;

/// How many removals can be taken back.
const DEPTH: usize = 20;

struct Step {
    before: Trip,
    after: Trip,
    what: &'static str,
}

#[derive(Default)]
pub struct History {
    steps: Vec<Step>,
}

impl History {
    /// Call with the plan from before and after something the user did.
    /// Returns true if that removed something.
    pub fn observe(&mut self, before: Trip, after: &Trip) -> bool {
        if before == *after {
            return false;
        }
        let Some(what) = removed(&before, after) else {
            return false;
        };
        if self.steps.len() == DEPTH {
            self.steps.remove(0);
        }
        self.steps.push(Step { before, after: after.clone(), what });
        true
    }

    /// What the next undo brings back.
    pub fn last(&self) -> Option<&'static str> {
        self.steps.last().map(|s| s.what)
    }

    /// The plan with the last removal taken back.
    pub fn undo(&mut self, current: &Trip) -> Option<Result<Trip, String>> {
        let step = self.steps.pop()?;
        Some(sync::merge(&step.after, current, &step.before).map(|(trip, _)| trip))
    }

    pub fn clear(&mut self) {
        self.steps.clear();
    }
}

/// Counts every listed thing, by the list it is in and what identifies it.
fn count(value: &Value, list: &str, found: &mut BTreeMap<(String, String), usize>) {
    match value {
        Value::Object(map) => map.iter().for_each(|(key, v)| count(v, key, found)),
        Value::Array(items) => {
            for item in items {
                let id = item.get("uid").or_else(|| item.get("id")).map(Value::to_string);
                // Stops are counted by name below.
                let named = matches!(list, "screenshots" | "attachments" | "daytrips");
                let key = id.or_else(|| item.as_str().filter(|_| named).map(str::to_string));
                if let Some(key) = key.filter(|_| list != "route") {
                    *found.entry((list.to_string(), key)).or_default() += 1;
                }
                count(item, list, found);
            }
        }
        _ => {}
    }
}

fn listed(trip: &Trip) -> BTreeMap<(String, String), usize> {
    let mut found = BTreeMap::new();
    count(&serde_json::to_value(trip).unwrap_or_default(), "", &mut found);
    // The proposal on top is not in a list by itself; count it with the others.
    *found.entry(("others".into(), trip.plan.uid.to_string())).or_default() += 1;
    found
}

/// The kind of thing that is in `before` and no longer in `after`.
fn removed(before: &Trip, after: &Trip) -> Option<&'static str> {
    let (had, has) = (listed(before), listed(after));
    let gone: Vec<&str> = had
        .iter()
        .filter(|(key, n)| has.get(*key).is_none_or(|m| m < *n))
        .map(|((list, _), _)| list.as_str())
        .collect();
    // A removed proposal takes its contents along, so it is named first.
    const KINDS: [(&str, &str); 14] = [
        ("others", "proposal"),
        ("flights", "flight"),
        ("hotels", "hotel"),
        ("transport", "journey"),
        ("activities", "activity"),
        ("wishes", "thing to do"),
        ("ideas", "ideas page"),
        ("items", "idea"),
        ("checklist", "checklist item"),
        ("packing", "packing item"),
        ("expenses", "cost"),
        ("daytrips", "day trip"),
        ("attachments", "attachment"),
        ("screenshots", "picture"),
    ];
    if let Some((_, what)) = KINDS.iter().find(|(list, _)| gone.contains(list)) {
        return Some(what);
    }
    // A route that was edited by hand can lose a stop.
    let stop_gone = before.plan.uid == after.plan.uid && !after.plan.route.is_empty() && {
        let mut left: Vec<String> = after.plan.stops().into_iter().map(|s| s.name).collect();
        before.plan.stops().iter().any(|s| match left.iter().position(|n| *n == s.name) {
            Some(i) => {
                left.swap_remove(i);
                false
            }
            None => true,
        })
    };
    stop_gone.then_some("stop")
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;
    use crate::model::{Activity, Day, Hotel, Plan, Stop};

    fn start() -> Trip {
        let mut trip = Trip::default();
        for name in ["Inn", "Ryokan"] {
            trip.plan.hotels.push(Hotel { name: name.into(), ..Hotel::default() });
        }
        let day = Day { activities: vec![Activity { what: "Temple".into(), ..Activity::default() }], ..Day::default() };
        trip.plan.days.insert(date(2027, 4, 2), day);
        trip.assign_ids();
        trip
    }

    fn act(history: &mut History, trip: &mut Trip, change: impl FnOnce(&mut Trip)) -> bool {
        let before = trip.clone();
        change(trip);
        trip.assign_ids();
        history.observe(before, trip)
    }

    #[test]
    fn removals_come_back_and_later_edits_stay() {
        let (mut history, mut trip) = (History::default(), start());
        let original = trip.clone();
        assert!(act(&mut history, &mut trip, |t| drop(t.plan.hotels.remove(0))));
        assert!(act(&mut history, &mut trip, |t| t.plan.days.clear()));
        assert_eq!(history.last(), Some("activity"));
        assert!(!act(&mut history, &mut trip, |t| t.name = "Later edit".into()));

        trip = history.undo(&trip).unwrap().unwrap();
        trip = history.undo(&trip).unwrap().unwrap();
        assert_eq!(trip.plan.hotels, original.plan.hotels);
        assert_eq!(trip.plan.days, original.plan.days);
        assert_eq!(trip.name, "Later edit");
        assert!(history.undo(&trip).is_none());
    }

    #[test]
    fn stops_and_proposals_come_back() {
        let (mut history, mut trip) = (History::default(), start());
        // A route that followed the itinerary, then had a stop taken out.
        trip.plan.hotels[0].city = "Tokyo".into();
        trip.plan.hotels[1].city = "Kyoto".into();
        trip.plan.hotels[1].check_in = date(2027, 4, 5);
        trip.plan.hotels[1].check_out = date(2027, 4, 8);
        let stops = trip.plan.stops();
        let kept: Vec<Stop> = stops.iter().skip(1).cloned().collect();
        assert!(act(&mut history, &mut trip, |t| t.plan.set_route(kept)));
        assert_eq!(history.last(), Some("stop"));
        trip = history.undo(&trip).unwrap().unwrap();
        assert!(trip.plan.route.is_empty());

        assert!(!act(&mut history, &mut trip, |t| t.add_proposal(Plan::default())));
        assert!(!act(&mut history, &mut trip, |t| t.open_proposal(0)));
        assert!(act(&mut history, &mut trip, |t| drop(t.others.remove(0))));
        assert_eq!(history.last(), Some("proposal"));
        trip = history.undo(&trip).unwrap().unwrap();
        assert_eq!(trip.others.len(), 1);
    }
}
