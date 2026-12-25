//! The plan as an iCalendar (.ics) file for calendar apps.

use jiff::civil::{Date, DateTime, Time};
use jiff::tz::{Offset, TimeZone};
use jiff::{ToSpan, Timestamp};

use crate::model::{Plan, Trip};

/// Airports whose times are Japanese; other airports are taken to be in the
/// time zone of this device.
const JAPAN: [&str; 14] = [
    "HND", "NRT", "KIX", "ITM", "NGO", "FUK", "CTS", "OKA", "HIJ", "KMQ", "SDJ", "KOJ", "UKB", "TOKYO",
];

fn zone(japan: bool, home: &TimeZone) -> TimeZone {
    if japan { TimeZone::fixed(Offset::constant(9)) } else { home.clone() }
}

fn in_japan(airport: &str) -> bool {
    let name = airport.to_uppercase();
    JAPAN.iter().any(|code| name.contains(code))
}

/// "9:05" or "09.05"; anything else counts as no time.
fn clock(text: &str) -> Option<Time> {
    let (h, m) = text.trim().split_once([':', '.', 'h'])?;
    Time::new(h.parse().ok()?, m.parse().ok()?, 0, 0).ok()
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace("\r\n", "\\n")
        .replace(['\n', '\r'], "\\n")
}

/// Appends a line, folded to the 75 bytes the format allows.
fn line(out: &mut String, text: &str) {
    let mut length = 0;
    for c in text.chars() {
        if length + c.len_utf8() > 74 {
            out.push_str("\r\n ");
            length = 1;
        }
        out.push(c);
        length += c.len_utf8();
    }
    out.push_str("\r\n");
}

enum When {
    AllDay(Date),
    /// Start and, when known, end.
    At(Timestamp, Option<Timestamp>),
}

struct Calendar {
    out: String,
    stamp: String,
}

impl Calendar {
    fn event(&mut self, uid: String, when: When, title: &str, place: &str, notes: &str, alarm: bool) {
        let utc = |t: Timestamp| t.strftime("%Y%m%dT%H%M%SZ").to_string();
        let day = |d: Date| d.strftime("%Y%m%d").to_string();
        let out = &mut self.out;
        line(out, "BEGIN:VEVENT");
        line(out, &format!("UID:{uid}@trip-planner"));
        line(out, &format!("DTSTAMP:{}", self.stamp));
        match when {
            When::AllDay(d) => {
                line(out, &format!("DTSTART;VALUE=DATE:{}", day(d)));
                line(out, &format!("DTEND;VALUE=DATE:{}", day(d.tomorrow().unwrap_or(d))));
            }
            When::At(start, end) => {
                let end = end
                    .filter(|e| *e > start)
                    .unwrap_or_else(|| start.checked_add(1.hour()).unwrap_or(start));
                line(out, &format!("DTSTART:{}", utc(start)));
                line(out, &format!("DTEND:{}", utc(end)));
            }
        }
        line(out, &format!("SUMMARY:{}", escape(title)));
        if !place.trim().is_empty() {
            line(out, &format!("LOCATION:{}", escape(place)));
        }
        if !notes.trim().is_empty() {
            line(out, &format!("DESCRIPTION:{}", escape(notes)));
        }
        if alarm {
            // Nine in the morning of the day before.
            line(out, "BEGIN:VALARM");
            line(out, "ACTION:DISPLAY");
            line(out, &format!("DESCRIPTION:{}", escape(title)));
            line(out, "TRIGGER:-PT15H");
            line(out, "END:VALARM");
        }
        line(out, "END:VEVENT");
    }
}

/// A timed event if there is a readable time, otherwise a whole day.
fn when(date: Date, time: &str, zone: &TimeZone) -> When {
    match instant(date, time, zone) {
        Some(start) => When::At(start, None),
        None => When::AllDay(date),
    }
}

fn instant(date: Date, time: &str, zone: &TimeZone) -> Option<Timestamp> {
    let local: DateTime = date.to_datetime(clock(time)?);
    zone.to_timestamp(local).ok()
}

fn reference(booking: &str) -> String {
    if booking.trim().is_empty() {
        String::new()
    } else {
        format!("Booking ref: {booking}")
    }
}

/// Whether `d` falls in the part of the plan spent in Japan.
fn abroad(plan: &Plan, d: Date) -> bool {
    let landed = plan.flights.iter().filter(|f| in_japan(&f.to)).map(|f| f.arrive_date).min();
    let left = plan
        .flights
        .iter()
        .filter_map(|f| {
            if f.round_trip && in_japan(&f.to) {
                Some(f.return_date)
            } else {
                in_japan(&f.from).then_some(f.depart_date)
            }
        })
        .max();
    landed.is_none_or(|a| d >= a) && left.is_none_or(|l| d <= l)
}

pub fn to_ics(trip: &Trip, home: &TimeZone, now: Timestamp) -> String {
    let plan = &trip.plan;
    let mut cal = Calendar {
        out: String::new(),
        stamp: now.strftime("%Y%m%dT%H%M%SZ").to_string(),
    };
    for head in ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//Trip Planner//EN", "CALSCALE:GREGORIAN"] {
        line(&mut cal.out, head);
    }

    for f in &plan.flights {
        let mut hop = |suffix: &str, from: &str, to: &str, number: &str, dep: (Date, &str), arr: (Date, &str)| {
            let (out_zone, in_zone) = (zone(in_japan(from), home), zone(in_japan(to), home));
            let start = instant(dep.0, dep.1, &out_zone);
            let event = match start {
                Some(start) => When::At(start, instant(arr.0, arr.1, &in_zone)),
                None => When::AllDay(dep.0),
            };
            let flight = format!("{} {}", f.airline, number);
            let title = format!("✈ {from} → {to} {}", flight.trim());
            cal.event(format!("flight-{}{suffix}", f.uid), event, &title, from, &reference(&f.booking_ref), false);
        };
        hop("", &f.from, &f.to, &f.number, (f.depart_date, &f.depart_time), (f.arrive_date, &f.arrive_time));
        if f.round_trip {
            hop(
                "-back",
                &f.to,
                &f.from,
                &f.return_number,
                (f.return_date, &f.return_time),
                (f.return_arrive_date, &f.return_arrive_time),
            );
        }
    }

    for h in &plan.hotels {
        let place = if h.address.trim().is_empty() { &h.city } else { &h.address };
        let notes = reference(&h.booking_ref);
        for (suffix, label, date) in [("in", "Check in", h.check_in), ("out", "Check out", h.check_out)] {
            let title = format!("{label}: {}", h.name);
            cal.event(format!("hotel-{}-{suffix}", h.uid), When::AllDay(date), &title, place, &notes, false);
        }
    }

    for l in &plan.transport {
        let title = format!("{}: {} → {}", l.mode.name(), l.from, l.to);
        let notes = [l.details.clone(), reference(&l.booking_ref)].join("\n");
        let zone = zone(abroad(plan, l.date), home);
        cal.event(format!("leg-{}", l.uid), when(l.date, &l.time, &zone), &title, &l.from, notes.trim(), false);
    }

    for (date, day) in &plan.days {
        let zone = zone(abroad(plan, *date), home);
        for a in &day.activities {
            if a.what.trim().is_empty() {
                continue;
            }
            cal.event(format!("activity-{}", a.uid), when(*date, &a.time, &zone), &a.what, &a.place, "", false);
        }
    }

    let today = home.to_datetime(now).date();
    for r in plan.reminders(today) {
        if r.date < today {
            continue;
        }
        let kind = if r.cancel { "cancel" } else { "book" };
        cal.event(format!("{kind}-{}", r.id), When::AllDay(r.date), &r.text(), "", "", true);
    }

    line(&mut cal.out, "END:VCALENDAR");
    cal.out
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;
    use crate::model::{Due, Flight, Hotel};

    #[test]
    fn times_are_converted_from_where_they_happen() {
        let mut trip = Trip::default();
        trip.plan.flights.push(Flight {
            from: "BRU".into(),
            to: "HND".into(),
            depart_date: date(2027, 4, 8),
            depart_time: "13:00".into(),
            arrive_date: date(2027, 4, 9),
            arrive_time: "09:00".into(),
            uid: 7,
            ..Flight::default()
        });
        trip.plan.hotels.push(Hotel {
            name: "Inn, the; best".into(),
            due: Due { book_from: None, cancel_until: Some(date(2027, 3, 20)) },
            ..Hotel::default()
        });
        let home = TimeZone::fixed(Offset::constant(2));
        let ics = to_ics(&trip, &home, "2027-01-01T00:00:00Z".parse().unwrap());
        assert!(ics.contains("DTSTART:20270408T110000Z\r\nDTEND:20270409T000000Z"), "{ics}");
        assert!(ics.contains("UID:flight-7@trip-planner"));
        assert!(ics.contains("SUMMARY:Check in: Inn\\, the\\; best"));
        assert!(ics.contains("DTSTART;VALUE=DATE:20270320") && ics.contains("BEGIN:VALARM"));
        assert!(ics.split("\r\n").all(|l| l.len() <= 75));
    }
}
