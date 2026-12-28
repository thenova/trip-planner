//! Things to do: collecting them on one page, and dragging them onto days on
//! another.

use eframe::egui::{self, Color32, RichText, Sense, TextEdit, Ui};
use jiff::civil::Date;

use crate::model::{DayKind, Trip, Wish};
use crate::shots::Gallery;
use crate::theme;

/// What is being carried to a day.
#[derive(Clone, Copy)]
enum Carried {
    /// From the list, by its id.
    Wish(u64),
    /// Already on a day: the date and its place in that day's list.
    Placed(Date, usize),
}

#[derive(Default)]
pub struct Planner {
    /// Clicked in the list; the next day clicked gets it. Easier than dragging
    /// on a phone.
    picked: Option<u64>,
    /// Show only what is not on the calendar yet.
    unplanned_only: bool,
    /// The thing being added or edited, until it is saved.
    draft: Option<Wish>,
}

/// What the buttons on the Activities page ask for.
enum Action {
    Edit(Wish),
    Delete(u64),
    Save,
    Cancel,
}

impl Planner {
    /// The page where things to do are written down. Saved ones are only shown;
    /// one at a time can be edited.
    pub fn wishes(&mut self, ui: &mut Ui, trip: &mut Trip, gallery: &mut Gallery) {
        let idle = self.draft.is_none();
        let adding = self.draft.as_ref().is_some_and(|d| trip.wishes.iter().all(|w| w.uid != d.uid));
        if idle && trip.wishes.is_empty() {
            theme::empty(ui, "Nothing to do yet", "Temples, restaurants, shops… Add them here, then put them on the Schedule.");
        }
        let mut action = None;
        let places = places(trip);
        // At the top, so there is no scrolling to add one.
        if ui.add_enabled(idle, theme::primary("+  Add thing to do")).clicked() {
            self.draft = Some(Wish::default());
        }
        if let Some(draft) = self.draft.as_mut().filter(|_| adding) {
            ui.push_id("new", |ui| form(ui, draft, &places, gallery, &mut action));
        }
        for (location, wishes) in grouped(trip) {
            if !location.is_empty() {
                ui.add_space(6.0);
                ui.label(theme::title(format!("{location}  ({})", wishes.len())));
            }
            for wish in wishes {
                ui.push_id(wish.uid, |ui| match &mut self.draft {
                    Some(draft) if draft.uid == wish.uid => form(ui, draft, &places, gallery, &mut action),
                    _ => card(ui, wish, gallery, idle, &mut action),
                });
            }
        }
        match action {
            Some(Action::Edit(wish)) => self.draft = Some(wish),
            // What is already on the calendar stays there.
            Some(Action::Delete(uid)) => trip.wishes.retain(|w| w.uid != uid),
            Some(Action::Save) => self.save(trip),
            Some(Action::Cancel) => self.draft = None,
            None => {}
        }
    }

    /// Stores what was being edited.
    fn save(&mut self, trip: &mut Trip) {
        let Some(mut draft) = self.draft.take() else { return };
        draft.location = draft.location.trim().to_string();
        match trip.wishes.iter_mut().find(|w| w.uid == draft.uid) {
            Some(wish) => {
                let before = std::mem::replace(wish, draft);
                let (uid, after) = (wish.uid, wish.title.clone());
                trip.rename_wish(uid, &before.title, &after);
            }
            None => {
                trip.wishes.push(draft);
                trip.assign_ids();
            }
        }
    }
}

fn same_place(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Places to tag things with: where the route goes, then other tags in use.
fn places(trip: &Trip) -> Vec<String> {
    let route = trip.plan.stops().into_iter().map(|s| s.name);
    let daytrips = trip.plan.daytrips().into_iter().map(|t| t.to);
    let mut tags: Vec<String> = trip.wishes.iter().map(|w| w.location.trim().to_string()).collect();
    tags.sort_by_key(|t| t.to_lowercase());
    let mut places: Vec<String> = Vec::new();
    for name in route.chain(daytrips).chain(tags) {
        if !name.trim().is_empty() && !places.iter().any(|p| same_place(p, &name)) {
            places.push(name);
        }
    }
    places
}

/// Things to do by location, in the order of the route; untagged ones last. The
/// heading is empty when nothing has a location.
fn grouped(trip: &Trip) -> Vec<(String, Vec<&Wish>)> {
    let tagged = trip.wishes.iter().any(|w| !w.location.trim().is_empty());
    let mut groups: Vec<(String, Vec<&Wish>)> = places(trip)
        .into_iter()
        .map(|place| {
            let here = trip.wishes.iter().filter(|w| same_place(&w.location, &place)).collect();
            (place, here)
        })
        .collect();
    let rest = trip.wishes.iter().filter(|w| w.location.trim().is_empty()).collect();
    groups.push((if tagged { "No location".into() } else { String::new() }, rest));
    groups.retain(|(_, wishes)| !wishes.is_empty());
    groups
}

/// A saved thing to do: its title, and the rest once it is opened.
fn card(ui: &mut Ui, wish: &Wish, gallery: &mut Gallery, idle: bool, action: &mut Option<Action>) {
    theme::card(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::CollapsingHeader::new(theme::title(label(&wish.title)))
            .id_salt("wish")
            .show(ui, |ui| {
                if !wish.description.trim().is_empty() {
                    ui.label(wish.description.trim());
                }
                if !wish.screenshots.is_empty() {
                    gallery.thumbnails(ui, &mut wish.screenshots.clone());
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(idle, egui::Button::new("Edit")).clicked() {
                        *action = Some(Action::Edit(wish.clone()));
                    }
                    if ui.add_enabled(idle, egui::Button::new("Delete")).clicked() {
                        *action = Some(Action::Delete(wish.uid));
                    }
                });
            });
    });
}

/// The same while it is being written.
fn form(ui: &mut Ui, draft: &mut Wish, places: &[String], gallery: &mut Gallery, action: &mut Option<Action>) {
    theme::card(ui, |ui| {
        let room = ui.available_width().min(460.0);
        ui.add(TextEdit::singleline(&mut draft.title).hint_text("Title").desired_width(room));
        ui.horizontal_wrapped(|ui| {
            ui.add(TextEdit::singleline(&mut draft.location).hint_text("Location, e.g. Kyoto").desired_width(room.min(200.0)));
            // One click instead of typing, and no two spellings of one city.
            for place in places {
                if ui.selectable_label(same_place(&draft.location, place), place).clicked() {
                    draft.location = place.clone();
                }
            }
        });
        ui.add(
            TextEdit::multiline(&mut draft.description)
                .hint_text("Description: opening hours, links, why…")
                .desired_width(f32::INFINITY)
                .desired_rows(3),
        );
        gallery.strip(ui, &mut draft.screenshots);
        ui.horizontal(|ui| {
            let named = !draft.title.trim().is_empty();
            if ui.add_enabled(named, theme::primary("Save")).on_disabled_hover_text("Give it a title first").clicked() {
                *action = Some(Action::Save);
            }
            if ui.button("Cancel").clicked() {
                *action = Some(Action::Cancel);
            }
        });
    });
}

fn label(title: &str) -> &str {
    if title.trim().is_empty() { "(untitled)" } else { title }
}

impl Planner {
    /// The things to drag from.
    pub fn list(&mut self, ui: &mut Ui, trip: &Trip, side_by_side: bool) {
        ui.label(theme::title("Things to do"));
        let hint = if side_by_side {
            "Drag one onto a day, or click it and then click the day."
        } else {
            "Tap one, then tap the day."
        };
        ui.label(RichText::new(hint).small().weak());
        ui.checkbox(&mut self.unplanned_only, "Only those not planned yet");
        if trip.wishes.is_empty() {
            ui.label(RichText::new("Add some on the Activities page first.").weak());
        }
        let mut show = |ui: &mut Ui, wishes: &[&Wish]| {
            for &wish in wishes {
                let times = trip.plan.times_planned(wish.uid);
                let mut text = label(&wish.title).to_string();
                if times > 0 {
                    text += &format!("  ✔{}", if times > 1 { format!(" {times}×") } else { String::new() });
                }
                let chosen = self.picked == Some(wish.uid);
                let button = egui::Button::selectable(chosen, text)
                    .frame_when_inactive(true)
                    .sense(Sense::click_and_drag())
                    .wrap();
                let mut response = ui.add(button);
                if !wish.description.trim().is_empty() {
                    response = response.on_hover_text(wish.description.trim());
                }
                response.dnd_set_drag_payload(Carried::Wish(wish.uid));
                if response.clicked() {
                    self.picked = (!chosen).then_some(wish.uid);
                }
                if response.dragged() {
                    carry(ui, label(&wish.title));
                }
            }
        };
        for (location, mut wishes) in grouped(trip) {
            if self.unplanned_only {
                wishes.retain(|w| trip.plan.times_planned(w.uid) == 0);
            }
            if wishes.is_empty() {
                continue;
            }
            if !location.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new(location).strong());
            }
            if side_by_side {
                ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| show(ui, &wishes));
            } else {
                ui.horizontal_wrapped(|ui| show(ui, &wishes));
            }
        }
    }

    /// The days of the trip: a week per row, or one below another when there
    /// is no room. Returns the day to open in the day planner.
    pub fn calendar(&mut self, ui: &mut Ui, trip: &mut Trip, weeks: bool) -> Option<Date> {
        let dates = trip.plan.planner_dates();
        let columns = if weeks { 7 } else { 1 };
        // Blanks before the first day, so weekdays line up.
        let lead = dates.first().filter(|_| weeks).map_or(0, |d| d.weekday().to_monday_zero_offset() as usize);
        let cells: Vec<Option<Date>> = std::iter::repeat_n(None, lead).chain(dates.into_iter().map(Some)).collect();

        let mut dropped = None;
        let mut remove = None;
        let mut open = None;
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        let width = (ui.available_width() - 4.0 * (columns - 1) as f32) / columns as f32;
        if weeks {
            ui.horizontal(|ui| {
                for name in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] {
                    ui.allocate_ui(egui::vec2(width, 16.0), |ui| {
                        ui.set_min_width(width);
                        ui.label(RichText::new(name).small().strong());
                    });
                }
            });
        }
        for row in cells.chunks(columns) {
            ui.horizontal_top(|ui| {
                for cell in row {
                    let Some(date) = *cell else {
                        ui.allocate_space(egui::vec2(width, 1.0));
                        continue;
                    };
                    let kind = trip.plan.day_kind(date).map(|k: DayKind| {
                        let (r, g, b) = k.rgb();
                        Color32::from_rgb(r, g, b)
                    });
                    let carrying = egui::DragAndDrop::has_payload_of_type::<Carried>(ui.ctx());
                    let cell = egui::UiBuilder::new().id_salt(date).sense(Sense::click());
                    let response = ui
                        .scope_builder(cell, |ui| {
                            let over = carrying && ui.response().contains_pointer();
                            let fill = kind.map_or(ui.visuals().faint_bg_color, |c| c.gamma_multiply(0.18));
                            let edge = if over {
                                egui::Stroke::new(2.0, theme::ACCENT)
                            } else {
                                egui::Stroke::new(1.0, kind.unwrap_or(ui.visuals().widgets.noninteractive.bg_stroke.color))
                            };
                            egui::Frame::new().fill(fill).stroke(edge).corner_radius(6).inner_margin(5).show(ui, |ui| {
                                ui.set_width((width - 12.0).max(40.0));
                                ui.set_min_height(if weeks { 86.0 } else { 34.0 });
                                ui.vertical(|ui| {
                                    let mut heading = date.strftime(if weeks { "%-d %b" } else { "%a %-d %b" }).to_string();
                                    if !trip.plan.in_trip(date) {
                                        heading += " · outside trip";
                                    }
                                    ui.horizontal(|ui| {
                                        ui.add(egui::Label::new(RichText::new(heading).strong()).selectable(false));
                                        if ui.small_button("›").on_hover_text("Open in the day planner").clicked() {
                                            open = Some(date);
                                        }
                                    });
                                    let place = RichText::new(trip.plan.place_on(date)).small().weak();
                                    ui.add(egui::Label::new(place).truncate().selectable(false));
                                    let activities = trip.plan.days.get(&date).map_or(&[][..], |d| &d.activities);
                                    for (i, a) in activities.iter().enumerate() {
                                        let text = format!("{} {}", a.time.trim(), label(&a.what));
                                        let text = text.trim();
                                        // The cross first, from the right, so the name gets
                                        // exactly what is left and never widens the day.
                                        let row = egui::vec2(ui.available_width(), 20.0);
                                        let right = egui::Layout::right_to_left(egui::Align::Center);
                                        ui.allocate_ui_with_layout(row, right, |ui| {
                                            ui.spacing_mut().button_padding.x = 3.0;
                                            if ui.small_button("✖").on_hover_text("Take off this day").clicked() {
                                                remove = Some((date, i));
                                            }
                                            let chip = egui::Button::new(RichText::new(text).small())
                                                .sense(Sense::click_and_drag())
                                                .truncate();
                                            let chip = ui.add_sized([ui.available_width(), 20.0], chip);
                                            chip.dnd_set_drag_payload(Carried::Placed(date, i));
                                            if chip.dragged() {
                                                carry(ui, text);
                                            }
                                            chip.on_hover_text(text);
                                        });
                                    }
                                });
                            });
                        })
                        .response;
                    if let Some(carried) = response.dnd_release_payload::<Carried>() {
                        dropped = Some((*carried, date));
                    } else if response.clicked()
                        && let Some(uid) = self.picked.take()
                    {
                        dropped = Some((Carried::Wish(uid), date));
                    }
                }
            });
        }

        match dropped {
            Some((Carried::Wish(uid), to)) => {
                trip.schedule(uid, to);
                self.picked = None;
            }
            Some((Carried::Placed(from, i), to)) => trip.plan.move_activity(from, i, to),
            None => {
                if let Some((date, i)) = remove {
                    trip.plan.remove_activity(date, i);
                }
            }
        }
        open
    }
}

/// The name that travels with the pointer.
fn carry(ui: &Ui, text: &str) {
    let ctx = ui.ctx();
    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    if let Some(at) = ctx.pointer_interact_pos() {
        egui::Area::new(egui::Id::unique("carried"))
            .order(egui::Order::Tooltip)
            .fixed_pos(at + egui::vec2(12.0, 8.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| ui.add(egui::Label::new(text).extend()));
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, vec2};
    use jiff::civil::date;

    struct Harness {
        ctx: egui::Context,
        planner: Planner,
        trip: Trip,
        /// Every piece of text on the last frame and where its middle is.
        seen: Vec<(String, Pos2)>,
        time: f64,
    }

    impl Harness {
        fn frame(&mut self, events: Vec<Event>) {
            self.time += 0.05;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let (planner, trip) = (&mut self.planner, &mut self.trip);
            let mut output = self.ctx.run_ui(input, |ui| {
                egui::Panel::left("list").exact_size(220.0).show(ui, |ui| planner.list(ui, trip, true));
                egui::CentralPanel::default().show(ui, |ui| {
                    planner.calendar(ui, trip, true);
                });
            });
            output.textures_delta.clear();
            self.seen = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Text(t) => Some((t.galley.text().to_string(), t.visual_bounding_rect().center())),
                    _ => None,
                })
                .collect();
        }

        fn at(&self, text: &str) -> Pos2 {
            self.seen.iter().find(|(t, _)| t == text).unwrap_or_else(|| panic!("no {text:?}")).1
        }

        fn button(&mut self, pos: Pos2, pressed: bool) {
            let button = PointerButton::Primary;
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE },
            ]);
        }

        fn drag(&mut self, from: Pos2, to: Pos2) {
            self.button(from, true);
            for step in 1..=4 {
                self.frame(vec![Event::PointerMoved(from + (to - from) * (step as f32 / 4.0))]);
            }
            self.button(to, false);
            self.frame(vec![]);
        }

        fn click(&mut self, at: Pos2) {
            self.button(at, true);
            self.button(at, false);
            self.frame(vec![]);
        }

        fn on(&self, day: i8) -> Vec<&str> {
            let day = self.trip.plan.days.get(&date(2027, 4, day));
            day.map_or_else(Vec::new, |d| d.activities.iter().map(|a| a.what.as_str()).collect())
        }
    }

    #[test]
    fn a_draft_counts_only_once_saved() {
        let mut trip = Trip::default();
        let mut planner = Planner { draft: Some(Wish { title: "Shrine".into(), ..Wish::default() }), ..Planner::default() };
        assert!(trip.wishes.is_empty());
        planner.save(&mut trip);
        assert_eq!(trip.wishes[0].title, "Shrine");
        assert!(trip.wishes[0].uid != 0 && planner.draft.is_none());

        trip.schedule(trip.wishes[0].uid, date(2027, 4, 6));
        planner.draft = Some(Wish { title: "Old shrine".into(), ..trip.wishes[0].clone() });
        planner.save(&mut trip);
        assert_eq!(trip.wishes.len(), 1);
        assert_eq!(trip.plan.days[&date(2027, 4, 6)].activities[0].what, "Old shrine");
    }

    #[test]
    fn things_are_grouped_by_location_in_route_order() {
        let mut trip = Trip::default();
        for (title, location) in [("a", ""), ("b", "Osaka"), ("c", "Kyoto"), ("d", "kyoto "), ("e", "Nara")] {
            trip.wishes.push(Wish { title: title.into(), location: location.into(), ..Wish::default() });
        }
        for (name, day) in [("Kyoto", 2), ("Osaka", 5)] {
            let d = Some(date(2027, 4, day));
            trip.plan.route.push(crate::model::Stop { name: name.into(), arrive: d, leave: d, uid: 0 });
        }
        let found: Vec<(String, String)> = grouped(&trip)
            .into_iter()
            .map(|(place, wishes)| (place, wishes.iter().map(|w| w.title.as_str()).collect()))
            .collect();
        let expected = [("Kyoto", "cd"), ("Osaka", "b"), ("Nara", "e"), ("No location", "a")];
        assert_eq!(found, expected.map(|(a, b)| (a.to_string(), b.to_string())));
    }

    #[test]
    fn dragging_and_clicking_put_things_on_days() {
        let mut trip = Trip::default();
        for title in ["Shrine", "Market"] {
            trip.wishes.push(Wish { title: title.into(), ..Wish::default() });
        }
        trip.assign_ids();
        let mut h = Harness { ctx: egui::Context::default(), planner: Planner::default(), trip, seen: Vec::new(), time: 0.0 };
        h.frame(vec![]);
        h.frame(vec![]);

        // From the list onto a day; the lower part of it, away from the date.
        let below = vec2(20.0, 50.0);
        h.drag(h.at("Shrine"), h.at("6 Apr") + below);
        assert_eq!(h.on(6), ["Shrine"]);

        // From that day to another.
        let chip = h.seen.iter().rfind(|(t, _)| t == "Shrine").unwrap().1;
        h.drag(chip, h.at("8 Apr") + below);
        assert_eq!(h.on(6), [""; 0]);
        assert_eq!(h.on(8), ["Shrine"]);

        // Click the thing, then the day; also onto a day that has something.
        h.click(h.at("Market"));
        h.click(h.at("8 Apr") + vec2(20.0, 75.0));
        assert_eq!(h.on(8), ["Shrine", "Market"]);

        // The cross takes it off again.
        h.click(h.at("✖"));
        assert_eq!(h.on(8), ["Market"]);
        h.click(h.at("9 Apr") + below);
        assert_eq!(h.on(9), [""; 0], "nothing is picked any more");
    }
}
