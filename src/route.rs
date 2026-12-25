//! The Route page: the stops of the whole trip, in order, on a map.

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, Align2, Color32, FontId, RichText, Stroke, TextEdit, Ui, pos2, vec2};
use jiff::civil::Date;
use walkers::sources::OpenStreetMap;
use walkers::{HeaderValue, HttpOptions, HttpTiles, Map, MapMemory, Position, lat_lon};

use egui_extras::DatePickerButton;

use crate::model::{Plan, Stop, add_stop, join_neighbours, remove_stop, short_date, swap_with_next};
use crate::links;
use crate::places;
use crate::theme;

/// Places the user put on the map themselves, by `places::key`.
pub type Pins = BTreeMap<String, (f64, f64)>;

pub fn locate(pins: &Pins, name: &str) -> Option<(f64, f64)> {
    pins.get(&places::key(name)).copied().or_else(|| places::find(name))
}

/// Every point the view should contain.
fn extent(plan: &Plan, pins: &Pins) -> Vec<(f64, f64)> {
    let trips = plan.daytrips().into_iter().map(|t| t.to);
    plan.stops()
        .into_iter()
        .map(|s| s.name)
        .chain(trips)
        .filter_map(|n| locate(pins, &n))
        .collect()
}

/// Map centre and zoom that show all `points` in a `width` × `height` view.
fn fit(points: &[(f64, f64)], width: f32, height: f32) -> Option<((f64, f64), f64)> {
    let mercator = |lat: f64| (std::f64::consts::FRAC_PI_4 + lat.to_radians() / 2.0).tan().ln();
    let range = |values: &mut dyn Iterator<Item = f64>| {
        values.fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
    };
    if points.is_empty() {
        return None;
    }
    let (south, north) = range(&mut points.iter().map(|p| p.0));
    let (west, east) = range(&mut points.iter().map(|p| p.1));
    // Fraction of the whole world that has to fit in each direction.
    let across = (east - west) / 360.0;
    let down = (mercator(north) - mercator(south)) / std::f64::consts::TAU;
    let zoom_for = |pixels: f32, fraction: f64| {
        if fraction > 0.0 {
            (f64::from(pixels) * 0.75 / (256.0 * fraction)).log2()
        } else {
            f64::MAX
        }
    };
    let zoom = zoom_for(width, across).min(zoom_for(height, down)).clamp(3.0, 12.0);
    Some((((south + north) / 2.0, (west + east) / 2.0), zoom))
}

pub struct RouteView {
    /// Created the first time the page is opened, so nothing is downloaded
    /// before that.
    tiles: Option<HttpTiles>,
    cache: PathBuf,
    memory: MapMemory,
    new_stop: String,
    new_trip: String,
    trip_date: Option<Date>,
    /// The stop waiting for a click on the map.
    placing: Option<String>,
    /// What the view was last fitted to.
    fitted: Option<Vec<(f64, f64)>>,
}

impl RouteView {
    pub fn new(cache: PathBuf) -> Self {
        RouteView {
            tiles: None,
            cache,
            memory: MapMemory::default(),
            new_stop: String::new(),
            new_trip: String::new(),
            trip_date: None,
            placing: None,
            fitted: None,
        }
    }

    /// Waiting for a click on the map.
    pub fn is_placing(&self) -> bool {
        self.placing.is_some()
    }

    /// The list of stops.
    pub fn list(&mut self, ui: &mut Ui, plan: &mut Plan, pins: &mut Pins) {
        let custom = !plan.route.is_empty();
        let mut stops = plan.stops();
        ui.label(theme::title("Stops"));
        ui.label(
            RichText::new(if custom {
                "Your own order."
            } else {
                "Follows your transport, day cities and hotels."
            })
            .small()
            .weak(),
        );

        let mut changed = false;
        let mut total = 0.0;
        let mut previous: Option<(f64, f64)> = None;
        let mut action = None;
        let mut edited = None;
        // Where the date pickers open when a date is still missing.
        let first_day = plan.start;
        for (i, stop) in stops.iter_mut().enumerate() {
            let before = stop.clone();
            let name = stop.name.clone();
            let here = locate(pins, &name);
            if let (Some(a), Some(b)) = (previous, here) {
                let km = places::distance_km(a, b);
                total += km;
                ui.label(RichText::new(format!("      ↓ {km:.0} km")).small().weak());
            }
            previous = here;
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}.", i + 1)).strong().color(theme::ACCENT));
                ui.label(&name);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().button_padding = vec2(5.0, 1.0);
                    ui.spacing_mut().item_spacing.x = 3.0;
                    if ui.small_button("✖").on_hover_text("Remove stop").clicked() {
                        action = Some((i, 0));
                    }
                    if ui.small_button("Maps").on_hover_text("Open in Google Maps").clicked() {
                        links::open(ui, &links::place(&links::query(&[&name, "Japan"])));
                    }
                    if ui.small_button("⬇").on_hover_text("Later").clicked() {
                        action = Some((i, 1));
                    }
                    if ui.small_button("⬆").on_hover_text("Earlier").clicked() {
                        action = Some((i, -1));
                    }
                    let pin = if here.is_some() { "Move" } else { "Place" };
                    if ui.small_button(pin).on_hover_text("Then click on the map").clicked() {
                        self.placing = Some(name.clone());
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.spacing_mut().item_spacing.x = 4.0;
                let arrive_default = stop.leave.unwrap_or(first_day);
                changed |= optional_date(ui, &format!("arrive{i}"), "Arrive", &mut stop.arrive, arrive_default);
                let leave_default = stop.arrive.unwrap_or(first_day);
                changed |= optional_date(ui, &format!("leave{i}"), "Leave", &mut stop.leave, leave_default);
            });
            if *stop != before {
                edited = Some((i, before));
            }
            if let (Some(a), Some(l)) = (stop.arrive, stop.leave) {
                let nights = (l - a).get_days();
                let (text, colour) = if nights < 0 {
                    ("Leaves before arriving".to_string(), theme::WARN)
                } else {
                    (format!("{nights} night(s)"), ui.visuals().weak_text_color())
                };
                ui.label(RichText::new(format!("      {text}")).small().color(colour));
            }
            if here.is_none() {
                ui.label(RichText::new("      Not on the map yet: press Place.").small().color(theme::WARN));
            }
        }
        if let Some((i, before)) = edited {
            join_neighbours(&mut stops, i, &before);
        }
        if let Some((i, step)) = action {
            if step == 0 {
                remove_stop(&mut stops, i);
                changed = true;
            } else if let Some(j) = i.checked_add_signed(step).filter(|j| *j < stops.len()) {
                swap_with_next(&mut stops, i.min(j));
                changed = true;
            }
        }
        if stops.is_empty() {
            ui.label(RichText::new("Add transport, a city on a day, or a stop below.").weak());
        } else {
            ui.separator();
            ui.label(RichText::new(format!("{total:.0} km in a straight line")).strong());
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let entry = ui.add(
                TextEdit::singleline(&mut self.new_stop)
                    .hint_text("Add a stop…")
                    .desired_width(170.0),
            );
            let enter = entry.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Add").clicked() || enter) && !self.new_stop.trim().is_empty() {
                add_stop(&mut stops, self.new_stop.trim(), first_day);
                self.new_stop.clear();
                changed = true;
            }
        });
        if changed {
            plan.set_route(stops);
        }
        if custom && ui.button("Reset to itinerary").clicked() {
            plan.route.clear();
        }
        ui.separator();
        self.daytrips(ui, plan, pins);
    }

    fn daytrips(&mut self, ui: &mut Ui, plan: &mut Plan, pins: &Pins) {
        ui.label(theme::title("Day trips"));
        ui.label(RichText::new("There and back from where you sleep.").small().weak());
        let mut remove = None;
        for trip in plan.daytrips() {
            let at = locate(pins, &trip.to);
            ui.horizontal(|ui| {
                ui.label(RichText::new("●").color(theme::GOOD));
                ui.label(format!("{}: {}", short_date(trip.date), trip.to));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().button_padding = vec2(5.0, 1.0);
                    if ui.small_button("✖").on_hover_text("Remove day trip").clicked() {
                        remove = Some((trip.date, trip.to.clone()));
                    }
                    let pin = if at.is_some() { "Move" } else { "Place" };
                    if ui.small_button(pin).on_hover_text("Then click on the map").clicked() {
                        self.placing = Some(trip.to.clone());
                    }
                });
            });
            let note = match (&trip.base, trip.base.as_deref().and_then(|b| locate(pins, b)), at) {
                (_, _, None) => Some("Not on the map yet: press Place.".to_string()),
                (Some(base), Some(a), Some(b)) => Some(format!(
                    "from {base}, {:.0} km each way",
                    places::distance_km(a, b)
                )),
                (None, _, _) => Some("Add a city or hotel for that day to draw the line.".to_string()),
                _ => None,
            };
            if let Some(note) = note {
                ui.label(RichText::new(format!("      {note}")).small().weak());
            }
        }
        if let Some((date, to)) = remove
            && let Some(day) = plan.days.get_mut(&date)
        {
            if let Some(i) = day.daytrips.iter().position(|t| *t == to) {
                day.daytrips.remove(i);
            }
            if day.is_empty() {
                plan.days.remove(&date);
            }
        }

        let dates = plan.dates();
        let mut date = self.trip_date.filter(|d| dates.contains(d)).unwrap_or(plan.start);
        egui::ComboBox::from_id_salt("trip_date")
            .width(170.0)
            .selected_text(short_date(date))
            .show_ui(ui, |ui| {
                for d in dates {
                    let base = plan.base_on(d).map(|b| format!(" · {b}")).unwrap_or_default();
                    ui.selectable_value(&mut date, d, format!("{}{base}", short_date(d)));
                }
            });
        self.trip_date = Some(date);
        ui.horizontal(|ui| {
            let entry = ui.add(
                TextEdit::singleline(&mut self.new_trip)
                    .hint_text("Day trip to…")
                    .desired_width(170.0),
            );
            let enter = entry.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Add trip").clicked() || enter) && !self.new_trip.trim().is_empty() {
                let to = self.new_trip.trim().to_string();
                plan.days.entry(date).or_default().daytrips.push(to);
                self.new_trip.clear();
            }
        });
    }

    pub fn map(&mut self, ui: &mut Ui, plan: &Plan, pins: &mut Pins) {
        let stops: Vec<(usize, Stop, (f64, f64))> = plan
            .stops()
            .into_iter()
            .enumerate()
            .filter_map(|(i, stop)| locate(pins, &stop.name).map(|at| (i + 1, stop, at)))
            .collect();
        // Activity places that are recognised are shown as small dots.
        let sights: Vec<(String, (f64, f64))> = plan
            .days
            .values()
            .flat_map(|d| &d.activities)
            .filter_map(|a| locate(pins, &a.place).map(|at| (a.place.clone(), at)))
            .collect();

        let trips: Vec<(Option<(f64, f64)>, (f64, f64), String)> = plan
            .daytrips()
            .into_iter()
            .filter_map(|t| {
                let base = t.base.as_deref().and_then(|b| locate(pins, b));
                let text = format!("{} · {}", t.to, short_date(t.date));
                locate(pins, &t.to).map(|at| (base, at, text))
            })
            .collect();

        let mut refit = false;
        ui.horizontal(|ui| {
            refit = ui.button("Show whole route").clicked();
            match &self.placing {
                Some(name) => {
                    ui.colored_label(theme::ACCENT, format!("Click the map where “{name}” is."));
                    if ui.button("Cancel").clicked() {
                        self.placing = None;
                    }
                }
                None => {
                    ui.label(RichText::new("Drag to move, scroll to zoom.").weak());
                }
            }
        });

        let points = extent(plan, pins);
        let size = ui.available_size();
        if (refit || self.fitted.as_ref() != Some(&points))
            && let Some(((lat, lon), zoom)) = fit(&points, size.x, size.y)
        {
            self.memory.center_at(lat_lon(lat, lon));
            let _ = self.memory.set_zoom(zoom);
        }
        self.fitted = Some(points);

        let cache = self.cache.clone();
        let tiles = self.tiles.get_or_insert_with(|| {
            let options = HttpOptions {
                cache: Some(cache),
                user_agent: Some(HeaderValue::from_static("TripPlanner/0.1 (desktop trip planner)")),
                ..Default::default()
            };
            HttpTiles::with_options(OpenStreetMap, options, ui.ctx().clone())
        });

        let japan: Position = lat_lon(36.2, 138.2);
        if self.memory.detached().is_none() {
            self.memory.center_at(japan);
            let _ = self.memory.set_zoom(5.0);
        }
        let placing = self.placing.clone();
        let mut placed = None;
        Map::new(Some(tiles), &mut self.memory, japan)
            .zoom_with_ctrl(false)
            .show(ui, |ui, response, projector, _| {
                let painter = ui.painter().with_clip_rect(response.rect);
                let screen = |at: (f64, f64)| projector.project(lat_lon(at.0, at.1)).to_pos2();

                for pair in stops.windows(2) {
                    let (a, b) = (screen(pair[0].2), screen(pair[1].2));
                    painter.line_segment([a, b], Stroke::new(5.0, Color32::WHITE));
                    painter.line_segment([a, b], Stroke::new(3.0, theme::ACCENT));
                    // An arrow head half way shows the direction.
                    let along = b - a;
                    if along.length() > 40.0 {
                        let dir = along.normalized();
                        let side = vec2(-dir.y, dir.x);
                        let tip = a + along * 0.5 + dir * 7.0;
                        painter.add(egui::Shape::convex_polygon(
                            vec![tip, tip - dir * 14.0 + side * 7.0, tip - dir * 14.0 - side * 7.0],
                            theme::ACCENT,
                            Stroke::new(1.0, Color32::WHITE),
                        ));
                    }
                }
                for (base, at, text) in &trips {
                    let p = screen(*at);
                    if let Some(base) = base {
                        let green = Stroke::new(2.5, theme::GOOD);
                        painter.extend(egui::Shape::dashed_line(&[screen(*base), p], green, 8.0, 6.0));
                    }
                    painter.circle(p, 7.0, theme::GOOD, Stroke::new(2.0, Color32::WHITE));
                    label(&painter, p + vec2(11.0, 6.0), text);
                }
                for (name, at) in &sights {
                    let p = screen(*at);
                    painter.circle(p, 4.5, theme::NAVY, Stroke::new(1.5, Color32::WHITE));
                    if ui.rect_contains_pointer(egui::Rect::from_center_size(p, vec2(12.0, 12.0))) {
                        label(&painter, p + vec2(8.0, -8.0), name);
                    }
                }
                // A place visited twice gets one marker with both numbers.
                let mut markers: Vec<((f64, f64), String, String)> = Vec::new();
                for (number, stop, at) in &stops {
                    match markers.iter_mut().find(|m| m.0 == *at) {
                        Some(m) => m.1 += &format!(",{number}"),
                        None => markers.push((*at, number.to_string(), stop.name.clone())),
                    }
                }
                for (at, numbers, name) in markers {
                    let p = screen(at);
                    painter.circle(p, 12.0, theme::NAVY, Stroke::new(2.0, Color32::WHITE));
                    let number = numbers.split(',').next().unwrap_or_default();
                    painter.text(p, Align2::CENTER_CENTER, number, FontId::proportional(12.0), Color32::WHITE);
                    let text = if numbers.contains(',') {
                        format!("{name} ({numbers})")
                    } else {
                        let dates = stops.iter().find(|s| s.2 == at).map(|s| s.1.dates());
                        match dates {
                            Some(dates) if !dates.is_empty() => format!("{name} · {dates}"),
                            _ => name,
                        }
                    };
                    label(&painter, p + vec2(16.0, -10.0), &text);
                }

                // Required by OpenStreetMap.
                let corner = response.rect.right_bottom() - vec2(6.0, 4.0);
                let credit = painter.layout_no_wrap(
                    "© OpenStreetMap contributors".into(),
                    FontId::proportional(11.0),
                    Color32::BLACK,
                );
                let area = egui::Rect::from_min_size(corner - credit.size(), credit.size());
                painter.rect_filled(area.expand(3.0), 2.0, Color32::from_white_alpha(210));
                painter.galley(area.min, credit, Color32::BLACK);

                if placing.is_some()
                    && response.clicked()
                    && let Some(pointer) = response.interact_pointer_pos()
                {
                    let at = projector.unproject(pointer.to_vec2());
                    placed = Some((at.y(), at.x()));
                }
            });

        if let (Some(name), Some(at)) = (placing, placed) {
            pins.insert(places::key(&name), at);
            self.placing = None;
            // Keep the view still instead of jumping to the new extent.
            self.fitted = Some(extent(plan, pins));
        }
    }
}

/// A date that may be left open. Returns true when it was changed.
fn optional_date(ui: &mut Ui, id: &str, label: &str, value: &mut Option<Date>, default: Date) -> bool {
    let before = *value;
    ui.label(RichText::new(label).small().weak());
    match value {
        Some(date) => {
            ui.add(
                DatePickerButton::new(date)
                    .id_salt(id)
                    .format("%-d %b")
                    .show_icon(false)
                    .start_end_years(2026..=2030),
            );
            if ui.small_button("×").on_hover_text("Clear this date").clicked() {
                *value = None;
            }
        }
        None => {
            if ui.small_button("set…").clicked() {
                *value = Some(default);
            }
        }
    }
    *value != before
}

/// Text on a small white box, readable on any map.
fn label(painter: &egui::Painter, at: egui::Pos2, text: &str) {
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(13.0), theme::NAVY);
    let area = egui::Rect::from_min_size(pos2(at.x, at.y), galley.size());
    painter.rect_filled(area.expand2(vec2(5.0, 2.0)), 4.0, Color32::from_white_alpha(230));
    painter.galley(area.min, galley, theme::NAVY);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_fits_the_stops() {
        assert_eq!(fit(&[], 800.0, 600.0), None);
        let (_, one) = fit(&[(35.0, 135.0)], 800.0, 600.0).unwrap();
        assert_eq!(one, 12.0);
        let ((lat, lon), zoom) = fit(&[(35.68, 139.77), (35.01, 135.77)], 800.0, 600.0).unwrap();
        assert!((35.0..35.7).contains(&lat) && (135.7..139.8).contains(&lon));
        assert!((6.0..9.0).contains(&zoom), "{zoom}");
    }

    #[test]
    fn own_pins_win() {
        let mut pins = Pins::new();
        pins.insert(places::key("Tokyo"), (1.0, 2.0));
        assert_eq!(locate(&pins, "tokyo"), Some((1.0, 2.0)));
    }

    #[test]
    fn showing_the_list_changes_nothing() {
        let ctx = egui::Context::default();
        let mut view = RouteView::new(PathBuf::from("unused"));
        let mut plan = Plan::default();
        for (day, city) in [(1, "Tokyo"), (2, "Kyoto"), (3, "Somewhere"), (4, "Tokyo")] {
            let day = jiff::civil::date(2027, 4, day);
            plan.days.insert(day, crate::model::Day { city: city.into(), ..Default::default() });
        }
        let mut pins = Pins::new();
        for _ in 0..5 {
            let mut output = ctx.run_ui(Default::default(), |ui| view.list(ui, &mut plan, &mut pins));
            output.textures_delta.clear();
            assert!(plan.route.is_empty(), "{:?}", plan.route);
        }
    }
}
