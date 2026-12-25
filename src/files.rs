//! Tickets and other documents kept with a booking. They are copied into a
//! folder next to the trip file; the trip only keeps the stored names.

use std::path::{Path, PathBuf};

/// Kinds of file that are safe to hand to the system to open. A shared plan
/// must not be able to bring along something that runs.
pub const KINDS: [&str; 14] = [
    "pdf", "png", "jpg", "jpeg", "gif", "webp", "heic", "txt", "pkpass", "eml", "msg", "docx", "xlsx", "ics",
];

const LARGEST: u64 = 15 * 1024 * 1024;

pub fn folder(screenshots: &Path) -> PathBuf {
    screenshots.with_file_name("attachments")
}

fn allowed(c: char) -> bool {
    c.is_alphanumeric() || " -_.()~".contains(c)
}

/// Whether a name from a save file may be used as a file name here.
pub fn safe_name(name: &str) -> bool {
    let kind = name.rsplit_once('.').map(|(_, k)| k.to_ascii_lowercase());
    !name.starts_with('.')
        && name.len() <= 200
        && name.chars().all(allowed)
        && kind.is_some_and(|k| KINDS.contains(&k.as_str()))
}

/// The name as the user knows it, without what makes it unique.
pub fn title(stored: &str) -> &str {
    stored.split_once('~').map_or(stored, |(_, name)| name)
}

/// Copies `source`, known to the user as `name`, into `dir`.
pub fn store(dir: &Path, source: &Path, name: &str) -> Result<String, String> {
    let tidy: String = name.chars().map(|c| if allowed(c) && c != '~' { c } else { '_' }).collect();
    // Keep the end, where the kind of file is.
    let skip = tidy.chars().count().saturating_sub(60);
    let tidy: String = tidy.chars().skip(skip).collect();
    let stored = format!("{:x}~{tidy}", crate::model::new_id());
    if !safe_name(&stored) {
        return Err(format!("{name} cannot be attached. Use a PDF, picture or document."));
    }
    let size = std::fs::metadata(source).map_err(|e| e.to_string())?.len();
    if size > LARGEST {
        return Err(format!("{name} is larger than 15 MB."));
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::copy(source, dir.join(&stored)).map_err(|e| format!("Could not copy {name}: {e}"))?;
    Ok(stored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_documents_are_accepted() {
        for name in ["run.exe", "a.bat", "../x.pdf", "a\\b.pdf", ".pdf", "noextension"] {
            assert!(!safe_name(name), "{name}");
        }
        assert!(safe_name("1f~Ticket (2) 京都.PDF"));
        assert_eq!(title("1f~Ticket.pdf"), "Ticket.pdf");
    }
}
