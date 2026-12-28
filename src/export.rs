//! Turns a trip into a small document, then renders it as HTML (clipboard and
//! file export) or as OneNote page XML (direct export).

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::model::{DayKind, Content, IdeaPage, Leg, Money, Trip, short_date};

pub enum Block {
    Heading(String),
    SubHeading(String),
    DayHeading(String, Option<DayKind>),
    Text(String),
    Table {
        header: Vec<&'static str>,
        rows: Vec<Vec<String>>,
    },
    Todos(Vec<(bool, String)>),
    /// File name of a screenshot.
    Picture(String),
    /// Where the route map goes, if one was made.
    Map,
}

pub fn money(trip: &Trip, m: &Money) -> String {
    if m.amount == 0.0 {
        String::new()
    } else if m.yen {
        format!("¥{:.0}", m.amount)
    } else {
        format!("{:.2} {}", m.amount, trip.home_currency)
    }
}

/// Joins the non-empty parts.
fn join(parts: &[&str], sep: &str) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(sep)
}

fn each(price: String, per_person: bool) -> String {
    if per_person && !price.is_empty() {
        price + " per person"
    } else {
        price
    }
}

fn yes_no(v: bool) -> String {
    if v { "yes" } else { "no" }.to_string()
}

pub fn title(trip: &Trip) -> String {
    format!("{} – {}", trip.name, trip.plan.title())
}

pub fn build(trip: &Trip) -> Vec<Block> {
    use Block::*;
    let mut doc = Vec::new();

    doc.push(Text(format!(
        "{} to {} · {} days · {} traveller(s)",
        short_date(trip.plan.start),
        trip.plan.end.strftime("%a %-d %b %Y"),
        trip.plan.dates().len(),
        trip.travellers
    )));
    if !trip.plan.notes.trim().is_empty() {
        doc.push(Text(trip.plan.notes.trim().to_string()));
    }

    if !trip.others.is_empty() {
        doc.push(Heading("Proposals compared".into()));
        doc.push(Table {
            header: vec!["Proposal", "Nights", "Flights", "Hotels", "Transport", "Total", "On this page"],
            rows: trip
                .proposals()
                .into_iter()
                .map(|(other, plan)| {
                    let t = trip.totals_of(plan);
                    let amount = |v: f64| format!("{v:.2} {}", trip.home_currency);
                    vec![
                        plan.title(),
                        plan.nights().to_string(),
                        amount(t.flights),
                        amount(t.hotels),
                        amount(t.transport),
                        amount(t.total()),
                        yes_no(other.is_none()),
                    ]
                })
                .collect(),
        });
    }

    let warnings = trip.plan.warnings();
    if !warnings.is_empty() {
        doc.push(Heading("Still to sort out".into()));
        doc.extend(warnings.into_iter().map(|w| Text(format!("⚠ {w}"))));
    }

    if !trip.plan.flights.is_empty() {
        doc.push(Heading("Flights".into()));
        doc.push(Table {
            header: vec!["Route", "Flight", "Departs", "Arrives", "Ref", "Price", "Booked"],
            rows: trip
                .plan.flights
                .iter()
                .flat_map(|f| {
                    let out = vec![
                        format!("{} → {}", f.from, f.to),
                        join(&[&f.airline, &f.number], " "),
                        join(&[&short_date(f.depart_date), &f.depart_time], " "),
                        join(&[&short_date(f.arrive_date), &f.arrive_time], " "),
                        f.booking_ref.clone(),
                        each(money(trip, &f.price), f.per_person),
                        yes_no(f.booked),
                    ];
                    let back = f.round_trip.then(|| {
                        vec![
                            format!("{} → {}", f.to, f.from),
                            join(&[&f.airline, &f.return_number], " "),
                            join(&[&short_date(f.return_date), &f.return_time], " "),
                            join(&[&short_date(f.return_arrive_date), &f.return_arrive_time], " "),
                            f.booking_ref.clone(),
                            "included above".into(),
                            yes_no(f.booked),
                        ]
                    });
                    std::iter::once(out).chain(back)
                })
                .collect(),
        });
    }

    for f in &trip.plan.flights {
        pictures(&mut doc, &format!("{} → {}", f.from, f.to), &f.screenshots);
    }

    if !trip.plan.hotels.is_empty() {
        doc.push(Heading("Hotels".into()));
        let mut hotels: Vec<_> = trip.plan.hotels.iter().collect();
        hotels.sort_by_key(|h| h.check_in);
        doc.push(Table {
            header: vec!["Hotel", "City / address", "Check-in", "Check-out", "Ref", "Price", "Booked"],
            rows: hotels
                .iter()
                .map(|h| {
                    vec![
                        join(&[&h.name, &h.notes], "\n"),
                        join(&[&h.city, &h.address], "\n"),
                        short_date(h.check_in),
                        short_date(h.check_out),
                        h.booking_ref.clone(),
                        each(money(trip, &h.price), h.per_person),
                        yes_no(h.booked),
                    ]
                })
                .collect(),
        });
    }

    for h in &trip.plan.hotels {
        pictures(&mut doc, &h.name, &h.screenshots);
    }

    if !trip.plan.transport.is_empty() {
        doc.push(Heading("Transport".into()));
        let mut legs: Vec<&Leg> = trip.plan.transport.iter().collect();
        legs.sort_by_key(|l| (l.date, format!("{:0>5}", l.time.trim())));
        doc.push(Table {
            header: vec!["When", "How", "Route", "Details", "Ref", "Price", "Booked"],
            rows: legs
                .iter()
                .map(|l| {
                    vec![
                        join(&[&short_date(l.date), &l.time], " "),
                        l.mode.name().to_string(),
                        format!("{} → {}", l.from, l.to),
                        l.details.clone(),
                        l.booking_ref.clone(),
                        money(trip, &l.price),
                        yes_no(l.booked),
                    ]
                })
                .collect(),
        });
        for l in legs {
            let caption = format!("{} {} → {}", l.mode.name(), l.from, l.to);
            pictures(&mut doc, &caption, &l.screenshots);
        }
    }

    let stops = trip.plan.stops();
    if !stops.is_empty() {
        doc.push(Heading("Route".into()));
        doc.push(Map);
        doc.push(Table {
            header: vec!["Stop", "Place", "Arrive", "Leave"],
            rows: stops
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    vec![
                        (i + 1).to_string(),
                        s.name.clone(),
                        s.arrive.map(short_date).unwrap_or_default(),
                        s.leave.map(short_date).unwrap_or_default(),
                    ]
                })
                .collect(),
        });
        for t in trip.plan.daytrips() {
            let from = t.base.map(|b| format!(" from {b}")).unwrap_or_default();
            doc.push(Text(format!("Day trip {}: {}{from}", short_date(t.date), t.to)));
        }
    }

    doc.push(Heading("Day by day".into()));
    for (i, d) in trip.plan.planner_dates().into_iter().enumerate() {
        let day = trip.plan.days.get(&d).cloned().unwrap_or_default();
        let label = if trip.plan.in_trip(d) {
            let n = trip.plan.dates().iter().position(|x| *x == d).unwrap_or(i);
            format!("Day {} – {}", n + 1, short_date(d))
        } else {
            format!("{} (outside trip dates)", short_date(d))
        };
        let place = trip.plan.day_label(d);
        let kind = trip.plan.day_kind(d);
        let name = kind.filter(|k| *k != DayKind::DayTrip).map_or("", DayKind::name);
        doc.push(DayHeading(join(&[&label, &place, name], " · "), kind));
        if let Some(h) = trip.plan.hotel_on(d) {
            doc.push(Text(format!("Sleeping at: {}", h.name)));
        }
        for i in trip.plan.legs_on(d) {
            let l = &trip.plan.transport[i];
            let what = format!("{} {} → {}", l.mode.name(), l.from, l.to);
            doc.push(Text(join(&[&l.time, &what], "  ")));
        }
        let mut todos = Vec::new();
        for a in &day.activities {
            let mut line = join(&[&a.time, &a.what], "  ");
            if !a.place.is_empty() {
                line += &format!(" @ {}", a.place);
            }
            let cost = money(trip, &a.cost);
            if !cost.is_empty() {
                line += &format!(" ({cost})");
            }
            todos.push((a.done, line));
            // What was written and pasted on the Activities page goes right below.
            let Some(wish) = trip.wishes.iter().find(|w| w.uid == a.wish) else {
                continue;
            };
            let description = wish.description.trim();
            if description.is_empty() && wish.screenshots.is_empty() {
                continue;
            }
            doc.push(Todos(std::mem::take(&mut todos)));
            if !description.is_empty() {
                doc.push(Text(description.to_string()));
            }
            doc.extend(wish.screenshots.iter().cloned().map(Picture));
        }
        if !todos.is_empty() {
            doc.push(Todos(todos));
        }
        if !day.notes.trim().is_empty() {
            doc.push(Text(day.notes.trim().to_string()));
        }
    }

    for (title, list) in [("Checklist", &trip.checklist), ("Packing list", &trip.packing)] {
        if !list.is_empty() {
            doc.push(Heading(title.into()));
            doc.push(Todos(list.iter().map(|t| (t.done, t.text.clone())).collect()));
        }
    }

    doc.push(Heading("Budget".into()));
    let totals = trip.totals();
    let cur = &trip.home_currency;
    let mut rows: Vec<Vec<String>> = [
        ("Flights", totals.flights),
        ("Hotels", totals.hotels),
        ("Transport", totals.transport),
        ("Activities", totals.activities),
        ("Other", totals.other),
        ("Total", totals.total()),
    ]
    .iter()
    .map(|(name, v)| vec![name.to_string(), format!("{v:.2} {cur}")])
    .collect();
    if trip.budget > 0.0 {
        rows.push(vec!["Budget".into(), format!("{:.2} {cur}", trip.budget)]);
        rows.push(vec![
            "Left".into(),
            format!("{:.2} {cur}", trip.budget - totals.total()),
        ]);
    }
    doc.push(Table {
        header: vec!["Item", "Amount"],
        rows,
    });
    if !trip.plan.expenses.is_empty() {
        doc.push(Table {
            header: vec!["Other cost", "Price"],
            rows: trip
                .plan.expenses
                .iter()
                .map(|e| vec![e.what.clone(), money(trip, &e.price)])
                .collect(),
        });
    }
    doc
}

fn pictures(doc: &mut Vec<Block>, caption: &str, names: &[String]) {
    if !names.is_empty() {
        doc.push(Block::SubHeading(format!("Screenshots: {caption}")));
        doc.extend(names.iter().cloned().map(Block::Picture));
    }
}

/// A screenshot as base64 PNG, with a display size at most 600 wide.
pub fn load_picture(dir: &Path, name: &str) -> Option<(String, f64, f64)> {
    let path = dir.join(name);
    let (w, h) = image::image_dimensions(&path).ok()?;
    let scale = (600.0 / f64::from(w)).min(1.0);
    let data = STANDARD.encode(std::fs::read(path).ok()?);
    Some((data, f64::from(w) * scale, f64::from(h) * scale))
}

/// Escapes user text for HTML. Also drops control characters, which would make
/// the OneNote XML invalid.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("<br>"),
            '\t' => out.push(' '),
            c if c.is_control() || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

pub fn to_html(trip: &Trip, shots: &Path, map: Option<&[u8]>) -> String {
    let mut h = format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>{t}</title></head>\n\
         <body style=\"font-family:Calibri,sans-serif;font-size:11pt\">\n<h1>{t}</h1>\n",
        t = esc(&title(trip))
    );
    for block in build(trip) {
        match block {
            Block::Heading(t) => h += &format!("<h2>{}</h2>\n", esc(&t)),
            Block::SubHeading(t) => h += &format!("<h3>{}</h3>\n", esc(&t)),
            Block::DayHeading(t, kind) => {
                let color = kind.map_or_else(|| "inherit".into(), DayKind::hex);
                h += &format!("<h3 style=\"color:{color}\">{}</h3>\n", esc(&t));
            }
            Block::Text(t) => h += &format!("<p>{}</p>\n", esc(&t)),
            Block::Table { header, rows } => {
                h += "<table border=\"1\" cellpadding=\"4\" style=\"border-collapse:collapse\">\n<tr>";
                for c in header {
                    h += &format!("<th>{}</th>", esc(c));
                }
                h += "</tr>\n";
                for row in rows {
                    h += "<tr>";
                    for c in row {
                        h += &format!("<td>{}</td>", esc(&c));
                    }
                    h += "</tr>\n";
                }
                h += "</table>\n";
            }
            Block::Todos(items) => {
                for (done, text) in items {
                    let mark = if done { '☑' } else { '☐' };
                    h += &format!("<div>{mark} {}</div>\n", esc(&text));
                }
            }
            Block::Map => {
                if let Some(png) = map {
                    h += &format!(
                        "<p><img src=\"data:image/png;base64,{}\" width=\"700\" height=\"490\"></p>\n<p>Map © OpenStreetMap contributors</p>\n",
                        STANDARD.encode(png)
                    );
                }
            }
            Block::Picture(name) => match load_picture(shots, &name) {
                Some((data, w, height)) => {
                    h += &format!(
                        "<p><img src=\"data:image/png;base64,{data}\" width=\"{w:.0}\" height=\"{height:.0}\"></p>\n"
                    );
                }
                None => h += &format!("<p>Screenshot missing: {}</p>\n", esc(&name)),
            },
        }
    }
    h += "</body></html>\n";
    h
}

fn text_element(s: &str) -> String {
    // `esc` turns '>' into "&gt;", so the text cannot close the CDATA section.
    format!("<one:T><![CDATA[{}]]></one:T>", esc(s))
}

/// Page XML for an ideas page, keeping everything where it was put.
pub fn ideas_to_onenote_xml(page: &IdeaPage, shots: &Path) -> String {
    // The app measures in logical pixels, OneNote in points.
    const PT: f32 = 0.75;
    let mut x = String::from(
        "<?xml version=\"1.0\"?>\n\
         <one:Page xmlns:one=\"http://schemas.microsoft.com/office/onenote/2013/onenote\" ID=\"{PAGE_ID}\">",
    );
    let title = if page.title.trim().is_empty() { "Ideas" } else { page.title.trim() };
    x += &format!("<one:Title><one:OE>{}</one:OE></one:Title>", text_element(title));

    let mut items: Vec<_> = page.items.iter().collect();
    items.sort_by(|a, b| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap_or(std::cmp::Ordering::Equal));
    for item in items {
        let (width, body) = match &item.content {
            Content::Text(text) => {
                let lines: String = text
                    .lines()
                    .map(|l| format!("<one:OE>{}</one:OE>", text_element(l)))
                    .collect();
                if lines.is_empty() {
                    continue;
                }
                (item.width * PT, lines)
            }
            Content::Picture(name) => match load_picture(shots, name) {
                Some((data, w, h)) => {
                    let width = item.width * PT;
                    let height = f64::from(width) * h / w;
                    let image = format!(
                        "<one:OE><one:Image format=\"png\"><one:Size width=\"{width:.1}\" height=\"{height:.1}\" \
                         isSetByUser=\"true\"/><one:Data>{data}</one:Data></one:Image></one:OE>"
                    );
                    (width, image)
                }
                None => {
                    let missing = text_element(&format!("Picture missing: {name}"));
                    (item.width * PT, format!("<one:OE>{missing}</one:OE>"))
                }
            },
        };
        // Leave room for the page title above the first item.
        x += &format!(
            "<one:Outline><one:Position x=\"{:.1}\" y=\"{:.1}\"/>\
             <one:Size width=\"{width:.1}\" height=\"20.0\" isSetByUser=\"true\"/>\
             <one:OEChildren>{body}</one:OEChildren></one:Outline>",
            item.x * PT + 36.0,
            item.y * PT + 86.0,
        );
    }
    x += "</one:Page>";
    x
}

/// Page XML for OneNote's `UpdatePageContent`. `{PAGE_ID}` is filled in once
/// the page has been created.
pub fn to_onenote_xml(trip: &Trip, shots: &Path, map: Option<&[u8]>) -> String {
    let mut x = String::from(
        "<?xml version=\"1.0\"?>\n\
         <one:Page xmlns:one=\"http://schemas.microsoft.com/office/onenote/2013/onenote\" ID=\"{PAGE_ID}\">\
         <one:TagDef index=\"0\" type=\"0\" symbol=\"3\" name=\"To Do\"/>",
    );
    for (index, name, size) in [(0, "PageTitle", 20), (1, "h1", 16), (2, "h2", 13), (3, "p", 11)] {
        x += &format!(
            "<one:QuickStyleDef index=\"{index}\" name=\"{name}\" font=\"Calibri\" fontSize=\"{size}.0\"/>"
        );
    }
    x += &format!(
        "<one:Title><one:OE quickStyleIndex=\"0\">{}</one:OE></one:Title>",
        text_element(&title(trip))
    );
    x += "<one:Outline><one:Size width=\"800.0\" height=\"100.0\" isSetByUser=\"true\"/><one:OEChildren>";

    let line = |style: u8, text: &str| {
        format!("<one:OE quickStyleIndex=\"{style}\">{}</one:OE>", text_element(text))
    };
    for block in build(trip) {
        match block {
            Block::Heading(t) => x += &(line(3, "") + &line(1, &t)),
            Block::SubHeading(t) => x += &line(2, &t),
            Block::DayHeading(t, None) => x += &line(2, &t),
            Block::DayHeading(t, Some(kind)) => {
                x += &format!(
                    "<one:OE quickStyleIndex=\"2\"><one:T><![CDATA[<span style='color:{}'>{}</span>]]></one:T></one:OE>",
                    kind.hex(),
                    esc(&t)
                );
            }
            Block::Text(t) => x += &line(3, &t),
            Block::Table { header, rows } => {
                x += "<one:OE><one:Table bordersVisible=\"true\" hasHeaderRow=\"true\"><one:Columns>";
                for i in 0..header.len() {
                    let width = if header.len() == 2 { 160 } else { 100 };
                    x += &format!("<one:Column index=\"{i}\" width=\"{width}.0\"/>");
                }
                x += "</one:Columns>";
                let header = header.iter().map(|s| s.to_string()).collect();
                for row in std::iter::once(header).chain(rows) {
                    x += "<one:Row>";
                    for cell in row {
                        x += &format!(
                            "<one:Cell><one:OEChildren>{}</one:OEChildren></one:Cell>",
                            line(3, &cell)
                        );
                    }
                    x += "</one:Row>";
                }
                x += "</one:Table></one:OE>";
            }
            Block::Todos(items) => {
                for (done, text) in items {
                    x += &format!(
                        "<one:OE quickStyleIndex=\"3\"><one:Tag index=\"0\" completed=\"{done}\"/>{}</one:OE>",
                        text_element(&text)
                    );
                }
            }
            Block::Map => {
                if let Some(png) = map {
                    x += &format!(
                        "<one:OE><one:Image format=\"png\"><one:Size width=\"600.0\" height=\"420.0\" isSetByUser=\"true\"/>\
                         <one:Data>{}</one:Data></one:Image></one:OE>",
                        STANDARD.encode(png)
                    );
                    x += &line(3, "Map © OpenStreetMap contributors");
                }
            }
            Block::Picture(name) => match load_picture(shots, &name) {
                Some((data, w, height)) => {
                    x += &format!(
                        "<one:OE><one:Image format=\"png\"><one:Size width=\"{w:.1}\" height=\"{height:.1}\" \
                         isSetByUser=\"true\"/><one:Data>{data}</one:Data></one:Image></one:OE>"
                    );
                }
                None => x += &line(3, &format!("Screenshot missing: {name}")),
            },
        }
    }
    x += "</one:OEChildren></one:Outline></one:Page>";
    x
}

#[cfg(test)]
pub fn sample_trip() -> Trip {
    use crate::model::{Activity, Day, Flight, Hotel};
    use jiff::civil::date;

    let mut trip = Trip::default();
    trip.plan.flights.push(Flight {
        from: "BRU".into(),
        to: "HND".into(),
        number: "XX123".into(),
        arrive_date: date(2027, 4, 2),
        price: Money { amount: 950.0, yen: false },
        ..Flight::default()
    });
    trip.plan.hotels.push(Hotel {
        name: "Ryokan <Sakura> & Co ]]>".into(),
        city: "京都".into(),
        ..Hotel::default()
    });
    trip.plan.transport.push(crate::model::Leg {
        mode: crate::model::Mode::Shinkansen,
        date: date(2027, 4, 2),
        from: "Tokyo".into(),
        to: "Kyoto".into(),
        ..Default::default()
    });
    trip.plan.days.insert(
        date(2027, 4, 2),
        Day {
            city: "Tokyo".into(),
            daytrips: Vec::new(),
            travel: false,
            notes: "first line\nsecond line\u{1}".into(),
            activities: vec![Activity {
                time: "09:00".into(),
                what: "Meiji Jingū".into(),
                cost: Money { amount: 500.0, yen: true },
                done: true,
                ..Activity::default()
            }],
        },
    );
    trip
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> &'static Path {
        Path::new("no-screenshots")
    }

    #[test]
    fn ideas_keep_their_position() {
        let page = IdeaPage {
            uid: 0,
            title: "Food <3".into(),
            items: vec![crate::model::Item {
                id: 1,
                x: 100.0,
                y: 40.0,
                width: 320.0,
                content: Content::Text("ramen\nsushi".into()),
            }],
        };
        let xml = ideas_to_onenote_xml(&page, none());
        assert!(xml.contains("Food &lt;3"));
        assert!(xml.contains("<one:Position x=\"111.0\" y=\"116.0\"/>"));
        assert!(xml.contains("ramen") && xml.contains("sushi"));
    }

    #[test]
    fn the_route_map_is_included_when_given() {
        let trip = sample_trip();
        assert!(to_html(&trip, none(), Some(b"png")).contains("data:image/png;base64,cG5n"));
        assert!(to_onenote_xml(&trip, none(), Some(b"png")).contains("<one:Data>cG5n</one:Data>"));
    }

    #[test]
    fn planned_activities_bring_their_description_and_pictures() {
        let mut trip = sample_trip();
        trip.wishes.push(crate::model::Wish {
            title: "Shrine".into(),
            description: "Go early".into(),
            screenshots: vec!["gate.png".into()],
            uid: 7,
            ..Default::default()
        });
        trip.schedule(7, trip.plan.start);
        let none = Path::new("no-screenshots");
        for out in [
            to_html(&trip, none, None),
            to_onenote_xml(&trip, none, None),
            crate::report::render(&trip, none, None),
        ] {
            let at = |part: &str| out.find(part).unwrap_or_else(|| panic!("no {part}"));
            assert!(at("Shrine") < at("Go early") && at("Go early") < at("gate.png"));
        }
    }

    #[test]
    fn screenshots_are_embedded() {
        let dir = std::env::temp_dir().join(format!("jp-shots-{}", std::process::id()));
        let name = crate::shots::store(&dir, 1200, 2, vec![255; 1200 * 2 * 4]).unwrap();
        let mut trip = sample_trip();
        trip.plan.hotels[0].screenshots.push(name);
        let (html, xml) = (to_html(&trip, &dir, None), to_onenote_xml(&trip, &dir, None));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(html.contains("data:image/png;base64,"));
        assert!(xml.contains("<one:Size width=\"600.0\" height=\"1.0\""));
    }

    #[test]
    fn user_text_is_escaped() {
        let trip = sample_trip();
        for out in [to_html(&trip, none(), None), to_onenote_xml(&trip, none(), None)] {
            assert!(!out.contains("Proposals compared"));
            assert!(out.contains("Ryokan &lt;Sakura&gt; &amp; Co ]]&gt;"));
            assert!(out.contains("first line<br>second line"));
            assert!(!out.contains('\u{1}'));
            assert!(out.contains("Shinkansen Tokyo → Kyoto"));
            assert!(out.contains("Meiji Jingū") && out.contains("¥500"));
        }
    }

    #[test]
    fn activities_become_onenote_checkboxes() {
        let xml = to_onenote_xml(&sample_trip(), none(), None);
        assert!(xml.contains("<one:Tag index=\"0\" completed=\"true\"/>"));
    }

    #[test]
    fn several_proposals_are_compared() {
        let mut trip = sample_trip();
        let copy = trip.plan.moved_to(jiff::civil::date(2027, 5, 17), jiff::civil::date(2027, 5, 31));
        trip.add_proposal(copy);
        assert!(to_html(&trip, none(), None).contains("Proposals compared"));
    }
}
