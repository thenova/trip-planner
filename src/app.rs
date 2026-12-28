//! The window: navigation and every tab.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, TextEdit, Ui};
use egui_extras::DatePickerButton;
use jiff::ToSpan;
use jiff::civil::Date;

#[cfg(target_os = "android")]
use crate::android;
use crate::{export, ideas, links, lock, model, onenote, planner, report, route, savefile, shots, staticmap, theme, undo};

mod syncing;
use model::{DayKind, Activity, Due, Expense, Flight, Hotel, Leg, MAX_TRIP_DAYS, Mode, Money, Plan, Todo, Trip, short_date};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Overview,
    Proposals,
    Flights,
    Hotels,
    Transport,
    Wishes,
    Schedule,
    Days,
    Route,
    Ideas,
    Checklist,
    Packing,
    Budget,
    Export,
    Settings,
}

/// The sidebar, in groups.
const NAV: [(&str, &[(Tab, &str)]); 5] = [
    ("PLAN", &[(Tab::Overview, "Overview"), (Tab::Proposals, "Proposals")]),
    (
        "BOOKINGS",
        &[(Tab::Flights, "Flights"), (Tab::Hotels, "Hotels"), (Tab::Transport, "Transport")],
    ),
    (
        "ITINERARY",
        &[
            (Tab::Days, "Day planner"),
            (Tab::Route, "Route map"),
            (Tab::Wishes, "Activities"),
            (Tab::Schedule, "Schedule"),
            (Tab::Ideas, "Ideas"),
        ],
    ),
    (
        "PREPARE",
        &[(Tab::Checklist, "Checklist"), (Tab::Packing, "Packing list"), (Tab::Budget, "Budget")],
    ),
    ("SHARE", &[(Tab::Export, "Export")]),
];

impl Tab {
    fn name(self) -> &'static str {
        // Sits on its own at the bottom of the sidebar.
        if self == Tab::Settings {
            return "Settings";
        }
        NAV.iter()
            .flat_map(|(_, items)| items.iter())
            .find(|(tab, _)| *tab == self)
            .map_or("", |(_, name)| name)
    }
}

/// Result of a background OneNote call.
enum Reply {
    Sections(Result<Vec<onenote::Section>, String>),
    PageCreated(Result<String, String>),
    /// The saved web page (if that was the job) and what to tell the user.
    Exported(Option<PathBuf>, String),
}

pub struct App {
    /// Phone layout: the drawer, the calendar overlay, and whether a day or
    /// the list of stops is showing.
    menu: bool,
    calendar: bool,
    day_open: bool,
    stops_open: bool,
    /// A save file picked on Android, waiting for "yes, replace my plan".
    replacing: Option<PathBuf>,
    trip: Trip,
    saved: Trip,
    path: PathBuf,
    can_save: bool,
    last_save: Instant,
    tab: Tab,
    day: Option<Date>,
    sections: Vec<onenote::Section>,
    pending: Option<Receiver<Reply>>,
    status: String,
    /// Dates typed in for the next proposal.
    new_start: Date,
    new_end: Date,
    /// Proposal waiting for a second click on "Delete".
    confirm_delete: Option<Option<usize>>,
    gallery: shots::Gallery,
    ideas: ideas::IdeasView,
    planner: planner::Planner,
    /// For the next web page. Kept only while the app runs, never saved.
    page_password: String,
    show_password: bool,
    /// The web page saved in this session.
    exported: Option<PathBuf>,
    route: route::RouteView,
    sync: syncing::Syncing,
    history: undo::History,
    /// The plan as it was when the current click or key press came in.
    before: Option<Trip>,
    /// Until when the "Removed …" bar stays up.
    offer_undo: Option<Instant>,
}

impl App {
    pub fn new() -> Self {
        let path = model::data_path();
        let (trip, message, can_save) = model::load(&path);
        App {
            menu: false,
            calendar: false,
            day_open: false,
            stops_open: false,
            replacing: None,
            gallery: shots::Gallery::new(shots::folder(&path)),
            ideas: ideas::IdeasView::default(),
            planner: planner::Planner::default(),
            page_password: String::new(),
            show_password: false,
            exported: None,
            route: route::RouteView::new(path.with_file_name("map-cache")),
            sync: syncing::Syncing::new(&path),
            history: undo::History::default(),
            before: None,
            offer_undo: None,
            saved: trip.clone(),
            trip,
            path,
            can_save,
            last_save: Instant::now(),
            tab: Tab::Overview,
            day: None,
            sections: Vec::new(),
            pending: None,
            status: message.unwrap_or_default(),
            new_start: jiff::civil::date(2027, 4, 8),
            new_end: jiff::civil::date(2027, 4, 24),
            confirm_delete: None,
        }
    }

    fn save_if_changed(&mut self) {
        if !self.can_save || self.trip == self.saved {
            return;
        }
        self.trip.assign_ids();
        self.sync.edited();
        match model::save(&self.path, &self.trip) {
            Ok(()) => self.saved = self.trip.clone(),
            Err(e) => self.status = format!("Saving failed: {e}"),
        }
        self.last_save = Instant::now();
    }

    fn background(&mut self, ctx: &egui::Context, job: impl FnOnce() -> Reply + Send + 'static) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
        self.pending = Some(rx);
    }

    fn poll(&mut self) {
        let Some(reply) = self.pending.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return;
        };
        self.pending = None;
        match reply {
            Reply::Sections(Ok(sections)) => {
                self.status = if sections.is_empty() {
                    "OneNote has no open, writable sections.".into()
                } else {
                    "Pick a section, then create the page.".into()
                };
                self.sections = sections;
            }
            Reply::PageCreated(Ok(_)) => self.status = "Page created in OneNote.".into(),
            Reply::Sections(Err(e)) | Reply::PageCreated(Err(e)) => self.status = e,
            Reply::Exported(file, message) => {
                self.status = message;
                if file.is_some() {
                    self.exported = file;
                }
            }
        }
    }

    fn overview(&mut self, ui: &mut Ui) {
        let today = jiff::ZonedDateTime::now().date();
        let days_left = today
            .until((jiff::Unit::Day, self.trip.plan.start))
            .map(|s| s.get_days())
            .unwrap_or(0);
        let totals = self.trip.totals();
        let cur = self.trip.home_currency.clone();
        let money = |v: f64| format!("{v:.0} {cur}");
        let last = if self.trip.budget > 0.0 {
            (money(self.trip.budget - totals.total()), "Budget left")
        } else {
            (money(totals.total() / f64::from(self.trip.travellers.max(1))), "Per traveller")
        };
        theme::stats(
            ui,
            &[
                (days_left.max(0).to_string(), "Days to go"),
                (self.trip.plan.nights().to_string(), "Nights"),
                (money(totals.total()), "Estimated total"),
                last,
            ],
        );

        let trip = &mut self.trip;
        theme::card(ui, |ui| {
            ui.label(theme::title("Trip details"));
            theme::row(ui, |ui| {
                theme::labeled(ui, "Trip name", |ui| {
                    ui.add(TextEdit::singleline(&mut trip.name).desired_width(240.0));
                });
                let (mut start, mut end) = (trip.plan.start, trip.plan.end);
                theme::labeled(ui, "First day", |ui| date_button(ui, "start", &mut start));
                theme::labeled(ui, "Last day", |ui| date_button(ui, "end", &mut end));
                if (start, end) != (trip.plan.start, trip.plan.end) {
                    trip.plan.set_dates(start, end);
                    self.day = None;
                }
                theme::labeled(ui, "Travellers", |ui| {
                    ui.add(egui::DragValue::new(&mut trip.travellers).range(1..=20));
                });
            });
        });

        theme::card(ui, |ui| {
            ui.label(theme::title("Still to sort out"));
            let warnings = trip.plan.warnings();
            if warnings.is_empty() {
                ui.colored_label(theme::GOOD, "✔ Nothing stands out.");
            }
            for w in warnings {
                ui.colored_label(theme::WARN, format!("⚠ {w}"));
            }
        });

        theme::card(ui, |ui| {
            ui.label(theme::title("Coming up"));
            let reminders = trip.plan.reminders(today);
            if reminders.is_empty() {
                ui.weak("Set \"Book from\" or \"Cancel free until\" on a booking to see it here.");
            }
            for r in reminders {
                let days = (r.date - today).get_days();
                let (when, color) = match days {
                    ..0 => ("now".to_string(), theme::WARN),
                    0 => ("today".to_string(), theme::WARN),
                    1 => ("tomorrow".to_string(), theme::WARN),
                    2..=14 => (format!("in {days} days"), theme::WARN),
                    _ => (format!("in {days} days"), ui.visuals().weak_text_color()),
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(r.date.strftime("%-d %b %Y").to_string()).strong());
                    ui.label(r.text());
                    ui.label(RichText::new(when).color(color));
                });
            }
        });

        theme::card(ui, |ui| {
            ui.label(theme::title("Notes"));
            ui.add(TextEdit::multiline(&mut trip.plan.notes).desired_width(f32::INFINITY).desired_rows(5));
        });
    }

    /// The itinerary at a glance, beside every tab. A click opens that day.
    fn mini_calendar(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.label(theme::title("Calendar"));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for kind in DayKind::ALL {
                ui.label(RichText::new("■").size(10.0).color(kind_color(kind)));
                ui.label(RichText::new(kind.name()).size(10.0));
            }
        });
        let mut open = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.spacing_mut().button_padding = egui::vec2(6.0, 1.0);
                ui.spacing_mut().interact_size.y = 20.0;
                let plan = &self.trip.plan;
                for d in plan.planner_dates() {
                    let place = plan.place_on(d);
                    let text = RichText::new(format!("{}  {place}", d.strftime("%a %-d %b"))).size(11.5);
                    let chosen = self.tab == Tab::Days && self.day == Some(d);
                    let button = match plan.day_kind(d).map(kind_color) {
                        Some(color) => egui::Button::new(text)
                            .fill(color.gamma_multiply(if chosen { 0.7 } else { 0.28 }))
                            .stroke(egui::Stroke::new(1.0, color)),
                        None => egui::Button::selectable(chosen, text),
                    };
                    let full = plan.day_label(d);
                    if ui.add(button.truncate()).on_hover_text(full).clicked() {
                        open = Some(d);
                    }
                }
            });
        });
        if let Some(d) = open {
            self.day = Some(d);
            self.tab = Tab::Days;
            self.day_open = true;
            self.calendar = false;
        }
    }

    fn open_proposal(&mut self, i: usize) {
        self.trip.open_proposal(i);
        self.day = None;
        self.confirm_delete = None;
    }

    /// Shown on every tab, so it is always clear which proposal is being edited.
    fn proposal_picker(&mut self, ui: &mut Ui) {
        let mut open = None;
        egui::ComboBox::from_id_salt("proposal")
            .width(300.0f32.min(ui.available_width() - 90.0))
            .selected_text(self.trip.plan.title())
            .show_ui(ui, |ui| {
                for (other, plan) in self.trip.proposals() {
                    if ui.selectable_label(other.is_none(), plan.title()).clicked() {
                        open = other;
                    }
                }
            });
        ui.label(RichText::new("Proposal").weak());
        if let Some(i) = open {
            self.open_proposal(i);
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        // White on navy in both themes.
        let visuals = ui.visuals_mut();
        let white = Color32::from_rgb(232, 235, 245);
        for state in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
        ] {
            state.fg_stroke.color = white;
            state.bg_stroke = egui::Stroke::NONE;
            state.weak_bg_fill = Color32::from_white_alpha(22);
        }
        visuals.selection.bg_fill = theme::ACCENT;
        visuals.selection.stroke.color = Color32::WHITE;

        ui.add_space(8.0);
        ui.label(RichText::new("Trip Planner").size(20.0).strong().color(Color32::WHITE));
        ui.add_space(8.0);
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (group, items) in NAV {
                ui.add_space(10.0);
                ui.label(RichText::new(group).size(11.0).color(Color32::from_white_alpha(120)));
                for &(tab, name) in items {
                    let button = egui::Button::selectable(self.tab == tab, name)
                        .frame_when_inactive(false)
                        .min_size(egui::vec2(0.0, 30.0));
                    if ui.add(button).clicked() {
                        self.tab = tab;
                    }
                }
            }
        });
        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.add_space(8.0);
            let button = egui::Button::selectable(self.tab == Tab::Settings, Tab::Settings.name())
                .frame_when_inactive(false)
                .min_size(egui::vec2(ui.available_width(), 30.0));
            if ui.add(button).clicked() {
                self.tab = Tab::Settings;
            }
        });
    }

    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.heading(RichText::new(self.tab.name()).strong());
                let plan = &self.trip.plan;
                ui.label(
                    RichText::new(format!("{} · {} · {} nights", self.trip.name, plan.range(), plan.nights()))
                        .weak(),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.proposal_picker(ui);
            });
        });
    }

    fn proposals(&mut self, ui: &mut Ui) {
        let cur = self.trip.home_currency.clone();
        let only_one = self.trip.others.is_empty();
        let mut open = None;
        let mut delete = None;
        let mut confirm = self.confirm_delete;
        let mut redate = None;
        theme::card(ui, |ui| egui::ScrollArea::horizontal().show(ui, |ui| { egui::Grid::new("proposals").striped(true).spacing([14.0, 10.0]).show(ui, |ui| {
            for head in ["Proposal", "First day", "Last day", "Nights", "Flights", "Hotels", "Transport", "Total", "To sort out", "", ""] {
                ui.label(RichText::new(head).strong());
            }
            ui.end_row();
            for (other, plan) in self.trip.proposals() {
                let t = self.trip.totals_of(plan);
                let name = plan.label.trim();
                let title = RichText::new(if name.is_empty() { "(unnamed)" } else { name });
                ui.label(if other.is_none() { title.strong() } else { title });
                let (mut start, mut end) = (plan.start, plan.end);
                ui.add(
                    DatePickerButton::new(&mut start)
                        .id_salt(&format!("from{other:?}"))
                        .format("%-d %b %y")
                        .show_icon(false)
                        .start_end_years(2026..=2030),
                );
                ui.add(
                    DatePickerButton::new(&mut end)
                        .id_salt(&format!("to{other:?}"))
                        .format("%-d %b %y")
                        .show_icon(false)
                        .start_end_years(2026..=2030),
                );
                if (start, end) != (plan.start, plan.end) {
                    redate = Some((other, start, end));
                }
                ui.label(plan.nights().to_string());
                for value in [t.flights, t.hotels, t.transport, t.total()] {
                    ui.label(format!("{value:.0} {cur}"));
                }
                let warnings = plan.warnings();
                ui.label(warnings.len().to_string())
                    .on_hover_text(warnings.join("\n"));
                match other {
                    Some(i) => {
                        if ui.button("Open").clicked() {
                            open = Some(i);
                        }
                    }
                    None => {
                        ui.weak("editing");
                    }
                }
                let asked = confirm == Some(other);
                let text = if asked { "Really delete?" } else { "Delete" };
                if ui.add_enabled(!only_one, egui::Button::new(text)).clicked() {
                    if asked {
                        delete = Some(other);
                    } else {
                        confirm = Some(other);
                    }
                }
                ui.end_row();
            }
        }); }));
        self.confirm_delete = confirm;
        if let Some((other, start, end)) = redate {
            match other {
                Some(i) => self.trip.others[i].set_dates(start, end),
                None => self.trip.plan.set_dates(start, end),
            }
            self.day = None;
        }

        if let Some(i) = open {
            self.open_proposal(i);
        }
        if let Some(target) = delete {
            match target {
                Some(i) => {
                    self.trip.others.remove(i);
                }
                // Deleting the one being edited: move to another one first.
                None => {
                    if let Some(next) = self.trip.others.pop() {
                        self.trip.plan = next;
                    }
                }
            }
            self.day = None;
            self.confirm_delete = None;
        }

        theme::card(ui, |ui| {
            theme::labeled(ui, "Name of the proposal you are editing (optional)", |ui| {
                ui.add(TextEdit::singleline(&mut self.trip.plan.label).hint_text("e.g. Cherry blossom").desired_width(320.0));
            });
        });

        let mut new_plan = None;
        theme::card(ui, |ui| {
            ui.label(theme::title("New proposal"));
            theme::row(ui, |ui| {
                theme::labeled(ui, "From", |ui| date_button(ui, "new_start", &mut self.new_start));
                theme::labeled(ui, "To", |ui| date_button(ui, "new_end", &mut self.new_end));
            });
            let latest = self
                .new_start
                .checked_add((MAX_TRIP_DAYS - 1).days())
                .unwrap_or(self.new_start);
            self.new_end = self.new_end.clamp(self.new_start, latest);
            theme::row(ui, |ui| {
                if ui.add(theme::primary("+  Add empty proposal")).clicked() {
                    new_plan = Some(Plan {
                        start: self.new_start,
                        end: self.new_end,
                        ..Plan::default()
                    });
                }
                if ui.button("⧉ Copy current plan to these dates").clicked() {
                    new_plan = Some(self.trip.plan.moved_to(self.new_start, self.new_end));
                }
            });
            ui.label(RichText::new("A copy keeps prices as estimates and clears booking references and \"Booked\" ticks.").small().weak());
        });
        if let Some(plan) = new_plan {
            self.trip.add_proposal(plan);
            self.day = None;
            self.confirm_delete = None;
        }
    }

    fn flights(&mut self, ui: &mut Ui) {
        let rates = self.trip.rates();
        let trip = &mut self.trip;
        let mut remove = None;
        let last_day = trip.plan.end;
        if trip.plan.flights.is_empty() {
            theme::empty(ui, "No flights yet", "Add the ones you are considering, with a screenshot of the price.");
        }
        for (i, f) in trip.plan.flights.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                theme::card(ui, |ui| {
                    let mut heading = route(&f.from, &f.to, "New flight");
                    if f.round_trip {
                        heading = heading.replace('→', "⇄");
                    }
                    if entry_header(ui, &heading, &mut f.booked) {
                        remove = Some(i);
                    }
                    theme::row(ui, |ui| {
                        field(ui, "From", &mut f.from, 130.0);
                        field(ui, "To", &mut f.to, 130.0);
                        field(ui, "Airline", &mut f.airline, 140.0);
                        field(ui, "Flight no.", &mut f.number, 80.0);
                        field(ui, "Booking ref", &mut f.booking_ref, 100.0);
                    });
                    theme::row(ui, |ui| {
                        theme::labeled(ui, "Departs", |ui| {
                            date_button(ui, "dep", &mut f.depart_date);
                            time_field(ui, &mut f.depart_time);
                        });
                        theme::labeled(ui, "Arrives", |ui| {
                            date_button(ui, "arr", &mut f.arrive_date);
                            time_field(ui, &mut f.arrive_time);
                        });
                        theme::labeled(ui, "Price", |ui| {
                            money_field(ui, &mut f.price, &trip.home_currency);
                            ui.checkbox(&mut f.per_person, "Per person");
                        });
                    });
                    let ticked = ui
                        .checkbox(&mut f.round_trip, "Return trip (the price includes the flight back)")
                        .changed();
                    if ticked && f.round_trip && f.return_date < f.arrive_date {
                        f.return_date = last_day.max(f.arrive_date);
                        f.return_arrive_date = f.return_date;
                    }
                    if f.round_trip {
                        theme::row(ui, |ui| {
                            theme::labeled(ui, &format!("Back: {} → {}, departs", f.to, f.from), |ui| {
                                date_button(ui, "back_dep", &mut f.return_date);
                                time_field(ui, &mut f.return_time);
                            });
                            theme::labeled(ui, "Arrives", |ui| {
                                date_button(ui, "back_arr", &mut f.return_arrive_date);
                                time_field(ui, &mut f.return_arrive_time);
                            });
                            field(ui, "Flight no.", &mut f.return_number, 80.0);
                        });
                    }
                    due_fields(ui, &mut f.due);
                    price_summary(ui, f.price.clone(), f.per_person, &rates);
                    self.gallery.attachments(ui, &mut f.attachments);
                    self.gallery.strip(ui, &mut f.screenshots);
                });
            });
        }
        if let Some(i) = remove {
            trip.plan.flights.remove(i);
        }
        if ui.add(theme::primary("+  Add flight")).clicked() {
            // The second flight is usually the way home.
            let day = if trip.plan.flights.is_empty() { trip.plan.start } else { trip.plan.end };
            let (from, to) = trip
                .plan.flights
                .last()
                .map(|f| (f.to.clone(), f.from.clone()))
                .unwrap_or_default();
            trip.plan.flights.push(Flight {
                from,
                to,
                depart_date: day,
                arrive_date: day,
                ..Flight::default()
            });
        }
        ui.label(RichText::new("Times are local times at each airport.").small().weak());
    }

    fn hotels(&mut self, ui: &mut Ui) {
        let rates = self.trip.rates();
        let trip = &mut self.trip;
        let mut remove = None;
        if trip.plan.hotels.is_empty() {
            theme::empty(ui, "No hotels yet", "Add a stay to see which nights are still open.");
        }
        for (i, h) in trip.plan.hotels.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                theme::card(ui, |ui| {
                    let nights = (h.check_out - h.check_in).get_days().max(0);
                    let name = if h.name.is_empty() { "New hotel" } else { &h.name };
                    let heading = format!("{name}  ·  {nights} night(s)");
                    if entry_header(ui, &heading, &mut h.booked) {
                        remove = Some(i);
                    }
                    theme::row(ui, |ui| {
                        field(ui, "Hotel", &mut h.name, 220.0);
                        field(ui, "City", &mut h.city, 130.0);
                        field(ui, "Address", &mut h.address, 300.0);
                    });
                    theme::row(ui, |ui| {
                        theme::labeled(ui, "Check-in", |ui| date_button(ui, "in", &mut h.check_in));
                        theme::labeled(ui, "Check-out", |ui| date_button(ui, "out", &mut h.check_out));
                        field(ui, "Booking ref", &mut h.booking_ref, 130.0);
                        theme::labeled(ui, "Price for the stay", |ui| {
                            money_field(ui, &mut h.price, &trip.home_currency);
                            ui.checkbox(&mut h.per_person, "Per person");
                        });
                    });
                    ui.add(TextEdit::singleline(&mut h.notes).hint_text("Notes").desired_width(f32::INFINITY));
                    due_fields(ui, &mut h.due);
                    price_summary(ui, h.price.clone(), h.per_person, &rates);
                    let known = !h.name.is_empty() || !h.address.is_empty();
                    if ui.add_enabled(known, egui::Button::new("Open in Google Maps")).clicked() {
                        let query = if h.address.trim().is_empty() {
                            links::query(&[&h.name, &h.city, "Japan"])
                        } else {
                            h.address.clone()
                        };
                        links::open(ui, &links::place(&query));
                    }
                    self.gallery.attachments(ui, &mut h.attachments);
                    self.gallery.strip(ui, &mut h.screenshots);
                });
            });
        }
        if let Some(i) = remove {
            trip.plan.hotels.remove(i);
        }
        if ui.add(theme::primary("+  Add hotel")).clicked() {
            // Continue where the previous stay ends.
            let check_in = trip.plan.hotels.iter().map(|h| h.check_out).max().unwrap_or(trip.plan.start);
            trip.plan.hotels.push(Hotel {
                check_in,
                check_out: check_in.tomorrow().unwrap_or(check_in),
                ..Hotel::default()
            });
        }
    }

    fn transport(&mut self, ui: &mut Ui) {
        let trip = &mut self.trip;
        let mut remove = None;
        if trip.plan.transport.is_empty() {
            theme::empty(ui, "No transport yet", "Trains, buses, taxis, ferries or a rental car.");
        }
        // By date and time, but not while something is being typed or picked,
        // so the entry does not move away from under you.
        if !ui.ctx().egui_wants_keyboard_input() && !egui::Popup::is_any_open(ui.ctx()) {
            sort_legs(&mut trip.plan.transport);
        }
        for (i, l) in trip.plan.transport.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                theme::card(ui, |ui| {
                    let heading = format!("{}  ·  {}", l.mode.name(), route(&l.from, &l.to, "New journey"));
                    if entry_header(ui, &heading, &mut l.booked) {
                        remove = Some(i);
                    }
                    theme::row(ui, |ui| {
                        theme::labeled(ui, "Type", |ui| {
                            egui::ComboBox::from_id_salt("mode")
                                .width(100.0)
                                .selected_text(l.mode.name())
                                .show_ui(ui, |ui| {
                                    for mode in Mode::ALL {
                                        ui.selectable_value(&mut l.mode, mode, mode.name());
                                    }
                                });
                        });
                        theme::labeled(ui, "When", |ui| {
                            date_button(ui, "date", &mut l.date);
                            time_field(ui, &mut l.time);
                        });
                        field(ui, "From", &mut l.from, 160.0);
                        field(ui, "To", &mut l.to, 160.0);
                    });
                    theme::row(ui, |ui| {
                        field(ui, "Details", &mut l.details, 330.0);
                        field(ui, "Booking ref", &mut l.booking_ref, 130.0);
                        theme::labeled(ui, "Total price", |ui| money_field(ui, &mut l.price, &trip.home_currency));
                    });
                    due_fields(ui, &mut l.due);
                    let known = !l.from.is_empty() && !l.to.is_empty();
                    if ui.add_enabled(known, egui::Button::new("Directions in Google Maps")).clicked() {
                        links::open(ui, &links::journey(&l.from, &l.to));
                    }
                    self.gallery.attachments(ui, &mut l.attachments);
                    self.gallery.strip(ui, &mut l.screenshots);
                });
            });
        }
        if let Some(i) = remove {
            trip.plan.transport.remove(i);
        }
        if ui.add(theme::primary("+  Add transport")).clicked() {
            // Carry on from where the previous journey ended.
            let previous = trip.plan.transport.last();
            let leg = Leg {
                date: previous.map_or(trip.plan.start, |l| l.date),
                from: previous.map(|l| l.to.clone()).unwrap_or_default(),
                ..Leg::default()
            };
            trip.plan.transport.push(leg);
        }
        ui.label(RichText::new("A rail pass belongs under \"Other costs\" on the Budget page; leave the price of covered trains at 0.").small().weak());
    }

    fn ideas_tab(&mut self, ui: &mut Ui) {
        #[cfg(target_os = "android")]
        {
            self.ideas.show(ui, &mut self.trip.ideas, &mut self.gallery);
            return;
        }
        #[allow(unreachable_code)]
        let ready = self.pending.is_none() && !self.trip.onenote_section.is_empty();
        let send = ui
            .add_enabled(ready, egui::Button::new("Send this page to OneNote"))
            .on_disabled_hover_text("First pick a section on the Export page")
            .clicked();
        if send && let Some(page) = self.ideas.current(&self.trip.ideas) {
            let xml = export::ideas_to_onenote_xml(page, self.gallery.dir());
            let section = self.trip.onenote_section.clone();
            self.status = "Creating the page…".into();
            self.background(ui.ctx(), move || {
                Reply::PageCreated(onenote::create_page(&section, &xml))
            });
        }
        self.ideas.show(ui, &mut self.trip.ideas, &mut self.gallery);
    }

    fn day_list(&mut self, ui: &mut Ui) {
        let dates = self.trip.plan.planner_dates();
        let selected = self.day.filter(|d| dates.contains(d)).or(dates.first().copied());
        self.day = selected;
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.horizontal_wrapped(|ui| {
            for kind in DayKind::ALL {
                ui.label(RichText::new("■").color(kind_color(kind)));
                ui.label(RichText::new(kind.name()).small());
            }
        });
        for d in dates {
            let day = self.trip.plan.days.get(&d);
            let mut text = short_date(d);
            text += &format!(" · {}", self.trip.plan.day_label(d));
            if let Some(n) = day.map(|x| x.activities.len()).filter(|n| *n > 0) {
                text += &format!(" ({n})");
            }
            if day.is_some_and(|x| x.travel) {
                text += " · TRAVEL";
            }
            if !self.trip.plan.in_trip(d) {
                text += " – outside trip";
            }
            let chosen = selected == Some(d);
            // The chosen day is filled solid, the others tinted.
            let button = match self.trip.plan.day_kind(d).map(kind_color) {
                Some(color) if chosen => egui::Button::new(RichText::new(text).color(Color32::WHITE))
                    .fill(color),
                Some(color) => egui::Button::new(text)
                    .fill(color.gamma_multiply(0.28))
                    .stroke(egui::Stroke::new(1.0, color)),
                None => egui::Button::selectable(chosen, text).frame_when_inactive(chosen),
            }
            .min_size(egui::vec2(ui.available_width(), 30.0));
            if ui.add(button).clicked() {
                self.day = Some(d);
                self.day_open = true;
            }
        }
    }

    fn day_editor(&mut self, ui: &mut Ui) {
        let Some(date) = self.day else { return };
        let dates = self.trip.plan.planner_dates();
        let index = dates.iter().position(|d| *d == date).unwrap_or(0);
        let hotel = self.trip.plan.hotel_on(date).map(|h| h.name.clone());
        let currency = self.trip.home_currency.clone();

        ui.label(RichText::new(date.strftime("%A %-d %B %Y").to_string()).size(20.0).strong());
        if let Some(name) = hotel {
            ui.label(RichText::new(format!("Sleeping at {name}")).weak());
        }

        // Swapping makes it easy to reshuffle the itinerary.
        let mut swap_with = None;
        ui.horizontal(|ui| {
            if ui.add_enabled(index > 0, egui::Button::new("⬆ Swap with previous day")).clicked() {
                swap_with = Some(dates[index - 1]);
            }
            let has_next = index + 1 < dates.len();
            if ui.add_enabled(has_next, egui::Button::new("⬇ Swap with next day")).clicked() {
                swap_with = Some(dates[index + 1]);
            }
        });
        if let Some(other) = swap_with {
            self.trip.plan.swap_days(date, other);
            self.day = Some(other);
            return;
        }

        let mut day = self.trip.plan.days.get(&date).cloned().unwrap_or_default();
        theme::card(ui, |ui| {
        let place = self.trip.plan.place_on(date);
        theme::labeled(ui, "City / area (set on the Route map)", |ui| {
            ui.label(RichText::new(place).size(17.0).strong());
        });
        if ui.button("Open route map").clicked() {
            self.tab = Tab::Route;
        }
        ui.checkbox(&mut day.travel, "Mark as TRAVEL day");
        for i in self.trip.plan.legs_on(date) {
            let l = &self.trip.plan.transport[i];
            ui.label(format!("{}  {}: {} → {}", l.time, l.mode.name(), l.from, l.to));
        }
        });

        if !day.daytrips.is_empty() {
            ui.label(format!("Day trip: {}  (edit on the Route map page)", day.daytrips.join(", ")));
        }
        theme::card(ui, |ui| {
        ui.label(theme::title("Activities"));
        let city = self.trip.plan.location_on(date).unwrap_or_default();
        let mut remove = None;
        for (i, a) in day.activities.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut a.done, "");
                    ui.add(TextEdit::singleline(&mut a.time).hint_text("hh:mm").desired_width(70.0));
                    ui.add(TextEdit::singleline(&mut a.what).hint_text("What").desired_width(240.0));
                    ui.add(TextEdit::singleline(&mut a.place).hint_text("Where").desired_width(150.0));
                    money_field(ui, &mut a.cost, &currency);
                    if ui.button("Maps").on_hover_text("Open in Google Maps").clicked() {
                        let spot = if a.place.trim().is_empty() { &a.what } else { &a.place };
                        links::open(ui, &links::place(&links::query(&[spot, &city, "Japan"])));
                    }
                    if ui.button(theme::BIN).on_hover_text("Remove activity").clicked() {
                        remove = Some(i);
                    }
                });
                // The notes written with the thing to do, and its pictures.
                if let Some(wish) = self.trip.wishes.iter().find(|w| w.uid == a.wish) {
                    if !wish.description.trim().is_empty() {
                        ui.label(RichText::new(wish.description.trim()).small().weak());
                    }
                    let mut pictures = wish.screenshots.clone();
                    if !pictures.is_empty() {
                        egui::CollapsingHeader::new(format!("Pictures ({})", pictures.len()))
                            .id_salt("pictures")
                            .show(ui, |ui| self.gallery.thumbnails(ui, &mut pictures));
                    }
                }
                let used = a.booked || a.due != Due::default() || !a.attachments.is_empty();
                let title = match a.attachments.len() {
                    0 => "Booking and tickets".to_string(),
                    n => format!("Booking and tickets ({n} attached)"),
                };
                egui::CollapsingHeader::new(title).id_salt("booking").default_open(used).show(ui, |ui| {
                    ui.checkbox(&mut a.booked, "Booked");
                    due_fields(ui, &mut a.due);
                    self.gallery.attachments(ui, &mut a.attachments);
                });
            });
        }
        if let Some(i) = remove {
            day.activities.remove(i);
        }
        ui.horizontal(|ui| {
            if ui.add(theme::primary("+  Add activity")).clicked() {
                day.activities.push(Activity {
                    cost: Money { amount: 0.0, yen: true },
                    ..Activity::default()
                });
            }
            if ui.button("Sort by time").clicked() {
                day.sort_by_time();
            }
        });
        });

        theme::card(ui, |ui| {
            ui.label(theme::title("Notes"));
            ui.add(TextEdit::multiline(&mut day.notes).hint_text("Reservations, ideas…").desired_width(f32::INFINITY).desired_rows(4));
        });

        if day.is_empty() {
            self.trip.plan.days.remove(&date);
        } else {
            self.trip.plan.days.insert(date, day);
        }
    }

    fn checklist(&mut self, ui: &mut Ui) {
        todo_list(ui, &mut self.trip.checklist, "done");
    }

    fn packing(&mut self, ui: &mut Ui) {
        todo_list(ui, &mut self.trip.packing, "packed");
        ui.horizontal_wrapped(|ui| {
            // For packing again on the way home.
            let any = self.trip.packing.iter().any(|t| t.done);
            if ui.add_enabled(any, egui::Button::new("Untick all")).clicked() {
                self.trip.packing.iter_mut().for_each(|t| t.done = false);
            }
        });
    }

    fn budget(&mut self, ui: &mut Ui) {
        let trip = &mut self.trip;
        let totals = trip.totals();
        let total = totals.total();
        let cur = trip.home_currency.clone();
        let money = |v: f64| format!("{v:.0} {cur}");
        let mut figures = vec![
            (money(total), "Estimated total"),
            (money(total / f64::from(trip.travellers.max(1))), "Per traveller"),
        ];
        if trip.budget > 0.0 {
            let left = trip.budget - total;
            let caption = if left >= 0.0 { "Budget left" } else { "Over budget" };
            figures.push((money(left.abs()), caption));
        }
        theme::stats(ui, &figures);

        theme::card(ui, |ui| {
            ui.label(theme::title("Breakdown"));
            let rows = [
                ("Flights", totals.flights),
                ("Hotels", totals.hotels),
                ("Transport", totals.transport),
                ("Activities", totals.activities),
                ("Other", totals.other),
            ];
            let largest = rows.iter().map(|r| r.1).fold(0.0, f64::max);
            egui::Grid::new("totals").num_columns(3).spacing([18.0, 8.0]).show(ui, |ui| {
                for (name, value) in rows {
                    ui.label(name);
                    let share = if largest > 0.0 { (value / largest) as f32 } else { 0.0 };
                    let (bar, _) = ui.allocate_exact_size(egui::vec2((ui.available_width() - 190.0).clamp(60.0, 420.0), 8.0), egui::Sense::hover());
                    ui.painter().rect_filled(bar, 4.0, ui.visuals().faint_bg_color);
                    let mut filled = bar;
                    filled.set_width(bar.width() * share);
                    ui.painter().rect_filled(filled, 4.0, theme::ACCENT);
                    ui.label(money(value));
                    ui.end_row();
                }
            });
        });

        theme::card(ui, |ui| {
            ui.label(theme::title("Settings"));
            theme::row(ui, |ui| {
                field(ui, "Home currency", &mut trip.home_currency, 90.0);
                theme::labeled(ui, &format!("Yen per 1 {cur}"), |ui| {
                    ui.add(egui::DragValue::new(&mut trip.yen_per_home).range(0.01..=100000.0).speed(0.5));
                });
                theme::labeled(ui, "Total budget", |ui| {
                    ui.add(egui::DragValue::new(&mut trip.budget).range(0.0..=1e9).speed(10.0));
                });
            });
            ui.label(RichText::new("The exchange rate is not fetched online: enter the current one.").small().weak());
        });

        theme::card(ui, |ui| {
            ui.label(theme::title("Other costs"));
            let mut remove = None;
            for (i, e) in trip.plan.expenses.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    theme::row(ui, |ui| {
                        ui.add(TextEdit::singleline(&mut e.what).hint_text("Rail pass, insurance, food…").desired_width(300.0));
                        money_field(ui, &mut e.price, &cur);
                        if ui.button(theme::BIN).on_hover_text("Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = remove {
                trip.plan.expenses.remove(i);
            }
            if ui.add(theme::primary("+  Add cost")).clicked() {
                trip.plan.expenses.push(Expense::default());
            }
        });
    }

    fn settings(&mut self, ui: &mut Ui) {
        theme::card(ui, |ui| {
            ui.label(theme::title("Appearance"));
            ui.horizontal(|ui| {
                for (value, name) in [(None, if cfg!(target_os = "android") { "Follow phone" } else { "Follow Windows" }), (Some(false), "Light"), (Some(true), "Dark")] {
                    ui.radio_value(&mut self.trip.dark, value, name);
                }
            });
        });
    }

    fn export_tab(&mut self, ui: &mut Ui) {
        #[cfg(target_os = "android")]
        {
            self.export_phone(ui);
            return;
        }
        #[allow(unreachable_code)]
        let busy = self.pending.is_some();

        theme::card(ui, |ui| {
            ui.label(theme::title("Create a page in OneNote"));
            ui.label(RichText::new("Needs the desktop OneNote app. Each export adds a new page; existing pages are not changed.").weak());
            if ui.add_enabled(!busy, egui::Button::new("Load my sections")).clicked() {
                self.status = "Asking OneNote…".into();
                self.background(ui.ctx(), || Reply::Sections(onenote::list_sections()));
            }
            if !self.sections.is_empty() {
                let chosen = self.sections.iter().find(|s| s.id == self.trip.onenote_section);
                let label = chosen.map_or("Choose a section", |s| s.path.as_str()).to_string();
                let found = chosen.is_some();
                egui::ComboBox::from_id_salt("section")
                    .width(400.0)
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for s in &self.sections {
                            ui.selectable_value(&mut self.trip.onenote_section, s.id.clone(), &s.path);
                        }
                    });
                if ui.add_enabled(!busy && found, theme::primary("Create page")).clicked() {
                    self.status = "Creating the page…".into();
                    let section = self.trip.onenote_section.clone();
                    let job = self.export_job();
                    self.background(ui.ctx(), move || {
                        let (map, _) = job.map();
                        let xml = export::to_onenote_xml(&job.trip, &job.shots, map.as_deref());
                        Reply::PageCreated(onenote::create_page(&section, &xml))
                    });
                }
            }
        });

        theme::card(ui, |ui| {
            ui.label(theme::title("Paste it yourself"));
            ui.label(RichText::new("Works with any OneNote version: copy, then press Ctrl+V on a OneNote page.").weak());
            if ui.add_enabled(!busy, egui::Button::new("Copy for OneNote")).clicked() {
                self.status = "Preparing…".into();
                let job = self.export_job();
                self.background(ui.ctx(), move || {
                    let (map, note) = job.map();
                    let html = export::to_html(&job.trip, &job.shots, map.as_deref());
                    let result = copy_html(html, export::title(&job.trip));
                    let message = match result {
                        Ok(()) => format!("Copied. Paste it into OneNote with Ctrl+V.{note}"),
                        Err(e) => format!("Could not copy: {e}"),
                    };
                    Reply::Exported(None, message)
                });
            }
        });

        theme::card(ui, |ui| {
            ui.label(theme::title("Web page"));
            ui.label(RichText::new("A designed travel plan with the route map, to read, share or print to PDF.").weak());
            self.password_row(ui);
            let (mut full, mut shared) = (false, false);
            ui.horizontal(|ui| {
                full = ui.add_enabled(!busy, egui::Button::new("Save as HTML file")).clicked();
                shared = ui.add_enabled(!busy, egui::Button::new("Save shareable version")).clicked();
            });
            ui.label(RichText::new(SHAREABLE).small().weak());
            let name = if shared { "trip-planning-shared.html" } else { "trip-planning.html" };
            if (full || shared)
                && let Some(file) = self.choose_page_file(name)
            {
                self.status = "Making the page and its map…".into();
                let job = self.export_job();
                let password = self.page_password.clone();
                self.background(ui.ctx(), move || {
                    let (map, note) = job.map();
                    let render = if shared { report::render_shared } else { report::render };
                    let html = render(&job.trip, &job.shots, map.as_deref());
                    let written = lock::protect(html, &password)
                        .and_then(|html| std::fs::write(&file, html).map_err(|e| e.to_string()));
                    match written {
                        Ok(()) => {
                            let message = match open_file(&file) {
                                Ok(()) => format!("Saved and opened in your browser.{note}"),
                                Err(e) => format!("Saved, but it could not be opened: {e}"),
                            };
                            Reply::Exported(Some(file), message)
                        }
                        Err(e) => Reply::Exported(None, format!("Could not save: {e}")),
                    }
                });
            }
            if let Some(file) = &self.exported {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Last export:");
                    if ui.link(file.display().to_string()).on_hover_text("Open it again").clicked()
                        && let Err(e) = open_file(file)
                    {
                        self.status = format!("Could not open it: {e}");
                    }
                });
            }
        });

        self.sync_card(ui);
        self.calendar_card(ui);

        theme::card(ui, |ui| {
            ui.label(theme::title("Save file"));
            ui.label(RichText::new("Everything in one file, pictures included: a backup, or a copy for another computer. Your work is still saved automatically.").weak());
            ui.horizontal(|ui| {
                if ui.add(theme::primary("Save to file…")).clicked() {
                    self.save_to_file();
                }
                if ui.button("Open save file…").clicked() {
                    self.open_save_file();
                }
            });
        });
    }

    /// Asks where the web page should go, starting in the folder used last time.
    /// `None` if the user cancels.
    #[cfg(not(target_os = "android"))]
    fn choose_page_file(&self, name: &str) -> Option<PathBuf> {
        let remembered = self.path.with_file_name("export-folder.txt");
        let last = std::fs::read_to_string(&remembered).ok().map(PathBuf::from).filter(|p| p.is_dir());
        let mut dialog = rfd::FileDialog::new().add_filter("Web page", &["html"]).set_file_name(name);
        if let Some(folder) = last.as_deref().or(self.path.parent()) {
            dialog = dialog.set_directory(folder);
        }
        let file = dialog.save_file()?;
        if let Some(folder) = file.parent().and_then(|p| p.to_str()) {
            // Only a convenience, so a failure is not worth a message.
            let _ = std::fs::write(remembered, folder);
        }
        Some(file)
    }

    /// Never reached: the phone shows the page and saves or shares it from there.
    #[cfg(target_os = "android")]
    fn choose_page_file(&self, _name: &str) -> Option<PathBuf> {
        None
    }

    fn password_row(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Password (optional)");
            let edit = TextEdit::singleline(&mut self.page_password)
                .password(!self.show_password)
                .desired_width(200.0);
            ui.add(edit);
            ui.checkbox(&mut self.show_password, "Show");
        });
        if !self.page_password.is_empty() {
            let advice = "The page is encrypted and asks for this password. Use a long one for a page that goes online, and note it down: it cannot be recovered.";
            ui.label(RichText::new(advice).small().weak());
        }
    }

    fn export_job(&self) -> ExportJob {
        ExportJob {
            trip: self.trip.clone(),
            shots: self.gallery.dir().to_path_buf(),
            cache: self.path.with_file_name("map-cache"),
        }
    }

    #[cfg(not(target_os = "android"))]
    fn save_to_file(&mut self) {
        let Some(file) = rfd::FileDialog::new()
            .add_filter("Trip Planner save file", &[savefile::EXTENSION])
            .set_file_name(format!("japan-trip.{}", savefile::EXTENSION))
            .save_file()
        else {
            return;
        };
        self.status = match savefile::write(&file, &self.trip, self.gallery.dir()) {
            Ok(0) => format!("Saved to {}", file.display()),
            Ok(n) => format!("Saved to {}, but {n} picture(s) could not be read.", file.display()),
            Err(e) => format!("Could not save: {e}"),
        };
    }

    #[cfg(not(target_os = "android"))]
    fn open_save_file(&mut self) {
        let Some(file) = rfd::FileDialog::new()
            .add_filter("Trip Planner save file", &[savefile::EXTENSION])
            .pick_file()
        else {
            return;
        };
        let replace = rfd::MessageDialog::new()
            .set_title("Open save file")
            .set_description("This replaces the plan you have now. A copy of it is kept next to your data. Continue?")
            .set_buttons(rfd::MessageButtons::YesNo)
            .show();
        if replace == rfd::MessageDialogResult::Yes {
            self.replace_plan(&file);
        }
    }

    #[cfg(target_os = "android")]
    fn save_to_file(&mut self) {
        let name = format!("japan-trip.{}", savefile::EXTENSION);
        let file = android::cache_file(&name);
        match savefile::write(&file, &self.trip, self.gallery.dir()) {
            Ok(_) => android::command("saveAs", &file.display().to_string()),
            Err(e) => self.status = format!("Could not save: {e}"),
        }
    }

    #[cfg(target_os = "android")]
    fn open_save_file(&mut self) {
        android::command("openSaveFile", "");
    }

    fn replace_plan(&mut self, file: &std::path::Path) {
        // Keep what is there now before replacing it.
        let stamp = jiff::ZonedDateTime::now().strftime("%Y%m%d-%H%M%S").to_string();
        let backup = self.path.with_file_name(format!("trip.before-open-{stamp}.json"));
        if let Err(e) = model::save(&backup, &self.trip) {
            self.status = format!("Not opened: the current plan could not be backed up ({e}).");
            return;
        }
        match savefile::read(file, self.gallery.dir()) {
            Ok(mut trip) => {
                self.forget_undo();
                // These belong to this computer, not to the plan.
                trip.dark = self.trip.dark;
                trip.onenote_section = self.trip.onenote_section.clone();
                self.trip = trip;
                self.gallery = shots::Gallery::new(self.gallery.dir().to_path_buf());
                self.ideas = ideas::IdeasView::default();
                self.planner = planner::Planner::default();
                self.day = None;
                self.confirm_delete = None;
                self.status = format!("Opened. The previous plan is in {}", backup.display());
            }
            Err(e) => self.status = format!("Could not open it: {e}"),
        }
    }

    /// Side bar, calendar and lists beside the page.
    fn desktop(&mut self, ui: &mut Ui) {
        egui::Panel::left("nav")
            .exact_size(196.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(theme::NAVY).inner_margin(14))
            .show(ui, |ui| self.sidebar(ui));
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                if self.pending.is_some() {
                    ui.spinner();
                }
                if self.status.is_empty() {
                    ui.label(RichText::new(format!("Saved automatically to {}", self.path.display())).small().weak());
                } else {
                    ui.label(RichText::new(&self.status).small());
                }
            });
        });
        // The schedule is a calendar already.
        if self.tab != Tab::Schedule {
            egui::Panel::right("calendar")
                .default_size(220.0)
                .show(ui, |ui| self.mini_calendar(ui));
        }
        let header = egui::Frame::new()
            .fill(ui.visuals().window_fill)
            .inner_margin(egui::Margin::symmetric(24, 12));
        egui::Panel::top("header").frame(header).show(ui, |ui| self.header(ui));
        if self.tab == Tab::Days {
            egui::Panel::left("days").default_size(250.0).show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.day_list(ui));
            });
        }
        if self.tab == Tab::Schedule {
            egui::Panel::left("wish_list").default_size(210.0).show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| self.planner.list(ui, &self.trip, true));
            });
        }
        if self.tab == Tab::Route {
            egui::Panel::left("route_stops").default_size(320.0).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    self.route.list(ui, &mut self.trip.plan, &mut self.trip.pins);
                });
            });
        }
        if self.tab == Tab::Ideas {
            egui::Panel::left("idea_pages").default_size(160.0).show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .show(ui, |ui| self.ideas.page_list(ui, &mut self.trip.ideas));
            });
        }
        let body = egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(egui::Margin::symmetric(24, 18));
        egui::CentralPanel::default().frame(body).show(ui, |ui| {
            // The ideas canvas scrolls by itself, in both directions.
            if self.tab == Tab::Ideas {
                self.ideas_tab(ui);
                return;
            }
            // The map takes all the room there is.
            if self.tab == Tab::Route {
                self.route.map(ui, &self.trip.plan, &mut self.trip.pins);
                return;
            }
            // A week needs the whole width.
            if self.tab == Tab::Schedule {
                egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                    ui.set_min_width(ui.available_width().max(640.0));
                    self.schedule(ui, true);
                });
                return;
            }
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                // Very wide forms are hard to read.
                ui.set_max_width(ui.available_width().min(1040.0));
                match self.tab {
                    Tab::Overview => self.overview(ui),
                    Tab::Proposals => self.proposals(ui),
                    Tab::Flights => self.flights(ui),
                    Tab::Hotels => self.hotels(ui),
                    Tab::Transport => self.transport(ui),
                    Tab::Days => self.day_editor(ui),
                    Tab::Wishes => self.planner.wishes(ui, &mut self.trip, &mut self.gallery),
                    Tab::Schedule | Tab::Ideas | Tab::Route => {}
                    Tab::Checklist => self.checklist(ui),
                    Tab::Packing => self.packing(ui),
                    Tab::Budget => self.budget(ui),
                    Tab::Export => self.export_tab(ui),
                    Tab::Settings => self.settings(ui),
                }
            });
        });
    }

    fn forget_undo(&mut self) {
        self.history.clear();
        self.before = None;
        self.offer_undo = None;
    }

    fn undo(&mut self) {
        match self.history.undo(&self.trip) {
            Some(Ok(trip)) => self.trip = trip,
            Some(Err(e)) => self.status = e,
            None => {}
        }
        self.before = None;
        self.offer_undo = self.history.last().map(|_| Instant::now() + UNDO_SHOWN);
    }

    /// Offered for a while after a removal; Ctrl+Z works as long as the app is open.
    fn undo_bar(&mut self, ctx: &egui::Context) {
        // In a text field Ctrl+Z belongs to the text.
        if !ctx.egui_wants_keyboard_input()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z))
        {
            self.undo();
        }
        let Some(until) = self.offer_undo else { return };
        let left = until.saturating_duration_since(Instant::now());
        let Some(what) = self.history.last().filter(|_| !left.is_zero()) else {
            self.offer_undo = None;
            return;
        };
        ctx.request_repaint_after(left);
        let (mut undo, mut close) = (false, false);
        egui::Area::new(egui::Id::unique("undo"))
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -48.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        // Never wraps, however narrow the text makes the area.
                        ui.add(egui::Label::new(format!("Removed: {what}")).extend());
                        undo = ui.add(theme::primary("Undo")).clicked();
                        close = ui.button("✖").on_hover_text("Close").clicked();
                    });
                });
            });
        if undo {
            self.undo();
        } else if close {
            self.offer_undo = None;
        }
    }

    /// One column: the menu and calendar open over the page.
    fn phone(&mut self, ui: &mut Ui) {
        if ui.input(|i| i.key_pressed(egui::Key::BrowserBack)) {
            self.back();
        }
        if self.pending.is_some() || !self.status.is_empty() {
            egui::Panel::bottom("status").show(ui, |ui| {
                ui.horizontal(|ui| {
                    if self.pending.is_some() {
                        ui.spinner();
                    }
                    if ui.add(egui::Label::new(RichText::new(&self.status).small()).wrap().sense(egui::Sense::click())).clicked() {
                        self.status.clear();
                    }
                });
            });
        }
        let bar = egui::Frame::new().fill(theme::NAVY).inner_margin(egui::Margin::symmetric(10, 8));
        egui::Panel::top("bar").frame(bar).show(ui, |ui| {
            ui.visuals_mut().widgets.inactive.fg_stroke.color = Color32::WHITE;
            ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::from_white_alpha(28);
            ui.horizontal(|ui| {
                if ui.button("☰").clicked() {
                    self.menu = !self.menu;
                    self.calendar = false;
                }
                ui.label(RichText::new(self.tab.name()).size(19.0).strong().color(Color32::WHITE));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Calendar").clicked() {
                        self.calendar = !self.calendar;
                        self.menu = false;
                    }
                });
            });
        });
        if self.menu {
            let navy = egui::Frame::new().fill(theme::NAVY).inner_margin(14);
            egui::CentralPanel::default().frame(navy).show(ui, |ui| {
                let before = self.tab;
                egui::ScrollArea::vertical().show(ui, |ui| self.sidebar(ui));
                if self.tab != before {
                    self.menu = false;
                    self.day_open = false;
                }
            });
            return;
        }
        if self.calendar {
            egui::CentralPanel::default().show(ui, |ui| self.mini_calendar(ui));
            return;
        }
        egui::Panel::top("picker").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| self.proposal_picker(ui));
            ui.add_space(4.0);
        });
        let body = egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(egui::Margin::same(10));
        egui::CentralPanel::default().frame(body).show(ui, |ui| match self.tab {
            Tab::Ideas => {
                egui::ScrollArea::horizontal().id_salt("idea_pages").show(ui, |ui| {
                    ui.horizontal(|ui| self.ideas.page_list(ui, &mut self.trip.ideas));
                });
                self.ideas_tab(ui);
            }
            Tab::Route => {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.stops_open, false, "Map");
                    ui.selectable_value(&mut self.stops_open, true, "Stops and day trips");
                });
                if self.stops_open {
                    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                        self.route.list(ui, &mut self.trip.plan, &mut self.trip.pins);
                    });
                    // "Move" and "Place" need the map.
                    if self.route.is_placing() {
                        self.stops_open = false;
                    }
                } else {
                    self.route.map(ui, &self.trip.plan, &mut self.trip.pins);
                }
            }
            Tab::Days => {
                egui::ScrollArea::vertical().id_salt(("days", self.day_open)).auto_shrink(false).show(ui, |ui| {
                    if self.day_open {
                        if ui.button("‹ All days").clicked() {
                            self.day_open = false;
                        }
                        self.day_editor(ui);
                    } else {
                        self.day_list(ui);
                    }
                });
            }
            tab => {
                egui::ScrollArea::vertical().id_salt(tab.name()).auto_shrink(false).show(ui, |ui| self.page(ui));
            }
        });
    }

    /// What the phone's back button does.
    fn back(&mut self) {
        if self.gallery.close_viewer() || self.replacing.take().is_some() {
        } else if self.menu || self.calendar {
            self.menu = false;
            self.calendar = false;
        } else if self.tab == Tab::Days && self.day_open {
            self.day_open = false;
        } else if self.tab != Tab::Overview {
            self.tab = Tab::Overview;
        } else {
            #[cfg(target_os = "android")]
            android::command("background", "");
        }
    }

    /// The pages that are a plain scrolling form.
    fn page(&mut self, ui: &mut Ui) {
        match self.tab {
            Tab::Overview => self.overview(ui),
            Tab::Proposals => self.proposals(ui),
            Tab::Flights => self.flights(ui),
            Tab::Hotels => self.hotels(ui),
            Tab::Transport => self.transport(ui),
            Tab::Days => self.day_editor(ui),
            Tab::Wishes => self.planner.wishes(ui, &mut self.trip, &mut self.gallery),
            Tab::Schedule => {
                self.planner.list(ui, &self.trip, false);
                ui.separator();
                self.schedule(ui, false);
            }
            Tab::Ideas | Tab::Route => {}
            Tab::Checklist => self.checklist(ui),
            Tab::Packing => self.packing(ui),
            Tab::Budget => self.budget(ui),
            Tab::Export => self.export_tab(ui),
            Tab::Settings => self.settings(ui),
        }
    }

    fn schedule(&mut self, ui: &mut Ui, weeks: bool) {
        if let Some(d) = self.planner.calendar(ui, &mut self.trip, weeks) {
            self.day = Some(d);
            self.tab = Tab::Days;
            self.day_open = true;
        }
    }

    #[cfg(target_os = "android")]
    fn export_phone(&mut self, ui: &mut Ui) {
        let busy = self.pending.is_some();
        self.sync_card(ui);
        self.calendar_card(ui);
        theme::card(ui, |ui| {
            ui.label(theme::title("Web page"));
            ui.label(RichText::new("A designed travel plan with the route map. View it here, then save or share it.").weak());
            self.password_row(ui);
            let full = ui.add_enabled(!busy, theme::primary("View web page")).clicked();
            let shared = ui.add_enabled(!busy, egui::Button::new("View shareable version")).clicked();
            ui.label(RichText::new(SHAREABLE).small().weak());
            if full || shared {
                self.status = "Making the page and its map…".into();
                let job = self.export_job();
                let name = if shared { "trip-planning-shared.html" } else { "trip-planning.html" };
                let file = android::cache_file(name);
                let password = self.page_password.clone();
                self.background(ui.ctx(), move || {
                    let (map, note) = job.map();
                    let render = if shared { report::render_shared } else { report::render };
                    let html = render(&job.trip, &job.shots, map.as_deref());
                    let written = lock::protect(html, &password)
                        .and_then(|html| std::fs::write(&file, html).map_err(|e| e.to_string()));
                    match written {
                        Ok(()) => {
                            android::command("viewHtml", &file.display().to_string());
                            Reply::Exported(None, note)
                        }
                        Err(e) => Reply::Exported(None, format!("Could not make the page: {e}")),
                    }
                });
            }
        });
        theme::card(ui, |ui| {
            ui.label(theme::title("Paste into OneNote"));
            ui.label(RichText::new("Copies the plan as formatted text. Pictures may not survive pasting on a phone.").weak());
            if ui.add_enabled(!busy, egui::Button::new("Copy for OneNote")).clicked() {
                let job = self.export_job();
                let html = export::to_html(&job.trip, &job.shots, None);
                self.status = match copy_html(html, export::title(&job.trip)) {
                    Ok(()) => "Copied.".into(),
                    Err(e) => format!("Could not copy: {e}"),
                };
            }
        });
        theme::card(ui, |ui| {
            ui.label(theme::title("Save file"));
            ui.label(RichText::new("Move your plan between phone and PC: save it here, open it there.").weak());
            if ui.add(theme::primary("Save to file…")).clicked() {
                self.save_to_file();
            }
            if ui.button("Open save file…").clicked() {
                self.open_save_file();
            }
        });
    }

    #[cfg(target_os = "android")]
    fn android_after(&mut self, ui: &mut Ui) {
        for notice in android::take_notices() {
            match notice {
                android::Notice::Picture(file) => self.gallery.receive(&file),
                android::Notice::SaveFile(file) => self.replacing = Some(file),
                android::Notice::Message(text) => self.status = text,
                android::Notice::Paused => self.save_if_changed(),
                android::Notice::Attachment(file) => self.gallery.receive_file(&file),
                android::Notice::Resumed => self.sync.soon(),
                android::Notice::SyncPicked(uri) => self.sync_picked(uri),
                android::Notice::SyncRead(result) => self.sync_read(result),
                android::Notice::SyncWritten(error) => self.sync_written(error),
            }
        }
        if let Some(file) = self.replacing.clone() {
            egui::Modal::new(egui::Id::unique("replace")).show(ui.ctx(), |ui| {
                ui.label("This replaces the plan on this phone. A copy of it is kept. Continue?");
                ui.horizontal(|ui| {
                    if ui.add(theme::primary("Replace")).clicked() {
                        self.replace_plan(&file);
                        self.replacing = None;
                    }
                    if ui.button("Cancel").clicked() {
                        self.replacing = None;
                    }
                });
            });
        }
        android::sync_keyboard(ui.ctx());
    }
}

/// How long the "Removed …" bar stays.
const UNDO_SHOWN: Duration = Duration::from_secs(20);

/// Earliest first; on one day the journeys without a time come last.
fn sort_legs(legs: &mut [Leg]) {
    legs.sort_by_cached_key(|l| {
        let time = l.time.trim();
        (l.date, time.is_empty(), format!("{time:0>5}"))
    });
}

/// What the shareable web page is, said under its button.
const SHAREABLE: &str = "The shareable version leaves out prices, the budget, booking codes, addresses, screenshots, notes and lists. Dates, places and activities stay in.";

/// What an export needs, copied so it can run off the UI thread.
struct ExportJob {
    trip: Trip,
    shots: PathBuf,
    cache: PathBuf,
}

impl ExportJob {
    /// The route map as PNG, or a note saying why there is none.
    fn map(&self) -> (Option<Vec<u8>>, String) {
        let drawing = staticmap::Drawing::of(&self.trip.plan, &self.trip.pins);
        if self.trip.plan.stops().is_empty() {
            return (None, String::new());
        }
        match staticmap::render(&drawing, &self.cache).and_then(|img| staticmap::png(&img)) {
            Ok(png) => (Some(png), String::new()),
            Err(e) => (None, format!(" No map: {e}")),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.poll();

        let theme = match self.trip.dark {
            Some(true) => egui::ThemePreference::Dark,
            Some(false) => egui::ThemePreference::Light,
            None => egui::ThemePreference::System,
        };
        ui.ctx().set_theme(theme);

        // Anything can only be removed by a click, a key or a screen reader.
        let acting = ui.input(|i| {
            i.pointer.any_released()
                || i.events.iter().any(|e| {
                    matches!(e, egui::Event::Key { pressed: true, .. } | egui::Event::AccessKitActionRequest(_))
                })
        });
        if acting {
            self.trip.assign_ids();
            self.before = Some(self.trip.clone());
        }

        if theme::compact(ui.ctx()) {
            self.phone(ui);
        } else {
            self.desktop(ui);
        }
        #[cfg(target_os = "android")]
        self.android_after(ui);

        if let Some(before) = self.before.take() {
            self.trip.assign_ids();
            if self.history.observe(before, &self.trip) {
                self.offer_undo = Some(Instant::now() + UNDO_SHOWN);
            }
        }
        self.undo_bar(ui.ctx());

        self.gallery.show_viewer(ui.ctx());
        self.sync_tick(ui.ctx());
        if let Some(message) = self.gallery.message.take() {
            self.status = message;
        }

        // Save at most once a second while editing (a phone app can be killed
        // at any moment, so sooner there).
        if self.trip != self.saved {
            let pause = if cfg!(target_os = "android") { 300 } else { 1000 };
            if self.last_save.elapsed() >= Duration::from_millis(pause) {
                self.save_if_changed();
            }
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
    }

    #[cfg(target_os = "android")]
    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        android::feed(input);
    }

    #[cfg(not(target_os = "android"))]
    fn on_exit(&mut self) {
        self.save_if_changed();
        self.sync_now();
        self.save_if_changed();
    }

    // Android uses the OpenGL renderer, whose version passes the context.
    #[cfg(target_os = "android")]
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_if_changed();
    }
}

#[cfg(not(target_os = "android"))]
fn copy_html(html: String, text: String) -> Result<(), String> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_html(html, Some(text)))
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "android")]
fn copy_html(html: String, _text: String) -> Result<(), String> {
    let file = android::cache_file("clipboard.html");
    std::fs::write(&file, html).map_err(|e| e.to_string())?;
    android::command("copyHtml", &file.display().to_string());
    Ok(())
}

/// Opens a file with whatever Windows uses for its type.
fn open_file(path: &std::path::Path) -> std::io::Result<()> {
    std::process::Command::new("explorer.exe").arg(path).spawn().map(|_| ())
}

fn date_button(ui: &mut Ui, id: &str, date: &mut Date) {
    ui.add(
        DatePickerButton::new(date)
            .id_salt(id)
            .format("%a %-d %b %Y")
            // The calendar picture is missing from Android's fonts.
            .show_icon(!cfg!(target_os = "android"))
            .start_end_years(2026..=2030),
    );
}

/// Things to tick off, with how far along you are.
fn todo_list(ui: &mut Ui, list: &mut Vec<Todo>, done_word: &str) {
    let done = list.iter().filter(|t| t.done).count();
    theme::card(ui, |ui| {
        ui.label(theme::title(format!("{done} of {} {done_word}", list.len())));
        let progress = done as f32 / list.len().max(1) as f32;
        ui.add(egui::ProgressBar::new(progress).fill(theme::GOOD).desired_height(8.0));
    });
    theme::card(ui, |ui| {
        let mut remove = None;
        for (i, t) in list.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut t.done, "");
                    let room = (ui.available_width() - 60.0).min(460.0);
                    ui.add(TextEdit::singleline(&mut t.text).desired_width(room));
                    if ui.button(theme::BIN).on_hover_text("Remove").clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            list.remove(i);
        }
        if ui.add(theme::primary("+  Add item")).clicked() {
            list.push(Todo::default());
        }
    });
}

/// The two dates that should not slip by; most entries have neither.
fn due_fields(ui: &mut Ui, due: &mut Due) {
    theme::row(ui, |ui| {
        optional_date(ui, "Book from", "book_from", &mut due.book_from);
        optional_date(ui, "Cancel free until", "cancel_until", &mut due.cancel_until);
    });
}

fn optional_date(ui: &mut Ui, label: &str, id: &str, value: &mut Option<Date>) {
    ui.horizontal(|ui| match value {
        Some(date) => {
            ui.label(RichText::new(label).small().weak());
            date_button(ui, id, date);
            if ui.small_button("✖").on_hover_text("No date").clicked() {
                *value = None;
            }
        }
        None => {
            if ui.button(format!("+ {label}")).clicked() {
                *value = Some(jiff::ZonedDateTime::now().date());
            }
        }
    });
}

fn field(ui: &mut Ui, label: &str, value: &mut String, width: f32) {
    theme::labeled(ui, label, |ui| {
        ui.add(TextEdit::singleline(value).desired_width(width));
    });
}

fn time_field(ui: &mut Ui, value: &mut String) {
    ui.add(TextEdit::singleline(value).hint_text("hh:mm").desired_width(70.0));
}

fn route(from: &str, to: &str, empty: &str) -> String {
    if from.is_empty() && to.is_empty() {
        empty.to_string()
    } else {
        format!("{from} → {to}")
    }
}

/// What a booking comes to, for everyone and for each traveller.
fn price_summary(ui: &mut Ui, price: Money, per_person: bool, rates: &Trip) {
    if price.amount == 0.0 {
        return;
    }
    let total = rates.group_price(&price, per_person);
    let each = total / f64::from(rates.travellers.max(1));
    let cur = &rates.home_currency;
    ui.label(
        RichText::new(format!(
            "{total:.0} {cur} in total · {each:.0} {cur} per traveller ({} travelling)",
            rates.travellers
        ))
        .small()
        .weak(),
    );
}

fn kind_color(kind: DayKind) -> Color32 {
    let (r, g, b) = kind.rgb();
    Color32::from_rgb(r, g, b)
}

/// Title row of a booking card. Returns true when "Remove" was clicked.
fn entry_header(ui: &mut Ui, heading: &str, booked: &mut bool) -> bool {
    let narrow = theme::compact(ui.ctx());
    let mut controls = |ui: &mut Ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let remove = ui.button("Remove").clicked();
            ui.checkbox(booked, "Booked");
            let (text, color) = if *booked {
                ("● Booked", theme::GOOD)
            } else {
                ("● To book", theme::WARN)
            };
            ui.label(RichText::new(text).small().color(color));
            remove
        })
        .inner
    };
    // On a phone the title needs a line of its own.
    if narrow {
        ui.label(theme::title(heading));
        ui.horizontal(controls).inner
    } else {
        ui.horizontal(|ui| {
            ui.label(theme::title(heading));
            controls(ui)
        })
        .inner
    }
}

fn money_field(ui: &mut Ui, money: &mut Money, home: &str) {
    ui.add(egui::DragValue::new(&mut money.amount).range(0.0..=1e9).speed(1.0));
    if ui
        .button(if money.yen { "¥" } else { home })
        .on_hover_text("Switch between yen and your own currency")
        .clicked()
    {
        money.yen = !money.yen;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_is_in_date_and_time_order() {
        let leg = |day, time: &str| Leg { date: jiff::civil::date(2027, 4, day), time: time.into(), ..Leg::default() };
        let mut legs = [leg(3, "08:00"), leg(2, ""), leg(2, "10:00"), leg(2, "9:00")];
        sort_legs(&mut legs);
        let order: Vec<_> = legs.iter().map(|l| (l.date.day(), l.time.as_str())).collect();
        assert_eq!(order, [(2, "9:00"), (2, "10:00"), (2, ""), (3, "08:00")]);
    }
}
