//! Addresses that open a place or a journey in Google Maps (the app on a phone,
//! the website on a PC).

/// Opens a link in the browser, or in the app a phone has for it.
pub fn open(ui: &eframe::egui::Ui, url: &str) {
    #[cfg(not(target_os = "android"))]
    ui.ctx().open_url(eframe::egui::OpenUrl::new_tab(url));
    #[cfg(target_os = "android")]
    {
        let _ = ui;
        crate::android::command("openUrl", url);
    }
}

/// Percent-encodes everything that is not plainly safe in a query.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The non-empty parts, comma separated.
pub fn query(parts: &[&str]) -> String {
    let parts: Vec<&str> = parts.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
    parts.join(", ")
}

pub fn place(query: &str) -> String {
    format!("https://www.google.com/maps/search/?api=1&query={}", encode(query))
}

/// Directions by public transport.
pub fn journey(from: &str, to: &str) -> String {
    format!(
        "https://www.google.com/maps/dir/?api=1&origin={}&destination={}&travelmode=transit",
        encode(from.trim()),
        encode(to.trim())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_encoded() {
        assert!(place("Fish & chips 京").ends_with("query=Fish%20%26%20chips%20%E4%BA%AC"));
        assert_eq!(query(&["Inn", " ", "Kyoto "]), "Inn, Kyoto");
    }
}
