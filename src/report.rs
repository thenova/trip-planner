//! The "Save as HTML file" page: a self-contained, printable travel dossier.
//! (The plainer HTML in `export` is what gets pasted into OneNote.)

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::export::{esc, load_picture};
use crate::model::{DayKind, Money, Trip, short_date};

const STYLE: &str = r#"
:root { --ink:#1c2333; --muted:#6b7285; --line:#e6e3dc; --paper:#fff; --bg:#f4f2ed; --accent:#b7372b; --navy:#1d2a4a; }
* { box-sizing:border-box; }
body { margin:0; background:var(--bg); color:var(--ink); font:15px/1.55 "Segoe UI",system-ui,-apple-system,Roboto,Helvetica,Arial,sans-serif; }
.page { max-width:960px; margin:0 auto; padding:32px 20px 48px; }
header { background:linear-gradient(135deg,#1d2a4a,#2d3f6b); color:#fff; border-radius:14px; padding:40px 44px; position:relative; overflow:hidden; }
header::after { content:""; position:absolute; width:230px; height:230px; right:-50px; top:-60px; border-radius:50%; background:var(--accent); opacity:.9; }
header > * { position:relative; z-index:1; }
.kicker { text-transform:uppercase; letter-spacing:.2em; font-size:12px; opacity:.75; margin:0 0 6px; }
h1 { font:600 38px/1.15 Georgia,"Times New Roman",serif; margin:0 0 10px; }
header p.sub { margin:0; opacity:.9; font-size:17px; }
.stats { display:grid; grid-template-columns:repeat(auto-fit,minmax(170px,1fr)); gap:12px; margin:16px 0 0; }
.stat { background:var(--paper); border:1px solid var(--line); border-radius:12px; padding:14px 18px; }
.stat b { display:block; font-size:22px; font-weight:600; color:var(--navy); }
.stat span { color:var(--muted); font-size:12px; text-transform:uppercase; letter-spacing:.08em; }
nav { margin:20px 0 0; display:flex; flex-wrap:wrap; gap:8px; }
nav a { text-decoration:none; color:var(--navy); background:var(--paper); border:1px solid var(--line); border-radius:999px; padding:4px 14px; font-size:13px; }
h2 { font:600 23px Georgia,"Times New Roman",serif; color:var(--navy); margin:38px 0 14px; padding-bottom:8px; border-bottom:2px solid var(--navy); break-after:avoid; }
.card { background:var(--paper); border:1px solid var(--line); border-radius:12px; padding:18px 22px; margin:0 0 12px; break-inside:avoid; }
.row { display:flex; justify-content:space-between; gap:16px; flex-wrap:wrap; align-items:flex-start; }
.title { font-size:18px; font-weight:600; }
.muted { color:var(--muted); }
.price { font-weight:600; font-size:17px; text-align:right; }
.badge { display:inline-block; border-radius:999px; padding:1px 10px; font-size:12px; font-weight:600; background:#fdf0d5; color:#8a5a00; }
.badge.ok { background:#e2f2e6; color:#1d6b35; }
.callout { background:#fff8e8; border:1px solid #f0dca6; border-left:5px solid #d99a1b; border-radius:10px; padding:12px 20px; margin-top:22px; break-inside:avoid; }
.callout ul { margin:6px 0 0; padding-left:18px; }
table { width:100%; border-collapse:collapse; background:var(--paper); border:1px solid var(--line); font-size:14px; }
th { text-align:left; background:var(--navy); color:#fff; font-weight:600; font-size:12px; letter-spacing:.05em; text-transform:uppercase; }
th,td { padding:9px 12px; vertical-align:top; }
td { border-top:1px solid var(--line); }
tbody tr:nth-child(even) td { background:#faf9f6; }
tr { break-inside:avoid; }
.num { text-align:right; white-space:nowrap; }
tr.total td { font-weight:700; border-top:2px solid var(--navy); }
.bar { height:7px; border-radius:4px; background:var(--accent); margin-top:6px; }
.moving { --kind:#8052be; } .city { --kind:#2f8f56; } .daytrip { --kind:#2b6cc4; }
.card.day.kind { border-left:7px solid var(--kind); background-image:linear-gradient(color-mix(in srgb,var(--kind) 13%,transparent),color-mix(in srgb,var(--kind) 13%,transparent)); }
.kind .date b { color:var(--kind); }
.legend { display:flex; gap:18px; font-size:13px; margin:0 0 10px; }
.legend i { display:inline-block; width:12px; height:12px; border-radius:3px; background:var(--kind); margin-right:6px; }
.day { display:grid; grid-template-columns:86px 1fr; gap:18px; }
.date { text-align:center; border-right:1px solid var(--line); padding-right:14px; }
.date small { display:block; text-transform:uppercase; letter-spacing:.1em; color:var(--muted); font-size:11px; }
.date b { display:block; font:600 32px Georgia,serif; color:var(--accent); }
.timeline { list-style:none; margin:10px 0 0; padding:0; }
.timeline li { display:grid; grid-template-columns:54px 1fr auto; gap:10px; padding:6px 0; border-top:1px dashed var(--line); }
.time { font-variant-numeric:tabular-nums; font-weight:600; color:var(--navy); }
.done { text-decoration:line-through; color:var(--muted); }
.tag { font-size:11px; text-transform:uppercase; letter-spacing:.06em; color:var(--accent); font-weight:700; margin-right:6px; }
.checks { columns:2; column-gap:28px; list-style:none; padding:18px 22px; margin:0; }
.checks li { break-inside:avoid; padding:3px 0; }
figure { margin:14px 0 0; break-inside:avoid; }
figure img { max-width:100%; height:auto; border:1px solid var(--line); border-radius:8px; }
footer { margin-top:36px; text-align:center; color:var(--muted); font-size:12px; }
@media (max-width:600px) { header { padding:28px 22px; } .checks { columns:1; } .day { grid-template-columns:62px 1fr; gap:10px; } }
@page { size:A4; margin:12mm; }
@media print {
  * { -webkit-print-color-adjust:exact; print-color-adjust:exact; }
  body { background:#fff; font-size:12px; }
  .page { padding:0; max-width:none; }
  nav { display:none; }
  thead { display:table-header-group; }
}
"#;

/// Overrides for a dark page. Only ever applied on screen, so print stays light.
const DARK: &str = r#"
:root { color-scheme:dark; --ink:#e2e4eb; --muted:#9aa1b4; --line:#343946; --paper:#1c1f28; --bg:#13151b; }
h2 { color:var(--ink); border-bottom-color:#4a5578; }
.stat b, nav a, .time { color:#b9c6ee; }
.date b, .tag { color:#e8776b; }
.kind .date b { color:var(--kind); filter:brightness(1.45); }
tbody tr:nth-child(even) td { background:#222631; }
.callout { background:#2e2718; border-color:#5c4a1c; border-left-color:#d99a1b; }
.badge { background:#46370f; color:#f2cd74; }
.badge.ok { background:#173a25; color:#8fd6a6; }
tr.total td { border-top-color:#4a5578; }
"#;

/// The page's style sheet, following the app's appearance setting.
fn style(dark: Option<bool>) -> String {
    match dark {
        Some(false) => STYLE.to_string(),
        Some(true) => format!("{STYLE}@media screen {{{DARK}}}\n"),
        // "Follow Windows": whatever the reader's system uses.
        None => format!("{STYLE}@media screen and (prefers-color-scheme:dark) {{{DARK}}}\n"),
    }
}

/// 12345.6 → "12,346"
fn thousands(v: f64) -> String {
    let digits = format!("{:.0}", v.abs());
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    let sign = if v < 0.0 && digits != "0" { "-" } else { "" };
    format!("{sign}{out}")
}

fn home(trip: &Trip, v: f64) -> String {
    format!("{} {}", thousands(v), esc(&trip.home_currency))
}

fn price(trip: &Trip, m: &Money) -> String {
    if m.amount == 0.0 {
        String::new()
    } else if m.yen {
        format!("¥{}", thousands(m.amount))
    } else {
        home(trip, m.amount)
    }
}

fn price_each(trip: &Trip, m: &Money, per_person: bool) -> String {
    let text = price(trip, m);
    if per_person && !text.is_empty() {
        text + " <span class=\"muted\">per person</span>"
    } else {
        text
    }
}

fn css_class(kind: DayKind) -> &'static str {
    match kind {
        DayKind::Moving => "moving",
        DayKind::DayTrip => "daytrip",
        DayKind::City => "city",
    }
}

fn badge(booked: bool) -> &'static str {
    if booked {
        "<span class=\"badge ok\">Booked</span>"
    } else {
        "<span class=\"badge\">To book</span>"
    }
}

/// Escaped, non-empty parts joined with a dot.
fn facts(parts: &[&str]) -> String {
    parts
        .iter()
        .filter(|p| !p.trim().is_empty())
        .map(|p| esc(p))
        .collect::<Vec<_>>()
        .join(" · ")
}

fn figures(shots: &Path, names: &[String]) -> String {
    names
        .iter()
        .map(|name| match load_picture(shots, name) {
            Some((data, w, h)) => format!(
                "<figure><img src=\"data:image/png;base64,{data}\" width=\"{w:.0}\" height=\"{h:.0}\" alt=\"Screenshot\"></figure>"
            ),
            None => format!("<p class=\"muted\">Screenshot missing: {}</p>", esc(name)),
        })
        .collect()
}

fn time_key(t: &str) -> (bool, String) {
    let t = t.trim();
    (t.is_empty(), format!("{t:0>5}"))
}

pub fn render(trip: &Trip, shots: &Path, map: Option<&[u8]>) -> String {
    let plan = &trip.plan;
    let totals = trip.totals();
    let total = totals.total();
    let travellers = trip.travellers.max(1);
    let mut sections: Vec<(&str, &str, String)> = Vec::new();

    if !plan.flights.is_empty() {
        let mut s = String::new();
        for f in &plan.flights {
            let when = |d, t: &str| format!("{} {}", short_date(d), esc(t));
            let back = if f.round_trip {
                format!(
                    "<div>Back {} → {}: departs <b>{}</b> &nbsp; arrives <b>{}</b> {}</div>",
                    esc(&f.to),
                    esc(&f.from),
                    when(f.return_date, &f.return_time),
                    when(f.return_arrive_date, &f.return_arrive_time),
                    esc(&f.return_number),
                )
            } else {
                String::new()
            };
            s += &format!(
                "<div class=\"card\"><div class=\"row\"><div><div class=\"title\">{} {} {}</div>\
                 <div>Departs <b>{}</b> &nbsp; Arrives <b>{}</b></div>{back}<div class=\"muted\">{}</div></div>\
                 <div class=\"price\">{}<br>{}</div></div>{}</div>\n",
                esc(&f.from),
                if f.round_trip { "⇄" } else { "→" },
                esc(&f.to),
                when(f.depart_date, &f.depart_time),
                when(f.arrive_date, &f.arrive_time),
                facts(&[&f.airline, &f.number, &prefixed("Ref ", &f.booking_ref)]),
                price_each(trip, &f.price, f.per_person),
                badge(f.booked),
                figures(shots, &f.screenshots),
            );
        }
        sections.push(("flights", "Flights", s));
    }

    if !plan.hotels.is_empty() {
        let mut hotels: Vec<_> = plan.hotels.iter().collect();
        hotels.sort_by_key(|h| h.check_in);
        let mut s = String::new();
        for h in hotels {
            let nights = (h.check_out - h.check_in).get_days().max(0);
            s += &format!(
                "<div class=\"card\"><div class=\"row\"><div><div class=\"title\">{}</div>\
                 <div>{} → {} <span class=\"muted\">({nights} night{})</span></div>\
                 <div class=\"muted\">{}</div><div>{}</div></div>\
                 <div class=\"price\">{}<br>{}</div></div>{}</div>\n",
                esc(&h.name),
                short_date(h.check_in),
                short_date(h.check_out),
                if nights == 1 { "" } else { "s" },
                facts(&[&h.city, &h.address, &prefixed("Ref ", &h.booking_ref)]),
                esc(&h.notes),
                price_each(trip, &h.price, h.per_person),
                badge(h.booked),
                figures(shots, &h.screenshots),
            );
        }
        sections.push(("hotels", "Hotels", s));
    }

    if !plan.transport.is_empty() {
        let mut legs: Vec<_> = plan.transport.iter().collect();
        legs.sort_by_key(|l| (l.date, time_key(&l.time)));
        let mut s = String::from(
            "<table><thead><tr><th>When</th><th>Route</th><th>Details</th><th class=\"num\">Price</th><th>Status</th></tr></thead><tbody>\n",
        );
        for l in &legs {
            s += &format!(
                "<tr><td>{} {}</td><td><span class=\"tag\">{}</span><br>{} → {}</td><td>{}</td><td class=\"num\">{}</td><td>{}</td></tr>\n",
                short_date(l.date),
                esc(&l.time),
                l.mode.name(),
                esc(&l.from),
                esc(&l.to),
                facts(&[&l.details, &prefixed("Ref ", &l.booking_ref)]),
                price(trip, &l.price),
                badge(l.booked),
            );
        }
        s += "</tbody></table>\n";
        for l in &legs {
            if !l.screenshots.is_empty() {
                s += &format!(
                    "<div class=\"card\"><b>{} {} → {}</b>{}</div>\n",
                    l.mode.name(),
                    esc(&l.from),
                    esc(&l.to),
                    figures(shots, &l.screenshots),
                );
            }
        }
        sections.push(("transport", "Transport", s));
    }

    let stops = plan.stops();
    if !stops.is_empty() {
        let mut s = String::from("<div class=\"card\">");
        if let Some(png) = map {
            s += &format!(
                "<figure style=\"margin:0\"><img src=\"data:image/png;base64,{}\" alt=\"Route map\"></figure>\
                 <div class=\"muted\" style=\"font-size:12px\">Map © OpenStreetMap contributors</div>",
                STANDARD.encode(png)
            );
        }
        s += "<ol>";
        for stop in &stops {
            s += &format!(
                "<li><b>{}</b> <span class=\"muted\">{}</span></li>",
                esc(&stop.name),
                stop.dates()
            );
        }
        s += "</ol>";
        for t in plan.daytrips() {
            let from = t.base.map(|b| format!(" from {}", esc(&b))).unwrap_or_default();
            s += &format!(
                "<div><span class=\"tag\">Day trip</span>{}: {}{from}</div>",
                short_date(t.date),
                esc(&t.to)
            );
        }
        s += "</div>\n";
        sections.push(("route", "Route", s));
    }

    let mut s = String::from("<div class=\"legend\">");
    for kind in DayKind::ALL {
        s += &format!("<span class=\"{}\"><i></i>{}</span>", css_class(kind), kind.name());
    }
    s += "</div>";
    let trip_dates = plan.dates();
    for d in plan.planner_dates() {
        let day = plan.days.get(&d).cloned().unwrap_or_default();
        let number = match trip_dates.iter().position(|x| *x == d) {
            Some(i) => format!("Day {}", i + 1),
            None => "Outside trip dates".to_string(),
        };
        // Journeys and activities share one timeline.
        let mut items: Vec<((bool, String), String)> = Vec::new();
        for i in plan.legs_on(d) {
            let l = &plan.transport[i];
            items.push((
                time_key(&l.time),
                format!(
                    "<li><span class=\"time\">{}</span><span><span class=\"tag\">{}</span>{} → {}</span><span></span></li>",
                    esc(&l.time),
                    l.mode.name(),
                    esc(&l.from),
                    esc(&l.to),
                ),
            ));
        }
        for a in &day.activities {
            let place = if a.place.is_empty() {
                String::new()
            } else {
                format!(" <span class=\"muted\">@ {}</span>", esc(&a.place))
            };
            items.push((
                time_key(&a.time),
                format!(
                    "<li><span class=\"time\">{}</span><span{}>{}{place}</span><span class=\"muted\">{}</span></li>",
                    esc(&a.time),
                    if a.done { " class=\"done\"" } else { "" },
                    esc(&a.what),
                    price(trip, &a.cost),
                ),
            ));
        }
        items.sort_by(|a, b| a.0.cmp(&b.0));

        let city = plan.day_label(d);
        s += &format!(
            "<div class=\"card day{}\"><div class=\"date\"><small>{}</small><b>{}</b><small>{}</small></div><div>\
             <div class=\"row\"><span class=\"title\">{}</span><span class=\"muted\">{number}</span></div>",
            plan.day_kind(d).map_or_else(String::new, |k| format!(" kind {}", css_class(k))),
            d.strftime("%a"),
            d.day(),
            d.strftime("%b"),
            esc(&city),
        );
        if day.travel {
            s += "<span class=\"tag\">Travel</span>";
        }
        if let Some(h) = plan.hotel_on(d) {
            s += &format!("<div class=\"muted\">Staying at {}</div>", esc(&h.name));
        }
        if !items.is_empty() {
            s += "<ul class=\"timeline\">";
            s.extend(items.into_iter().map(|(_, li)| li));
            s += "</ul>";
        }
        if !day.notes.trim().is_empty() {
            s += &format!("<p>{}</p>", esc(day.notes.trim()));
        }
        s += "</div></div>\n";
    }
    sections.push(("itinerary", "Itinerary", s));

    let mut s = String::from("<table><thead><tr><th>Category</th><th class=\"num\">Amount</th></tr></thead><tbody>\n");
    let categories = [
        ("Flights", totals.flights),
        ("Hotels", totals.hotels),
        ("Transport", totals.transport),
        ("Activities", totals.activities),
        ("Other", totals.other),
    ];
    let largest = categories.iter().map(|c| c.1).fold(0.0, f64::max);
    for (name, value) in categories {
        let width = if largest > 0.0 { value / largest * 100.0 } else { 0.0 };
        s += &format!(
            "<tr><td>{name}<div class=\"bar\" style=\"width:{width:.0}%\"></div></td><td class=\"num\">{}</td></tr>\n",
            home(trip, value)
        );
    }
    s += &format!("<tr class=\"total\"><td>Total</td><td class=\"num\">{}</td></tr></tbody></table>\n", home(trip, total));
    if !plan.expenses.is_empty() {
        s += "<p></p><table><thead><tr><th>Other costs</th><th class=\"num\">Price</th></tr></thead><tbody>\n";
        for e in &plan.expenses {
            s += &format!("<tr><td>{}</td><td class=\"num\">{}</td></tr>\n", esc(&e.what), price(trip, &e.price));
        }
        s += "</tbody></table>\n";
    }
    s += &format!(
        "<p class=\"muted\">Yen converted at ¥{} per {}.</p>\n",
        trip.yen_per_home,
        esc(&trip.home_currency)
    );
    sections.push(("budget", "Budget", s));

    if !trip.others.is_empty() {
        let mut s = String::from(
            "<table><thead><tr><th>Dates</th><th class=\"num\">Nights</th><th class=\"num\">Flights</th>\
             <th class=\"num\">Hotels</th><th class=\"num\">Transport</th><th class=\"num\">Total</th></tr></thead><tbody>\n",
        );
        for (other, p) in trip.proposals() {
            let t = trip.totals_of(p);
            let mark = if other.is_none() { " <span class=\"badge ok\">This plan</span>" } else { "" };
            s += &format!(
                "<tr><td>{}{mark}</td><td class=\"num\">{}</td><td class=\"num\">{}</td><td class=\"num\">{}</td><td class=\"num\">{}</td><td class=\"num\"><b>{}</b></td></tr>\n",
                esc(&p.title()),
                p.nights(),
                home(trip, t.flights),
                home(trip, t.hotels),
                home(trip, t.transport),
                home(trip, t.total()),
            );
        }
        s += "</tbody></table>\n";
        sections.push(("proposals", "Proposals compared", s));
    }

    for (id, title, list) in [("checklist", "Checklist", &trip.checklist), ("packing", "Packing list", &trip.packing)] {
        if list.is_empty() {
            continue;
        }
        let mut s = String::from("<div class=\"card\" style=\"padding:0\"><ul class=\"checks\">");
        for t in list {
            let (mark, class) = if t.done { ('☑', " class=\"done\"") } else { ('☐', "") };
            s += &format!("<li{class}>{mark} {}</li>", esc(&t.text));
        }
        s += "</ul></div>\n";
        sections.push((id, title, s));
    }

    // ---- assemble
    let label = if plan.label.trim().is_empty() {
        "Travel plan".to_string()
    } else {
        esc(plan.label.trim())
    };
    let mut h = format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>{name} – {range}</title><style>{style}</style></head>\n<body><div class=\"page\">\n\
         <header><p class=\"kicker\">{label}</p><h1>{name}</h1>\
         <p class=\"sub\">{range} {year} · {travellers} traveller{s}</p></header>\n",
        name = esc(&trip.name),
        range = plan.range(),
        style = style(trip.dark),
        year = plan.end.year(),
        s = if travellers == 1 { "" } else { "s" },
    );
    let mut stats = vec![
        (plan.nights().to_string(), "Nights"),
        (home(trip, total), "Estimated total"),
        (home(trip, total / f64::from(travellers)), "Per traveller"),
    ];
    if trip.budget > 0.0 {
        let left = trip.budget - total;
        let caption = if left >= 0.0 { "Budget left" } else { "Over budget" };
        stats.push((home(trip, left.abs()), caption));
    }
    h += "<div class=\"stats\">";
    for (value, caption) in stats {
        h += &format!("<div class=\"stat\"><b>{value}</b><span>{caption}</span></div>");
    }
    h += "</div>\n<nav>";
    for (id, heading, _) in &sections {
        h += &format!("<a href=\"#{id}\">{heading}</a>");
    }
    h += "</nav>\n";

    let warnings = plan.warnings();
    if !warnings.is_empty() {
        h += "<div class=\"callout\"><b>Still to sort out</b><ul>";
        for w in warnings {
            h += &format!("<li>{}</li>", esc(&w));
        }
        h += "</ul></div>\n";
    }
    if !plan.notes.trim().is_empty() {
        h += &format!("<h2>Notes</h2><div class=\"card\">{}</div>\n", esc(plan.notes.trim()));
    }
    for (id, heading, body) in sections {
        h += &format!("<section id=\"{id}\"><h2>{heading}</h2>\n{body}</section>\n");
    }
    h += &format!(
        "<footer>Prepared {}</footer>\n</div></body></html>\n",
        jiff::ZonedDateTime::now().strftime("%-d %B %Y")
    );
    h
}

fn prefixed(prefix: &str, value: &str) -> String {
    if value.is_empty() {
        String::new()
    } else {
        format!("{prefix}{value}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_is_escaped_and_complete() {
        let html = render(&crate::export::sample_trip(), Path::new("no-screenshots"), None);
        assert!(html.contains("Ryokan &lt;Sakura&gt; &amp; Co"));
        assert!(!html.contains("<Sakura>"));
        for part in ["id=\"flights\"", "id=\"itinerary\"", "id=\"budget\"", "Meiji Jingū", "Shinkansen"] {
            assert!(html.contains(part), "{part}");
        }
    }

    #[test]
    fn page_follows_the_appearance_setting() {
        assert!(!style(Some(false)).contains("color-scheme:dark"));
        assert!(style(Some(true)).contains("@media screen {"));
        assert!(style(None).contains("prefers-color-scheme:dark"));
    }

    #[test]
    fn amounts_get_separators() {
        assert_eq!(thousands(1234567.4), "1,234,567");
        assert_eq!(thousands(-950.0), "-950");
        assert_eq!(thousands(-0.2), "0");
    }
}
