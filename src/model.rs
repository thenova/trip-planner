//! Trip data, persistence and sanity checks.

use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::io;
use std::path::{Path, PathBuf};

use jiff::ToSpan;
use jiff::civil::{Date, date};
use serde::{Deserialize, Serialize};

/// Longest trip the day planner will generate days for.
pub const MAX_TRIP_DAYS: i32 = 90;

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Money {
    pub amount: f64,
    /// True when the amount is in Japanese yen, false for the home currency.
    pub yen: bool,
}

/// Dates to act by. Flattened into whatever can be booked.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Due {
    /// The first day it can be booked.
    pub book_from: Option<Date>,
    /// The last day it can be cancelled for free.
    pub cancel_until: Option<Date>,
}

impl Due {
    fn shift(&mut self, by: impl Fn(Date) -> Date) {
        self.book_from = self.book_from.map(&by);
        self.cancel_until = self.cancel_until.map(&by);
    }
}

/// Something with a date that should not slip by.
#[derive(Clone, PartialEq, Debug)]
pub struct Reminder {
    pub date: Date,
    /// Free cancellation ends, as opposed to booking opening.
    pub cancel: bool,
    pub what: String,
    /// Stays the same while the entry exists, for calendar apps.
    pub id: u64,
}

impl Reminder {
    pub fn text(&self) -> String {
        if self.cancel {
            format!("Last day to cancel free: {}", self.what)
        } else {
            format!("Booking opens: {}", self.what)
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Flight {
    pub from: String,
    pub to: String,
    pub airline: String,
    pub number: String,
    pub depart_date: Date,
    /// Local time at the departure airport, free text ("13:45").
    pub depart_time: String,
    pub arrive_date: Date,
    pub arrive_time: String,
    /// A return ticket: the flight back is covered by the same price.
    pub round_trip: bool,
    /// The `return_*` fields only count when `round_trip` is set.
    pub return_number: String,
    pub return_date: Date,
    pub return_time: String,
    pub return_arrive_date: Date,
    pub return_arrive_time: String,
    pub booking_ref: String,
    pub price: Money,
    /// The price is for one traveller, not for the whole group.
    pub per_person: bool,
    pub booked: bool,
    /// File names in the screenshots folder.
    pub screenshots: Vec<String>,
    /// File names in the attachments folder.
    pub attachments: Vec<String>,
    /// Tells entries apart when two devices are synced; 0 until saved.
    pub uid: u64,
    #[serde(flatten)]
    pub due: Due,
}

impl Default for Flight {
    fn default() -> Self {
        let day = date(2027, 4, 1);
        Flight {
            from: String::new(),
            to: String::new(),
            airline: String::new(),
            number: String::new(),
            depart_date: day,
            depart_time: String::new(),
            arrive_date: day,
            arrive_time: String::new(),
            round_trip: false,
            return_number: String::new(),
            return_date: day,
            return_time: String::new(),
            return_arrive_date: day,
            return_arrive_time: String::new(),
            booking_ref: String::new(),
            price: Money::default(),
            per_person: false,
            booked: false,
            screenshots: Vec::new(),
            attachments: Vec::new(),
            uid: 0,
            due: Due::default(),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotel {
    pub name: String,
    pub city: String,
    pub address: String,
    pub check_in: Date,
    pub check_out: Date,
    pub booking_ref: String,
    /// Total price for the whole stay.
    pub price: Money,
    /// The price is for one traveller, not for the whole group.
    pub per_person: bool,
    pub booked: bool,
    pub notes: String,
    /// File names in the screenshots folder.
    pub screenshots: Vec<String>,
    /// File names in the attachments folder.
    pub attachments: Vec<String>,
    /// Tells entries apart when two devices are synced; 0 until saved.
    pub uid: u64,
    #[serde(flatten)]
    pub due: Due,
}

impl Default for Hotel {
    fn default() -> Self {
        Hotel {
            name: String::new(),
            city: String::new(),
            address: String::new(),
            check_in: date(2027, 4, 1),
            check_out: date(2027, 4, 2),
            booking_ref: String::new(),
            price: Money::default(),
            per_person: false,
            booked: false,
            notes: String::new(),
            screenshots: Vec::new(),
            attachments: Vec::new(),
            uid: 0,
            due: Due::default(),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Activity {
    pub time: String,
    pub what: String,
    pub place: String,
    pub cost: Money,
    pub done: bool,
    pub booked: bool,
    /// File names in the attachments folder.
    pub attachments: Vec<String>,
    /// The thing to do this was planned from; 0 if typed in by hand.
    pub wish: u64,
    /// Tells entries apart when two devices are synced; 0 until saved.
    pub uid: u64,
    #[serde(flatten)]
    pub due: Due,
}

/// Something you would like to do, not tied to a day. Shared by all proposals.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Wish {
    pub title: String,
    /// Usually a city; things with the same one are listed together.
    pub location: String,
    pub description: String,
    /// File names in the screenshots folder.
    pub screenshots: Vec<String>,
    pub uid: u64,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
    pub city: String,
    pub notes: String,
    pub activities: Vec<Activity>,
    /// Places visited for the day, returning in the evening.
    pub daytrips: Vec<String>,
    /// Marked by hand as a travel day.
    pub travel: bool,
}

impl Day {
    pub fn is_empty(&self) -> bool {
        self.city.is_empty()
            && self.notes.is_empty()
            && self.activities.is_empty()
            && self.daytrips.is_empty()
            && !self.travel
    }

    pub fn sort_by_time(&mut self) {
        // Untimed activities go last; "9:00" sorts before "10:00".
        self.activities.sort_by_key(|a| {
            let t = a.time.trim();
            (t.is_empty(), format!("{t:0>5}"))
        });
    }
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Todo {
    pub text: String,
    pub done: bool,
    pub uid: u64,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Expense {
    pub what: String,
    pub price: Money,
    pub uid: u64,
}

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Train,
    Shinkansen,
    Metro,
    Bus,
    Taxi,
    Ferry,
    Car,
    Other,
}

impl Mode {
    pub const ALL: [Mode; 8] = [
        Mode::Train,
        Mode::Shinkansen,
        Mode::Metro,
        Mode::Bus,
        Mode::Taxi,
        Mode::Ferry,
        Mode::Car,
        Mode::Other,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Train => "Train",
            Mode::Shinkansen => "Shinkansen",
            Mode::Metro => "Metro",
            Mode::Bus => "Bus",
            Mode::Taxi => "Taxi",
            Mode::Ferry => "Ferry",
            Mode::Car => "Rental car",
            Mode::Other => "Other",
        }
    }
}

/// A journey on the ground (or water).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Leg {
    pub mode: Mode,
    pub date: Date,
    pub time: String,
    pub from: String,
    pub to: String,
    /// Line, train name, seat, platform…
    pub details: String,
    pub booking_ref: String,
    /// Total for all travellers.
    pub price: Money,
    pub booked: bool,
    /// File names in the screenshots folder.
    pub screenshots: Vec<String>,
    /// File names in the attachments folder.
    pub attachments: Vec<String>,
    /// Tells entries apart when two devices are synced; 0 until saved.
    pub uid: u64,
    #[serde(flatten)]
    pub due: Due,
}

impl Default for Leg {
    fn default() -> Self {
        Leg {
            mode: Mode::default(),
            date: date(2027, 4, 1),
            time: String::new(),
            from: String::new(),
            to: String::new(),
            details: String::new(),
            booking_ref: String::new(),
            price: Money { amount: 0.0, yen: true },
            booked: false,
            screenshots: Vec::new(),
            attachments: Vec::new(),
            uid: 0,
            due: Due::default(),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Content {
    Text(String),
    /// File name in the screenshots folder.
    Picture(String),
}

/// Something placed on an ideas page.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Item {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub content: Content,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct IdeaPage {
    pub title: String,
    pub items: Vec<Item>,
    pub uid: u64,
}

pub struct DayTrip {
    pub date: Date,
    /// Where you set out from, if the plan says where you are.
    pub base: Option<String>,
    pub to: String,
}

/// A place on the route and when you are there.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(from = "SavedStop")]
pub struct Stop {
    pub name: String,
    pub arrive: Option<Date>,
    pub leave: Option<Date>,
    pub uid: u64,
}

/// Routes saved before stops had dates are plain names.
#[derive(Deserialize)]
#[serde(untagged)]
enum SavedStop {
    Name(String),
    Full {
        name: String,
        arrive: Option<Date>,
        leave: Option<Date>,
        #[serde(default)]
        uid: u64,
    },
}

impl From<SavedStop> for Stop {
    fn from(saved: SavedStop) -> Self {
        match saved {
            SavedStop::Name(name) => Stop { name, ..Stop::default() },
            SavedStop::Full { name, arrive, leave, uid } => Stop { name, arrive, leave, uid },
        }
    }
}

impl Stop {
    /// "Thu 8 Apr – Sat 10 Apr", or as much of it as is known.
    pub fn dates(&self) -> String {
        match (self.arrive, self.leave) {
            (Some(a), Some(l)) if a == l => short_date(a),
            (Some(a), Some(l)) => format!("{} – {}", short_date(a), short_date(l)),
            (Some(a), None) => format!("from {}", short_date(a)),
            (None, Some(l)) => format!("until {}", short_date(l)),
            (None, None) => String::new(),
        }
    }
}

/// The route stop whose dates cover `d`; the later one on a moving day.
fn stop_on(stops: &[Stop], d: Date) -> Option<&str> {
    stops
        .iter()
        .filter(|s| s.arrive.is_some() || s.leave.is_some())
        .filter(|s| s.arrive.is_none_or(|a| a <= d) && s.leave.is_none_or(|l| d <= l))
        .max_by_key(|s| s.arrive)
        .map(|s| s.name.as_str())
}

/// After the dates of stop `i` were edited, keeps the neighbours that joined
/// up with it joined up. `before` is the stop as it was.
pub fn join_neighbours(stops: &mut [Stop], i: usize, before: &Stop) {
    let now = stops[i].clone();
    if let (true, Some(leave)) = (now.leave != before.leave, now.leave)
        && let Some(next) = stops.get_mut(i + 1)
        && next.arrive == before.leave
    {
        next.arrive = Some(leave);
        next.leave = next.leave.map(|l| l.max(leave));
    }
    if let (true, Some(arrive)) = (now.arrive != before.arrive, now.arrive)
        && i > 0
        && stops[i - 1].leave == before.arrive
    {
        stops[i - 1].leave = Some(arrive);
        stops[i - 1].arrive = stops[i - 1].arrive.map(|a| a.min(arrive));
    }
}

/// Swaps stop `i` with the one after it. Each keeps its number of nights and
/// the pair still covers the same dates.
pub fn swap_with_next(stops: &mut [Stop], i: usize) {
    let (first, second) = (stops[i].clone(), stops[i + 1].clone());
    stops.swap(i, i + 1);
    let (Some(start), Some(middle), Some(next), Some(end)) =
        (first.arrive, first.leave, second.arrive, second.leave)
    else {
        return;
    };
    let turn = start.checked_add((end - next).get_days().days()).unwrap_or(start);
    let gap = (next - middle).get_days();
    stops[i].arrive = Some(start);
    stops[i].leave = Some(turn);
    stops[i + 1].arrive = Some(turn.checked_add(gap.days()).unwrap_or(turn));
    stops[i + 1].leave = Some(end);
}

/// Removes stop `i`; its nights go to the stop before it (or after, if first).
pub fn remove_stop(stops: &mut Vec<Stop>, i: usize) {
    let gone = stops.remove(i);
    if i > 0 {
        if stops[i - 1].leave == gone.arrive && gone.leave.is_some() {
            stops[i - 1].leave = gone.leave;
        }
    } else if let Some(next) = stops.first_mut()
        && next.arrive == gone.leave
        && gone.arrive.is_some()
    {
        next.arrive = gone.arrive;
    }
}

/// Adds a stop at the end, taking the last night of the previous one when that
/// one has nights to spare.
pub fn add_stop(stops: &mut Vec<Stop>, name: &str, first_day: Date) {
    let day = |d: Date, by: i32| d.checked_add(by.days()).unwrap_or(d);
    let (mut arrive, mut leave) = (first_day, day(first_day, 1));
    if let Some(last) = stops.last_mut()
        && let Some(until) = last.leave
    {
        (arrive, leave) = (until, day(until, 1));
        if last.arrive.is_some_and(|a| (until - a).get_days() >= 2) {
            (arrive, leave) = (day(until, -1), until);
            last.leave = Some(arrive);
        }
    }
    stops.push(Stop {
        name: name.to_string(),
        arrive: Some(arrive),
        leave: Some(leave),
        uid: 0,
    });
}

/// How a day is coloured.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum DayKind {
    Moving,
    DayTrip,
    City,
}

impl DayKind {
    pub const ALL: [DayKind; 3] = [DayKind::Moving, DayKind::City, DayKind::DayTrip];

    pub fn name(self) -> &'static str {
        match self {
            DayKind::Moving => "Travel",
            DayKind::DayTrip => "Day trip",
            DayKind::City => "In a city",
        }
    }

    pub fn rgb(self) -> (u8, u8, u8) {
        match self {
            DayKind::Moving => (128, 82, 190),
            DayKind::DayTrip => (43, 108, 196),
            DayKind::City => (47, 143, 86),
        }
    }

    pub fn hex(self) -> String {
        let (r, g, b) = self.rgb();
        format!("#{r:02x}{g:02x}{b:02x}")
    }
}

/// One proposal for the trip: its dates and everything that depends on them.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    /// Optional name, such as "Cherry blossom".
    pub label: String,
    pub start: Date,
    pub end: Date,
    pub notes: String,
    pub flights: Vec<Flight>,
    pub hotels: Vec<Hotel>,
    pub transport: Vec<Leg>,
    pub days: BTreeMap<Date, Day>,
    pub expenses: Vec<Expense>,
    /// Stops in an order chosen by hand; empty means "follow the itinerary".
    pub route: Vec<Stop>,
    pub uid: u64,
}

impl Default for Plan {
    fn default() -> Self {
        Plan {
            label: String::new(),
            start: date(2027, 4, 1),
            end: date(2027, 4, 15),
            notes: String::new(),
            flights: Vec::new(),
            hotels: Vec::new(),
            transport: Vec::new(),
            days: BTreeMap::new(),
            expenses: Vec::new(),
            route: Vec::new(),
            uid: 0,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Trip {
    pub name: String,
    pub travellers: u32,
    pub home_currency: String,
    /// How many yen one unit of the home currency buys.
    pub yen_per_home: f64,
    /// Total budget in the home currency; 0 means "not set".
    pub budget: f64,
    pub checklist: Vec<Todo>,
    /// What to take along.
    pub packing: Vec<Todo>,
    pub ideas: Vec<IdeaPage>,
    /// Things to do, to be dragged onto days.
    pub wishes: Vec<Wish>,
    /// Places put on the route map by hand.
    pub pins: BTreeMap<String, (f64, f64)>,
    /// Dark or light; `None` follows Windows.
    pub dark: Option<bool>,
    /// OneNote section picked last time.
    pub onenote_section: String,
    /// The proposal being edited. Flattened so that files saved before there
    /// were proposals still load.
    #[serde(flatten)]
    pub plan: Plan,
    /// The other proposals.
    pub others: Vec<Plan>,
}

impl Default for Trip {
    fn default() -> Self {
        let checklist = [
            "Check passport validity",
            "Check entry / visa rules for your nationality",
            "Book flights",
            "Book hotels",
            "Travel insurance",
            "Compare rail pass with single tickets",
            "eSIM or pocket Wi-Fi",
            "Tell bank about the trip / get some yen",
            "Fill in Visit Japan Web before departure",
        ];
        Trip {
            name: "Japan 2027".into(),
            travellers: 1,
            home_currency: "EUR".into(),
            yen_per_home: 170.0,
            budget: 0.0,
            checklist: checklist
                .iter()
                .map(|t| Todo {
                    text: t.to_string(),
                    done: false,
                    uid: 0,
                })
                .collect(),
            packing: default_packing(),
            ideas: Vec::new(),
            wishes: Vec::new(),
            pins: BTreeMap::new(),
            dark: None,
            onenote_section: String::new(),
            plan: Plan::default(),
            others: Vec::new(),
        }
    }
}

/// A start for the packing list. The ids are fixed so that two devices that
/// each made this list recognise it as the same one.
fn default_packing() -> Vec<Todo> {
    [
        "Passport",
        "Flight tickets and booking confirmations",
        "Bank card and some cash",
        "Phone and charger",
        "Power adapter (Japan uses flat two-pin plugs, type A)",
        "Power bank (in hand luggage)",
        "Medicines, with prescriptions",
        "Toiletries",
        "Comfortable walking shoes",
        "Shoes that slip on and off easily",
        "Socks without holes",
        "Clothes",
        "Rain jacket or small umbrella",
        "Small towel or handkerchief",
    ]
    .iter()
    .zip(1..)
    .map(|(text, uid)| Todo { text: text.to_string(), done: false, uid })
    .collect()
}

#[derive(Default)]
pub struct Totals {
    pub flights: f64,
    pub hotels: f64,
    pub transport: f64,
    pub activities: f64,
    pub other: f64,
}

impl Totals {
    pub fn total(&self) -> f64 {
        self.flights + self.hotels + self.transport + self.activities + self.other
    }
}

impl Plan {
    /// Every date from start to end inclusive (capped at `MAX_TRIP_DAYS`).
    pub fn dates(&self) -> Vec<Date> {
        std::iter::successors(Some(self.start), |d| d.tomorrow().ok())
            .take_while(|d| *d <= self.end)
            .take(MAX_TRIP_DAYS as usize)
            .collect()
    }

    /// Dates shown in the planner: the trip itself plus any other day that
    /// already has content, so changing the trip dates never hides a plan.
    pub fn planner_dates(&self) -> Vec<Date> {
        let mut dates = self.dates();
        dates.extend(
            self.days
                .iter()
                .filter(|(d, day)| !day.is_empty() && !dates.contains(d))
                .map(|(d, _)| *d)
                .collect::<Vec<_>>(),
        );
        dates.extend(self.transport.iter().map(|l| l.date));
        dates.sort();
        dates.dedup();
        dates
    }

    pub fn in_trip(&self, d: Date) -> bool {
        d >= self.start && d <= self.end
    }

    /// Indices of the journeys on `d`, earliest first.
    pub fn legs_on(&self, d: Date) -> Vec<usize> {
        let mut legs: Vec<usize> = (0..self.transport.len())
            .filter(|&i| self.transport[i].date == d)
            .collect();
        legs.sort_by_key(|&i| {
            let t = self.transport[i].time.trim();
            (t.is_empty(), format!("{t:0>5}"))
        });
        legs
    }

    /// Exchanges the plans of two days. Journeys that are not booked yet move
    /// along; booked ones keep the date on the ticket.
    pub fn swap_days(&mut self, a: Date, b: Date) {
        let first = self.days.remove(&a).unwrap_or_default();
        let second = self.days.remove(&b).unwrap_or_default();
        if !first.is_empty() {
            self.days.insert(b, first);
        }
        if !second.is_empty() {
            self.days.insert(a, second);
        }
        for l in self.transport.iter_mut().filter(|l| !l.booked) {
            if l.date == a {
                l.date = b;
            } else if l.date == b {
                l.date = a;
            }
        }
    }

    /// The city you set out from on `d`.
    pub fn base_on(&self, d: Date) -> Option<String> {
        let hotel = self.hotel_on(d).map(|h| h.city.clone()).filter(|c| !c.is_empty());
        hotel.or_else(|| self.location_on(d))
    }

    pub fn daytrips(&self) -> Vec<DayTrip> {
        self.days
            .iter()
            .flat_map(|(d, day)| {
                day.daytrips.iter().map(|to| DayTrip {
                    date: *d,
                    base: self.base_on(*d),
                    to: to.clone(),
                })
            })
            .collect()
    }

    /// The stops of the trip in order.
    pub fn stops(&self) -> Vec<Stop> {
        if !self.route.is_empty() {
            return self.route.clone();
        }
        let mut stops: Vec<Stop> = Vec::new();
        let mut visit = |name: &str, d: Date| {
            let name = name.trim();
            if name.is_empty() {
                return;
            }
            if let Some(last) = stops.last_mut() {
                // Moving on means leaving the previous place that day.
                last.leave = Some(d);
                if crate::places::key(&last.name) == crate::places::key(name) {
                    return;
                }
            }
            stops.push(Stop {
                name: name.to_string(),
                arrive: Some(d),
                leave: Some(d),
                uid: 0,
            });
        };
        for d in self.planner_dates() {
            let city = self.days.get(&d).map_or("", |day| &day.city);
            let legs = self.legs_on(d);
            // On a travel day the journeys say where you go.
            for &i in &legs {
                visit(&self.transport[i].from, d);
                visit(&self.transport[i].to, d);
            }
            if legs.is_empty() {
                if !city.is_empty() {
                    visit(city, d);
                } else if let Some(h) = self.hotel_on(d) {
                    visit(&h.city, d);
                }
            }
        }
        stops
    }

    /// Where the route map says you are on `d`; on a moving day that is where
    /// you arrive.
    pub fn location_on(&self, d: Date) -> Option<String> {
        stop_on(&self.stops(), d).map(str::to_string)
    }

    /// Replaces the route. A day whose city only repeated the old route takes
    /// the new place; a city that says something else is left alone.
    pub fn set_route(&mut self, route: Vec<Stop>) {
        let old = self.stops();
        for (d, day) in &mut self.days {
            let echo = stop_on(&old, *d)
                .is_some_and(|was| crate::places::key(was) == crate::places::key(&day.city));
            if echo {
                day.city = stop_on(&route, *d).unwrap_or_default().to_string();
            }
        }
        self.route = route;
    }

    /// Applies dates picked by the user. A new first day moves the whole plan
    /// (see `move_start`); otherwise only the last day changes.
    pub fn set_dates(&mut self, start: Date, end: Date) {
        if start != self.start {
            self.move_start(start);
        } else {
            let latest = start.checked_add((MAX_TRIP_DAYS - 1).days()).unwrap_or(start);
            self.end = end.clamp(start, latest);
        }
    }

    /// Moves the trip to a new first day, keeping its length. Day plans, route
    /// dates and anything not booked move along; bookings keep their dates.
    pub fn move_start(&mut self, start: Date) {
        let by = (start - self.start).get_days();
        let shift = |d: Date| d.checked_add(by.days()).unwrap_or(d);
        self.start = start;
        self.end = shift(self.end);
        self.days = std::mem::take(&mut self.days)
            .into_iter()
            .map(|(d, day)| (shift(d), day))
            .collect();
        for stop in &mut self.route {
            stop.arrive = stop.arrive.map(shift);
            stop.leave = stop.leave.map(shift);
        }
        for f in self.flights.iter_mut().filter(|f| !f.booked) {
            f.depart_date = shift(f.depart_date);
            f.arrive_date = shift(f.arrive_date);
            f.return_date = shift(f.return_date);
            f.return_arrive_date = shift(f.return_arrive_date);
            f.due.shift(shift);
        }
        for h in self.hotels.iter_mut().filter(|h| !h.booked) {
            h.due.shift(shift);
            h.check_in = shift(h.check_in);
            h.check_out = shift(h.check_out);
        }
        for l in self.transport.iter_mut().filter(|l| !l.booked) {
            l.date = shift(l.date);
            l.due.shift(shift);
        }
        for a in self.days.values_mut().flat_map(|d| &mut d.activities).filter(|a| !a.booked) {
            a.due.shift(shift);
        }
    }

    /// The places the route map takes you through on `d`: where you leave and
    /// where you arrive. Empty when you stay put.
    fn moves_on(&self, d: Date) -> Vec<String> {
        let key = crate::places::key;
        let mut places: Vec<String> = Vec::new();
        for w in self.stops().windows(2) {
            if w[1].arrive.or(w[0].leave) == Some(d) && key(&w[0].name) != key(&w[1].name) {
                if places.is_empty() {
                    places.push(w[0].name.clone());
                }
                places.push(w[1].name.clone());
            }
        }
        places
    }

    /// The place from the route map ("Tokyo → Kyoto" on a travel day), or
    /// "Unknown".
    pub fn place_on(&self, d: Date) -> String {
        let moves = self.moves_on(d);
        if !moves.is_empty() {
            return moves.join(" → ");
        }
        self.location_on(d).unwrap_or_else(|| "Unknown".into())
    }

    /// The place plus any day trip: "Kyoto · day trip to Nara".
    pub fn day_label(&self, d: Date) -> String {
        let trips = self.days.get(&d).map_or(&[][..], |day| &day.daytrips);
        if trips.is_empty() {
            self.place_on(d)
        } else {
            format!("{} · day trip to {}", self.place_on(d), trips.join(" and "))
        }
    }

    /// `None` when the plan does not say where you are.
    pub fn day_kind(&self, d: Date) -> Option<DayKind> {
        let key = crate::places::key;
        if self.days.get(&d).is_some_and(|day| day.travel) {
            return Some(DayKind::Moving);
        }
        if !self.moves_on(d).is_empty() {
            return Some(DayKind::Moving);
        }
        if self.days.get(&d).is_some_and(|day| !day.daytrips.is_empty()) {
            return Some(DayKind::DayTrip);
        }
        // A longer journey that the route does not show (hand-made route).
        let travels = self.transport.iter().any(|l| {
            l.date == d
                && !matches!(l.mode, Mode::Metro | Mode::Taxi)
                && !l.from.is_empty()
                && !l.to.is_empty()
                && key(&l.from) != key(&l.to)
        });
        if travels {
            return Some(DayKind::Moving);
        }
        self.location_on(d).map(|_| DayKind::City)
    }

    /// The hotel you sleep in on the night starting on `d`.
    pub fn hotel_on(&self, d: Date) -> Option<&Hotel> {
        self.hotels
            .iter()
            .find(|h| h.check_in <= d && d < h.check_out)
    }

    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        let dates = self.dates();

        // Nights spent on a plane do not need a hotel.
        let in_the_air = |d: Date| {
            self.flights
                .iter()
                .any(|f| {
                    (f.depart_date <= d && d < f.arrive_date)
                        || (f.round_trip && f.return_date <= d && d < f.return_arrive_date)
                })
        };
        let uncovered: Vec<String> = dates
            .iter()
            .filter(|d| **d < self.end && self.hotel_on(**d).is_none() && !in_the_air(**d))
            .map(|d| short_date(*d))
            .collect();
        if !uncovered.is_empty() {
            out.push(format!("No hotel for the night of: {}", uncovered.join(", ")));
        }

        for h in &self.hotels {
            if h.check_out <= h.check_in {
                out.push(format!(
                    "Hotel '{}': check-out must be after check-in",
                    h.name
                ));
            }
        }
        for (i, a) in self.hotels.iter().enumerate() {
            for b in &self.hotels[i + 1..] {
                if a.check_in < b.check_out && b.check_in < a.check_out {
                    out.push(format!("Hotels '{}' and '{}' overlap", a.name, b.name));
                }
            }
        }
        for f in self.flights.iter().filter(|f| f.round_trip) {
            if f.return_date < f.arrive_date {
                out.push(format!(
                    "Flight {} → {}: the flight back leaves before you get there",
                    f.from, f.to
                ));
            }
        }
        for f in &self.flights {
            if f.arrive_date < f.depart_date.yesterday().unwrap_or(f.depart_date) {
                out.push(format!(
                    "Flight {} → {} arrives before it departs",
                    f.from, f.to
                ));
            }
        }

        let holiday = |d: &Date| match (d.month(), d.day()) {
            (4, 29..=30) | (5, 1..=5) => Some("Golden Week"),
            (8, 11..=16) => Some("Obon"),
            (12, 29..=31) | (1, 1..=3) => Some("New Year"),
            _ => None,
        };
        let mut seen = Vec::new();
        for name in dates.iter().filter_map(holiday) {
            if !seen.contains(&name) {
                seen.push(name);
                out.push(format!(
                    "Your dates overlap {name}: book early, expect crowds and higher prices"
                ));
            }
        }
        out
    }

    /// Booking and cancellation dates that still matter on `today`, soonest
    /// first. Something that can be booked stays listed until it is.
    pub fn reminders(&self, today: Date) -> Vec<Reminder> {
        let mut out = Vec::new();
        let mut add = |due: &Due, booked: bool, uid: u64, what: String| {
            if let Some(date) = due.book_from.filter(|_| !booked) {
                out.push(Reminder { date, cancel: false, what: what.clone(), id: uid });
            }
            if let Some(date) = due.cancel_until.filter(|d| *d >= today) {
                out.push(Reminder { date, cancel: true, what, id: uid });
            }
        };
        let or = |text: &str, other: &str| {
            if text.trim().is_empty() { other.to_string() } else { text.to_string() }
        };
        for f in &self.flights {
            add(&f.due, f.booked, f.uid, format!("flight {} → {}", f.from, f.to));
        }
        for h in &self.hotels {
            add(&h.due, h.booked, h.uid, or(&h.name, "hotel"));
        }
        for l in &self.transport {
            add(&l.due, l.booked, l.uid, format!("{} {} → {}", l.mode.name(), l.from, l.to));
        }
        for a in self.days.values().flat_map(|d| &d.activities) {
            add(&a.due, a.booked || a.done, a.uid, or(&a.what, "activity"));
        }
        out.sort_by(|a, b| (a.date, a.cancel, &a.what).cmp(&(b.date, b.cancel, &b.what)));
        out
    }

    pub fn nights(&self) -> i32 {
        (self.end - self.start).get_days().max(0)
    }

    pub fn range(&self) -> String {
        format!("{} – {}", short_date(self.start), short_date(self.end))
    }

    pub fn title(&self) -> String {
        if self.label.trim().is_empty() {
            self.range()
        } else {
            format!("{}: {}", self.label.trim(), self.range())
        }
    }

    /// How often a thing to do is on the calendar.
    pub fn times_planned(&self, wish: u64) -> usize {
        self.days.values().flat_map(|d| &d.activities).filter(|a| a.wish == wish).count()
    }

    /// Takes the `i`th activity off a day, and the day too if nothing is left.
    pub fn remove_activity(&mut self, date: Date, i: usize) -> Option<Activity> {
        let day = self.days.get_mut(&date)?;
        let activity = (i < day.activities.len()).then(|| day.activities.remove(i));
        if day.is_empty() {
            self.days.remove(&date);
        }
        activity
    }

    /// Moves an activity, with its booking and tickets, to another day.
    pub fn move_activity(&mut self, from: Date, i: usize, to: Date) {
        if from != to
            && let Some(activity) = self.remove_activity(from, i)
        {
            self.days.entry(to).or_default().activities.push(activity);
        }
    }

    /// A copy of this plan moved to other dates. Hotels and day plans keep
    /// their position counted from the first day; flights in the second half
    /// (the way home) keep it counted from the last day. Bookings belong to the
    /// original dates, so they are cleared; prices stay as estimates.
    pub fn moved_to(&self, start: Date, end: Date) -> Plan {
        let from_start = (start - self.start).get_days();
        let from_end = (end - self.end).get_days();
        let shift = |d: Date, by: i32| d.checked_add(by.days()).unwrap_or(d);

        let mut plan = self.clone();
        plan.label = String::new();
        plan.uid = 0;
        plan.start = start;
        plan.end = end;
        for f in &mut plan.flights {
            let going_home =
                (f.depart_date - self.end).get_days().abs() < (f.depart_date - self.start).get_days().abs();
            let by = if going_home { from_end } else { from_start };
            f.depart_date = shift(f.depart_date, by);
            f.arrive_date = shift(f.arrive_date, by);
            // The way back keeps its place counted from the last day.
            f.return_date = shift(f.return_date, from_end);
            f.return_arrive_date = shift(f.return_arrive_date, from_end);
            f.booked = false;
            f.booking_ref.clear();
            f.screenshots.clear();
            f.attachments.clear();
            f.due = Due::default();
        }
        for h in &mut plan.hotels {
            h.check_in = shift(h.check_in, from_start);
            h.check_out = shift(h.check_out, from_start);
            h.booked = false;
            h.booking_ref.clear();
            h.screenshots.clear();
            h.attachments.clear();
            h.due = Due::default();
        }
        for l in &mut plan.transport {
            l.date = shift(l.date, from_start);
            l.booked = false;
            l.booking_ref.clear();
            l.screenshots.clear();
            l.attachments.clear();
            l.due = Due::default();
        }
        for stop in &mut plan.route {
            stop.arrive = stop.arrive.map(|d| shift(d, from_start));
            stop.leave = stop.leave.map(|d| shift(d, from_start));
        }
        plan.days = self
            .days
            .iter()
            .map(|(d, day)| (shift(*d, from_start), day.clone()))
            .collect();
        for a in plan.days.values_mut().flat_map(|d| &mut d.activities) {
            a.done = false;
            a.booked = false;
            a.attachments.clear();
            a.due = Due::default();
        }
        plan
    }
}

impl Trip {
    pub fn to_home(&self, m: &Money) -> f64 {
        if !m.yen {
            m.amount
        } else if self.yen_per_home > 0.0 {
            m.amount / self.yen_per_home
        } else {
            0.0
        }
    }

    /// Just what is needed to convert prices, so a list can be edited while
    /// they are being worked out.
    pub fn rates(&self) -> Trip {
        Trip {
            travellers: self.travellers,
            home_currency: self.home_currency.clone(),
            yen_per_home: self.yen_per_home,
            ..Trip::default()
        }
    }

    /// What a price comes to for everyone, in the home currency.
    pub fn group_price(&self, price: &Money, per_person: bool) -> f64 {
        let people = if per_person { self.travellers.max(1) } else { 1 };
        self.to_home(price) * f64::from(people)
    }

    pub fn totals(&self) -> Totals {
        self.totals_of(&self.plan)
    }

    pub fn totals_of(&self, plan: &Plan) -> Totals {
        let sum = |prices: &mut dyn Iterator<Item = &Money>| -> f64 {
            // An empty float sum is -0.0, which would print as "-0".
            prices.map(|m| self.to_home(m)).sum::<f64>() + 0.0
        };
        Totals {
            flights: plan.flights.iter().map(|f| self.group_price(&f.price, f.per_person)).sum::<f64>() + 0.0,
            hotels: plan.hotels.iter().map(|h| self.group_price(&h.price, h.per_person)).sum::<f64>() + 0.0,
            transport: sum(&mut plan.transport.iter().map(|l| &l.price)),
            activities: sum(&mut plan.days
                .values()
                .flat_map(|d| &d.activities)
                .map(|a| &a.cost)),
            other: sum(&mut plan.expenses.iter().map(|e| &e.price)),
        }
    }

    /// Gives every entry that lacks one (or shares one) an id of its own.
    pub fn assign_ids(&mut self) {
        let mut plans = HashSet::new();
        for plan in std::iter::once(&mut self.plan).chain(&mut self.others) {
            give(&mut plan.uid, &mut plans);
            let mut seen = HashSet::new();
            plan.flights.iter_mut().for_each(|x| give(&mut x.uid, &mut seen));
            plan.hotels.iter_mut().for_each(|x| give(&mut x.uid, &mut seen));
            plan.transport.iter_mut().for_each(|x| give(&mut x.uid, &mut seen));
            plan.expenses.iter_mut().for_each(|x| give(&mut x.uid, &mut seen));
            plan.route.iter_mut().for_each(|x| give(&mut x.uid, &mut seen));
            for day in plan.days.values_mut() {
                day.activities.iter_mut().for_each(|x| give(&mut x.uid, &mut seen));
            }
        }
        let mut seen = HashSet::new();
        self.checklist.iter_mut().for_each(|x| give(&mut x.uid, &mut seen));
        let mut seen = HashSet::new();
        self.packing.iter_mut().for_each(|x| give(&mut x.uid, &mut seen));
        self.ideas.iter_mut().for_each(|x| give(&mut x.uid, &mut seen));
        let mut seen = HashSet::new();
        self.wishes.iter_mut().for_each(|x| give(&mut x.uid, &mut seen));
    }

    /// Puts a thing to do on a day of the open proposal.
    pub fn schedule(&mut self, wish: u64, date: Date) {
        let Some(w) = self.wishes.iter().find(|w| w.uid == wish) else {
            return;
        };
        let activity = Activity {
            what: w.title.clone(),
            cost: Money { amount: 0.0, yen: true },
            wish,
            ..Activity::default()
        };
        self.plan.days.entry(date).or_default().activities.push(activity);
    }

    /// Gives planned activities the new title, unless they were reworded.
    pub fn rename_wish(&mut self, wish: u64, from: &str, to: &str) {
        for plan in std::iter::once(&mut self.plan).chain(&mut self.others) {
            for a in plan.days.values_mut().flat_map(|d| &mut d.activities) {
                if a.wish == wish && a.what == from {
                    a.what = to.to_string();
                }
            }
        }
    }

    /// Starts editing a new proposal; the current one is kept.
    pub fn add_proposal(&mut self, plan: Plan) {
        let previous = std::mem::replace(&mut self.plan, plan);
        self.others.push(previous);
    }

    /// Switches to `others[i]`.
    pub fn open_proposal(&mut self, i: usize) {
        if let Some(other) = self.others.get_mut(i) {
            std::mem::swap(&mut self.plan, other);
        }
    }

    /// All proposals by date. `None` marks the one being edited, `Some(i)` is
    /// `others[i]`.
    pub fn proposals(&self) -> Vec<(Option<usize>, &Plan)> {
        let mut all = vec![(None, &self.plan)];
        all.extend(self.others.iter().enumerate().map(|(i, p)| (Some(i), p)));
        all.sort_by(|(_, a), (_, b)| (a.start, a.end, &a.label).cmp(&(b.start, b.end, &b.label)));
        all
    }
}

fn give(uid: &mut u64, seen: &mut HashSet<u64>) {
    while *uid == 0 || !seen.insert(*uid) {
        *uid = new_id();
    }
}

/// A random number that another device is very unlikely to pick too. It stays
/// below 2^53 so that any JSON reader keeps it exact.
pub fn new_id() -> u64 {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    (hasher.finish() >> 11).max(1)
}

pub fn short_date(d: Date) -> String {
    d.strftime("%a %-d %b").to_string()
}

pub fn data_path() -> PathBuf {
    if let Some(p) = std::env::var_os("JAPAN_PLANNER_DATA") {
        return p.into();
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("JapanPlanner").join("trip.json")
}

/// Returns the trip and, if something went wrong, a message for the user.
/// The flag says whether it is safe to save over `path`.
pub fn load(path: &Path) -> (Trip, Option<String>, bool) {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (Trip::default(), None, true),
        Err(e) => {
            let msg = format!("Could not read {}: {e}. Nothing will be saved.", path.display());
            return (Trip::default(), Some(msg), false);
        }
    };
    match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(trip) => (trip, None, true),
        Err(e) => {
            // Keep the unreadable file so nothing is lost.
            let stamp = jiff::ZonedDateTime::now().strftime("%Y%m%d-%H%M%S").to_string();
            let backup = path.with_extension(format!("broken-{stamp}.json"));
            match fs::rename(path, &backup) {
                Ok(()) => {
                    let msg = format!(
                        "The saved trip could not be read ({e}). It was kept as {}.",
                        backup.display()
                    );
                    (Trip::default(), Some(msg), true)
                }
                Err(_) => {
                    let msg = format!("The saved trip could not be read ({e}). Nothing will be saved.");
                    (Trip::default(), Some(msg), false)
                }
            }
        }
    }
}

pub fn save(path: &Path, trip: &Trip) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_string_pretty(trip)?)?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_inclusive() {
        let trip = Trip::default();
        assert_eq!(trip.plan.dates().len(), 15);
    }

    #[test]
    fn hotel_gaps_are_reported_until_covered() {
        let mut trip = Trip::default();
        trip.plan.end = date(2027, 4, 3);
        assert!(trip.plan.warnings()[0].contains("Thu 1 Apr, Fri 2 Apr"));
        trip.plan.hotels.push(Hotel {
            check_in: date(2027, 4, 1),
            check_out: date(2027, 4, 3),
            ..Hotel::default()
        });
        assert!(trip.plan.warnings().is_empty());
    }

    #[test]
    fn golden_week_is_flagged_once() {
        let mut trip = Trip::default();
        trip.plan.start = date(2027, 4, 28);
        trip.plan.end = date(2027, 5, 6);
        let n = trip.plan.warnings().iter().filter(|w| w.contains("Golden Week")).count();
        assert_eq!(n, 1);
    }

    #[test]
    fn yen_is_converted() {
        let mut trip = Trip::default();
        trip.yen_per_home = 100.0;
        trip.plan.expenses.push(Expense {
            what: "pass".into(),
            price: Money { amount: 5000.0, yen: true },
            uid: 0,
        });
        assert_eq!(trip.totals().total(), 50.0);
    }

    #[test]
    fn plans_outside_the_trip_stay_visible() {
        let mut trip = Trip::default();
        let outside = date(2027, 6, 1);
        trip.plan.days.insert(outside, Day { city: "Nara".into(), ..Day::default() });
        assert!(trip.plan.planner_dates().contains(&outside));
    }

    #[test]
    fn save_then_load_round_trips() {
        let path = std::env::temp_dir().join(format!("jp-test-{}.json", std::process::id()));
        let mut trip = Trip::default();
        trip.plan.days.insert(date(2027, 4, 2), Day { city: "京都".into(), ..Day::default() });
        save(&path, &trip).unwrap();
        save(&path, &trip).unwrap(); // overwriting works too
        let (loaded, msg, ok) = load(&path);
        fs::remove_file(&path).unwrap();
        assert!(msg.is_none() && ok);
        assert_eq!(loaded, trip);
    }

    #[test]
    fn files_from_before_proposals_still_load() {
        let old = r#"{"name":"Old","start":"2027-05-17","end":"2027-05-31","travellers":2,
            "hotels":[{"name":"Inn"}],"days":{"2027-05-18":{"city":"Nara"}}}"#;
        let trip: Trip = serde_json::from_str(old).unwrap();
        assert_eq!(trip.plan.start, date(2027, 5, 17));
        assert_eq!(trip.plan.hotels[0].name, "Inn");
        assert_eq!(trip.plan.days[&date(2027, 5, 18)].city, "Nara");
        assert!(trip.others.is_empty());
    }

    #[test]
    fn older_files_get_the_same_packing_list_everywhere() {
        let load = || serde_json::from_str::<Trip>(r#"{"name":"Old"}"#).unwrap();
        let (mut a, b) = (load(), load());
        a.assign_ids();
        assert!(!a.packing.is_empty());
        assert_eq!(a.packing, b.packing);
        // A list that was emptied stays empty.
        let emptied: Trip = serde_json::from_str(r#"{"packing":[]}"#).unwrap();
        assert!(emptied.packing.is_empty());
    }

    #[test]
    fn switching_proposals_keeps_both() {
        let mut trip = Trip::default();
        let first = trip.plan.clone();
        let second = Plan {
            start: date(2027, 5, 17),
            end: date(2027, 5, 31),
            ..Plan::default()
        };
        trip.add_proposal(second.clone());
        assert_eq!(trip.plan, second);
        trip.open_proposal(0);
        assert_eq!(trip.plan, first);
        assert_eq!(trip.others, vec![second]);
    }

    #[test]
    fn copying_moves_plans_and_clears_bookings() {
        let mut plan = Plan {
            start: date(2027, 4, 8),
            end: date(2027, 4, 24),
            ..Plan::default()
        };
        for day in [date(2027, 4, 8), date(2027, 4, 24)] {
            plan.flights.push(Flight {
                depart_date: day,
                arrive_date: day,
                booked: true,
                booking_ref: "ABC".into(),
                ..Flight::default()
            });
        }
        plan.days.insert(date(2027, 4, 9), Day { city: "Tokyo".into(), ..Day::default() });

        let moved = plan.moved_to(date(2027, 5, 17), date(2027, 5, 31));
        assert_eq!(moved.flights[0].depart_date, date(2027, 5, 17));
        assert_eq!(moved.flights[1].depart_date, date(2027, 5, 31));
        assert!(!moved.flights[0].booked && moved.flights[0].booking_ref.is_empty());
        assert_eq!(moved.days[&date(2027, 5, 18)].city, "Tokyo");
    }

    #[test]
    fn swapping_days_moves_only_unbooked_journeys() {
        let (a, b) = (date(2027, 4, 2), date(2027, 4, 3));
        let mut plan = Plan::default();
        plan.transport.push(Leg { date: a, ..Leg::default() });
        plan.transport.push(Leg { date: a, booked: true, ..Leg::default() });
        plan.swap_days(a, b);
        assert_eq!((plan.transport[0].date, plan.transport[1].date), (b, a));
    }

    #[test]
    fn route_follows_the_itinerary() {
        let mut plan = Plan::default();
        let day = |c: &str| Day { city: c.into(), ..Day::default() };
        plan.days.insert(date(2027, 4, 1), day("Tokyo"));
        plan.days.insert(date(2027, 4, 2), day("tokyo"));
        plan.transport.push(Leg {
            date: date(2027, 4, 3),
            from: "Tokyo Station".into(),
            to: "Kyoto".into(),
            ..Leg::default()
        });
        plan.hotels.push(Hotel {
            city: "Osaka".into(),
            check_in: date(2027, 4, 4),
            check_out: date(2027, 4, 6),
            ..Hotel::default()
        });
        let seen: Vec<_> = plan
            .stops()
            .into_iter()
            .map(|s| (s.name, s.arrive.unwrap().day(), s.leave.unwrap().day()))
            .collect();
        let expect = [("Tokyo", 1, 3), ("Kyoto", 3, 4), ("Osaka", 4, 5)];
        assert_eq!(seen, expect.map(|(n, a, l)| (n.to_string(), a, l)));
        plan.route = vec![Stop { name: "Nara".into(), ..Stop::default() }];
        assert_eq!(plan.stops(), plan.route);
    }

    #[test]
    fn day_trips_start_at_the_hotel_and_move_with_the_day() {
        let mut plan = Plan::default();
        plan.hotels.push(Hotel {
            city: "Kyoto".into(),
            check_in: date(2027, 4, 2),
            check_out: date(2027, 4, 5),
            ..Hotel::default()
        });
        plan.days.insert(date(2027, 4, 3), Day { daytrips: vec!["Nara".into()], ..Day::default() });
        let trip = &plan.daytrips()[0];
        assert_eq!((trip.base.as_deref(), trip.to.as_str()), (Some("Kyoto"), "Nara"));
        plan.swap_days(date(2027, 4, 3), date(2027, 4, 4));
        assert_eq!(plan.daytrips()[0].date, date(2027, 4, 4));
    }

    #[test]
    fn routes_saved_as_plain_names_still_load() {
        let plan: Plan = serde_json::from_str(
            r#"{"route":["Tokyo",{"name":"Kyoto","arrive":"2027-04-10","leave":null}]}"#,
        )
        .unwrap();
        assert_eq!(plan.route[0].name, "Tokyo");
        assert_eq!(plan.route[1].arrive, Some(date(2027, 4, 10)));
    }

    #[test]
    fn prices_per_person_count_for_every_traveller() {
        let mut trip = Trip { travellers: 3, ..Trip::default() };
        let price = Money { amount: 100.0, yen: false };
        trip.plan.flights.push(Flight { price: price.clone(), per_person: true, ..Flight::default() });
        trip.plan.hotels.push(Hotel { price, ..Hotel::default() });
        let totals = trip.totals();
        assert_eq!((totals.flights, totals.hotels), (300.0, 100.0));
    }

    #[test]
    fn empty_days_take_their_place_from_the_route() {
        let stop = |name: &str, a, l| Stop {
            name: name.into(),
            arrive: Some(date(2027, 4, a)),
            leave: Some(date(2027, 4, l)),
            uid: 0,
        };
        let mut plan = Plan::default();
        plan.route = vec![stop("Tokyo", 1, 4), stop("Kyoto", 4, 7)];
        let on = |plan: &Plan, d| plan.location_on(date(2027, 4, d));
        assert_eq!(on(&plan, 2).as_deref(), Some("Tokyo"));
        assert_eq!(on(&plan, 4).as_deref(), Some("Kyoto"));
        assert_eq!(on(&plan, 9), None);
        // Only the route map says where you are.
        plan.days.insert(date(2027, 4, 2), Day { city: "Hakone".into(), ..Day::default() });
        assert_eq!(on(&plan, 2).as_deref(), Some("Tokyo"));
        assert_eq!(plan.place_on(date(2027, 4, 9)), "Unknown");
        assert_eq!(plan.place_on(date(2027, 4, 4)), "Tokyo → Kyoto");
    }

    #[test]
    fn days_are_classified_for_colouring() {
        let stop = |name: &str, a, l| Stop {
            name: name.into(),
            arrive: Some(date(2027, 4, a)),
            leave: Some(date(2027, 4, l)),
            uid: 0,
        };
        let mut plan = Plan::default();
        plan.route = vec![stop("Tokyo", 1, 4), stop("Kyoto", 4, 7)];
        plan.days.insert(date(2027, 4, 5), Day { daytrips: vec!["Nara".into()], ..Day::default() });
        let kind = |d| plan.day_kind(date(2027, 4, d));
        assert_eq!(kind(1), Some(DayKind::City));
        assert_eq!(kind(4), Some(DayKind::Moving));
        assert_eq!(kind(5), Some(DayKind::DayTrip));
        assert_eq!(kind(9), None);
    }

    #[test]
    fn day_trips_appear_in_the_day_label() {
        let mut plan = Plan::default();
        let d = date(2027, 4, 3);
        plan.days.insert(d, Day { daytrips: vec!["Nara".into()], ..Day::default() });
        assert_eq!(plan.day_label(d), "Unknown · day trip to Nara");
        plan.route = vec![Stop { name: "Kyoto".into(), arrive: Some(d), leave: Some(d), uid: 0 }];
        assert_eq!(plan.day_label(d), "Kyoto · day trip to Nara");
    }

    #[test]
    fn a_day_marked_as_travel_is_one() {
        let mut plan = Plan::default();
        let d = date(2027, 4, 3);
        assert_eq!(plan.day_kind(d), None);
        let day = Day { travel: true, daytrips: vec!["Nara".into()], ..Day::default() };
        assert!(!Day { travel: true, ..Day::default() }.is_empty());
        plan.days.insert(d, day);
        assert_eq!(plan.day_kind(d), Some(DayKind::Moving));
    }

    fn stop(name: &str, a: i8, l: i8) -> Stop {
        Stop {
            name: name.into(),
            arrive: Some(date(2027, 4, a)),
            leave: Some(date(2027, 4, l)),
            uid: 0,
        }
    }

    #[test]
    fn editing_the_route_changes_the_itinerary() {
        let mut plan = Plan::default();
        plan.route = vec![stop("Tokyo", 9, 11), stop("Kyoto", 11, 16)];
        let on = |plan: &Plan, d| plan.location_on(date(2027, 4, d)).unwrap_or_default();
        plan.days.insert(date(2027, 4, 12), Day { city: "Kyoto".into(), ..Day::default() });
        plan.days.insert(date(2027, 4, 14), Day { city: "Uji walk".into(), ..Day::default() });

        // Staying longer in Tokyo pushes Kyoto back.
        let mut route = plan.route.clone();
        route[0].leave = Some(date(2027, 4, 13));
        let before = plan.route[0].clone();
        join_neighbours(&mut route, 0, &before);
        plan.set_route(route);
        assert_eq!(on(&plan, 12), "Tokyo");
        assert_eq!(on(&plan, 14), "Kyoto");
        assert_eq!(plan.days[&date(2027, 4, 14)].city, "Uji walk");

        // Reordering swaps the dates too.
        let mut route = plan.route.clone();
        swap_with_next(&mut route, 0);
        assert_eq!(route, [stop("Kyoto", 9, 12), stop("Tokyo", 12, 16)]);

        add_stop(&mut route, "Nara", date(2027, 4, 8));
        assert_eq!(route[1..], [stop("Tokyo", 12, 15), stop("Nara", 15, 16)]);
        remove_stop(&mut route, 1);
        assert_eq!(route, [stop("Kyoto", 9, 15), stop("Nara", 15, 16)]);
    }

    #[test]
    fn moving_the_first_day_takes_the_plan_along() {
        let mut plan = Plan { start: date(2027, 4, 8), end: date(2027, 4, 24), ..Plan::default() };
        plan.route = vec![stop("Tokyo", 9, 11)];
        plan.days.insert(date(2027, 4, 9), Day { city: "Tokyo".into(), ..Day::default() });
        plan.flights.push(Flight { depart_date: date(2027, 4, 8), booked: true, ..Flight::default() });
        plan.move_start(date(2027, 4, 10));
        assert_eq!(plan.end, date(2027, 4, 26));
        assert_eq!(plan.route, [stop("Tokyo", 11, 13)]);
        assert!(plan.days.contains_key(&date(2027, 4, 11)));
        assert_eq!(plan.flights[0].depart_date, date(2027, 4, 8));
    }

    #[test]
    fn a_return_ticket_moves_with_both_ends_of_the_trip() {
        let mut plan = Plan { start: date(2027, 4, 8), end: date(2027, 4, 24), ..Plan::default() };
        plan.flights.push(Flight {
            depart_date: date(2027, 4, 8),
            arrive_date: date(2027, 4, 9),
            round_trip: true,
            return_date: date(2027, 4, 24),
            return_arrive_date: date(2027, 4, 24),
            ..Flight::default()
        });
        let moved = plan.moved_to(date(2027, 5, 17), date(2027, 5, 31));
        assert_eq!(moved.flights[0].depart_date, date(2027, 5, 17));
        assert_eq!(moved.flights[0].return_date, date(2027, 5, 31));
    }
}

#[cfg(test)]
mod wish_tests {
    use super::*;

    #[test]
    fn things_to_do_are_planned_moved_and_taken_off() {
        let mut trip = Trip::default();
        trip.wishes.push(Wish { title: "Fushimi Inari".into(), ..Wish::default() });
        trip.assign_ids();
        let wish = trip.wishes[0].uid;
        let (first, second) = (date(2027, 4, 2), date(2027, 4, 3));

        trip.schedule(wish, first);
        assert_eq!(trip.plan.days[&first].activities[0].what, "Fushimi Inari");
        trip.plan.days.get_mut(&first).unwrap().activities[0].booked = true;

        trip.plan.move_activity(first, 0, second);
        assert!(!trip.plan.days.contains_key(&first));
        assert!(trip.plan.days[&second].activities[0].booked);
        assert_eq!(trip.plan.times_planned(wish), 1);

        trip.rename_wish(wish, "Fushimi Inari", "Fushimi Inari shrine");
        assert_eq!(trip.plan.days[&second].activities[0].what, "Fushimi Inari shrine");

        trip.plan.remove_activity(second, 0);
        assert_eq!(trip.plan.times_planned(wish), 0);
        trip.schedule(12345, first); // Gone already: nothing happens.
        assert!(trip.plan.days.is_empty());
    }
}
