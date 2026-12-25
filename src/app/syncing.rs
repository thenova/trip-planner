//! When to sync with the shared file, and the cards for sync and calendar.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, Ui};

use super::App;
use crate::model::{self, Trip};
use crate::sync::{self, Link, Outcome};
use crate::{calendar, savefile, theme};

/// Quiet time after an edit before it is sent.
const SETTLE: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(60);

pub struct Syncing {
    store: PathBuf,
    link: Option<Link>,
    /// The first sync found a different plan in the file: the user decides.
    choice: Option<Box<Trip>>,
    /// Sync at the next quiet moment.
    due: bool,
    last_edit: Instant,
    next_check: Instant,
    retry_after: Option<Instant>,
    /// When the shared file last changed, as far as we know.
    #[cfg(not(target_os = "android"))]
    seen: Option<std::time::SystemTime>,
    /// Android reads and writes in the background.
    #[cfg(target_os = "android")]
    busy: Option<Instant>,
    #[cfg(target_os = "android")]
    writing: Option<Box<Trip>>,
    note: String,
}

impl Syncing {
    pub fn new(data_file: &Path) -> Self {
        let store = sync::link_path(data_file);
        Syncing {
            link: Link::load(&store),
            store,
            choice: None,
            due: true,
            last_edit: Instant::now(),
            next_check: Instant::now(),
            retry_after: None,
            #[cfg(not(target_os = "android"))]
            seen: None,
            #[cfg(target_os = "android")]
            busy: None,
            #[cfg(target_os = "android")]
            writing: None,
            note: String::new(),
        }
    }

    pub fn edited(&mut self) {
        self.last_edit = Instant::now();
    }

    #[cfg(target_os = "android")]
    pub fn soon(&mut self) {
        self.due = true;
        self.retry_after = None;
    }
}

impl App {
    fn sync_fail(&mut self, message: String) {
        self.sync.note = message.clone();
        self.status = message;
        self.sync.retry_after = Some(Instant::now() + RETRY);
    }

    fn link_to(&mut self, file: String) {
        self.sync.link = Some(Link { file, base: None });
        self.sync.choice = None;
        self.sync.retry_after = None;
        self.store_link();
        self.sync_now();
    }

    fn store_link(&mut self) {
        let Some(link) = &self.sync.link else { return };
        if let Err(e) = link.save(&self.sync.store) {
            self.status = format!("Could not remember the sync state: {e}");
        }
    }

    fn unlink(&mut self) {
        self.sync.link = None;
        self.sync.choice = None;
        self.sync.note.clear();
        let _ = std::fs::remove_file(&self.sync.store);
    }

    /// Both sides now hold `trip`.
    fn agreed(&mut self, trip: Trip) {
        if let Some(link) = &mut self.sync.link {
            link.base = Some(trip);
        }
        self.store_link();
        self.sync.retry_after = None;
        self.sync.note = format!("Last synced {}.", jiff::ZonedDateTime::now().strftime("%H:%M"));
    }

    /// Takes over a plan that came from the shared file.
    fn take_over(&mut self, mut trip: Trip) {
        trip.dark = self.trip.dark;
        trip.onenote_section = self.trip.onenote_section.clone();
        if !sync::same(&trip, &self.trip) {
            let backup = self.path.with_file_name("trip.before-sync.json");
            if let Err(e) = model::save(&backup, &self.trip) {
                self.sync_fail(format!("Not synced: the current plan could not be backed up ({e})."));
                return;
            }
            self.forget_undo();
            self.trip = trip;
            self.confirm_delete = None;
            self.save_if_changed();
        }
    }

    /// Combines what the file holds with this device's plan.
    fn combine(&mut self, theirs: Option<Trip>) {
        self.trip.assign_ids();
        let base = self.sync.link.as_ref().and_then(|l| l.base.clone());
        match sync::step(base.as_ref(), &self.trip, theirs.clone()) {
            Err(e) => self.sync_fail(e),
            Ok(Outcome::Choose { theirs }) => self.sync.choice = Some(theirs),
            Ok(Outcome::Done { trip, write, clashes }) => {
                if clashes > 0
                    && let Some(theirs) = &theirs
                {
                    let stamp = jiff::ZonedDateTime::now().strftime("%Y%m%d-%H%M%S");
                    let backup = self.path.with_file_name(format!("trip.other-device-{stamp}.json"));
                    if let Err(e) = model::save(&backup, theirs) {
                        self.sync_fail(format!("Not synced: {e}"));
                        return;
                    }
                    self.status = format!(
                        "{clashes} thing(s) were changed on both devices; this device's version was kept. The other is in {}",
                        backup.display()
                    );
                }
                self.take_over((*trip).clone());
                if write {
                    self.send(*trip);
                } else {
                    self.agreed(*trip);
                }
            }
        }
    }

    /// The answer to "which plan should the two devices share?".
    fn choose(&mut self, use_theirs: bool) {
        let Some(theirs) = self.sync.choice.take() else { return };
        self.trip.assign_ids();
        if use_theirs {
            self.take_over((*theirs).clone());
            self.agreed(*theirs);
        } else {
            self.send(self.trip.clone());
        }
    }

    #[cfg(not(target_os = "android"))]
    pub(super) fn sync_now(&mut self) {
        let Some(file) = self.sync.link.as_ref().map(|l| PathBuf::from(&l.file)) else { return };
        if self.sync.choice.is_some() || !self.can_save {
            return;
        }
        self.sync.due = false;
        self.sync.seen = modified(&file);
        let synced_before = self.sync.link.as_ref().is_some_and(|l| l.base.is_some());
        let theirs = match std::fs::metadata(&file) {
            Ok(m) if m.len() > 0 => match savefile::read(&file, self.gallery.dir()) {
                Ok(trip) => Some(trip),
                Err(e) => return self.sync_fail(format!("Could not sync: {e}")),
            },
            // An emptied file is probably still on its way; do not write over it.
            Ok(_) if synced_before => return self.sync_fail("Could not sync: the shared file is empty.".into()),
            Ok(_) => None,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return self.sync_fail(format!("Could not sync: {e}")),
        };
        self.combine(theirs);
    }

    #[cfg(not(target_os = "android"))]
    fn send(&mut self, trip: Trip) {
        let Some(file) = self.sync.link.as_ref().map(|l| PathBuf::from(&l.file)) else { return };
        // Written beside it first, so that a half-written file is never shared.
        let tmp = file.with_extension("jplan-new");
        let written = savefile::write(&tmp, &trip, self.gallery.dir())
            .and_then(|_| std::fs::rename(&tmp, &file).map_err(|e| e.to_string()));
        match written {
            Ok(()) => {
                self.sync.seen = modified(&file);
                self.agreed(trip);
            }
            Err(e) => self.sync_fail(format!("Could not write the shared file: {e}")),
        }
    }

    #[cfg(target_os = "android")]
    pub(super) fn sync_now(&mut self) {
        let Some(uri) = self.sync.link.as_ref().map(|l| l.file.clone()) else { return };
        if self.sync.choice.is_some() || !self.can_save {
            return;
        }
        self.sync.due = false;
        self.sync.busy = Some(Instant::now());
        crate::android::command("syncRead", &uri);
    }

    #[cfg(target_os = "android")]
    pub(super) fn sync_picked(&mut self, uri: String) {
        self.link_to(uri);
    }

    /// The copy of the shared file Android made; `None` if it was empty.
    #[cfg(target_os = "android")]
    pub(super) fn sync_read(&mut self, result: Result<Option<PathBuf>, String>) {
        self.sync.busy = None;
        let synced_before = self.sync.link.as_ref().is_some_and(|l| l.base.is_some());
        let theirs = match result {
            Ok(Some(file)) => match savefile::read(&file, self.gallery.dir()) {
                Ok(trip) => Some(trip),
                Err(e) => return self.sync_fail(format!("Could not sync: {e}")),
            },
            Ok(None) if synced_before => return self.sync_fail("Could not sync: the shared file is empty.".into()),
            Ok(None) => None,
            Err(e) => return self.sync_fail(format!("Could not sync: {e}")),
        };
        self.combine(theirs);
    }

    #[cfg(target_os = "android")]
    fn send(&mut self, trip: Trip) {
        let Some(uri) = self.sync.link.as_ref().map(|l| l.file.clone()) else { return };
        let file = crate::android::cache_file("sync-out.jplan");
        match savefile::write(&file, &trip, self.gallery.dir()) {
            Ok(_) => {
                self.sync.writing = Some(Box::new(trip));
                self.sync.busy = Some(Instant::now());
                crate::android::command("syncWrite", &format!("{uri}\n{}", file.display()));
            }
            Err(e) => self.sync_fail(format!("Could not sync: {e}")),
        }
    }

    #[cfg(target_os = "android")]
    pub(super) fn sync_written(&mut self, error: String) {
        self.sync.busy = None;
        match self.sync.writing.take() {
            Some(trip) if error.is_empty() => self.agreed(*trip),
            _ => self.sync_fail(format!("Could not write the shared file: {error}")),
        }
    }

    /// Syncs by itself: at the start, when the file changes and after edits.
    pub(super) fn sync_tick(&mut self, ctx: &egui::Context) {
        self.choice_window(ctx);
        if self.sync.link.is_none() || self.sync.choice.is_some() {
            return;
        }
        ctx.request_repaint_after(Duration::from_secs(3));
        #[cfg(target_os = "android")]
        if self.sync.busy.is_some_and(|since| since.elapsed() < RETRY) {
            return;
        }
        let now = Instant::now();
        // Not while something is being typed or dragged.
        if now < self.sync.next_check
            || self.sync.retry_after.is_some_and(|t| now < t)
            || ctx.egui_wants_keyboard_input()
            || ctx.input(|i| i.pointer.any_down())
        {
            return;
        }
        self.sync.next_check = now + Duration::from_secs(3);

        #[cfg(not(target_os = "android"))]
        let file_changed = self.sync.link.as_ref().is_some_and(|l| modified(Path::new(&l.file)) != self.sync.seen);
        #[cfg(target_os = "android")]
        let file_changed = false;
        let unsent = self.sync.last_edit.elapsed() >= SETTLE
            && self.sync.link.as_ref().is_some_and(|l| match &l.base {
                Some(base) => !sync::same(base, &self.trip),
                None => false,
            });
        if self.sync.due || file_changed || unsent {
            self.sync_now();
        }
    }

    fn choice_window(&mut self, ctx: &egui::Context) {
        if self.sync.choice.is_none() {
            return;
        }
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("sync_choice")).show(ctx, |ui| {
            ui.set_max_width(360.0);
            ui.label(theme::title("The shared file already has a plan"));
            ui.label("Which one should both devices continue with? This is only asked once.");
            if let Some(theirs) = &self.sync.choice {
                ui.label(RichText::new(format!("In the file: {} · {}", theirs.name, theirs.plan.range())).weak());
            }
            ui.label(RichText::new(format!("On this device: {} · {}", self.trip.name, self.trip.plan.range())).weak());
            if ui.add(theme::primary("Use the plan in the file")).clicked() {
                answer = Some(Some(true));
            }
            if ui.button("Replace it with this device's plan").clicked() {
                answer = Some(Some(false));
            }
            if ui.button("Cancel").clicked() {
                answer = Some(None);
            }
        });
        match answer {
            Some(Some(use_theirs)) => self.choose(use_theirs),
            Some(None) => self.unlink(),
            None => {}
        }
    }

    pub(super) fn sync_card(&mut self, ui: &mut Ui) {
        theme::card(ui, |ui| {
            ui.label(theme::title("Sync between PC and phone"));
            let Some(file) = self.sync.link.as_ref().map(|l| l.file.clone()) else {
                ui.label(RichText::new("Keep one plan on both: put a shared file in OneDrive or Google Drive and point both devices at it. Changes from both are combined.").weak());
                if ui.add(theme::primary("Create a shared file…")).clicked() {
                    self.pick_shared(true);
                }
                if ui.button("Use an existing shared file…").clicked() {
                    self.pick_shared(false);
                }
                return;
            };
            if cfg!(not(target_os = "android")) {
                ui.label(RichText::new(file).small());
            }
            ui.label(RichText::new("Syncs by itself when you open the app and after changes.").weak());
            if !self.sync.note.is_empty() {
                ui.label(&self.sync.note);
            }
            ui.horizontal(|ui| {
                if ui.add(theme::primary("Sync now")).clicked() {
                    self.sync.retry_after = None;
                    self.sync_now();
                }
                if ui.button("Stop syncing").clicked() {
                    self.unlink();
                }
            });
        });
    }

    #[cfg(not(target_os = "android"))]
    fn pick_shared(&mut self, create: bool) {
        let dialog = rfd::FileDialog::new().add_filter("Trip Planner save file", &[savefile::EXTENSION]);
        let picked = if create {
            dialog.set_file_name(format!("japan-trip-shared.{}", savefile::EXTENSION)).save_file()
        } else {
            dialog.pick_file()
        };
        if let Some(file) = picked {
            self.link_to(file.display().to_string());
        }
    }

    #[cfg(target_os = "android")]
    fn pick_shared(&mut self, create: bool) {
        crate::android::command("syncPick", if create { "create" } else { "open" });
    }

    pub(super) fn calendar_card(&mut self, ui: &mut Ui) {
        theme::card(ui, |ui| {
            ui.label(theme::title("Calendar"));
            ui.label(RichText::new("Flights, hotels, transport, activities and booking dates of this proposal, as a calendar file (.ics).").weak());
            #[cfg(not(target_os = "android"))]
            if ui.button("Save calendar file…").clicked()
                && let Some(file) = rfd::FileDialog::new()
                    .add_filter("Calendar file", &["ics"])
                    .set_file_name("trip.ics")
                    .save_file()
            {
                self.status = match std::fs::write(&file, self.ics()) {
                    Ok(()) => format!("Saved to {}. Import it in your calendar.", file.display()),
                    Err(e) => format!("Could not save: {e}"),
                };
            }
            #[cfg(target_os = "android")]
            {
                for (label, command) in [("Open in a calendar app", "openFile"), ("Save calendar file…", "saveAs")] {
                    if ui.button(label).clicked() {
                        let file = crate::android::cache_file("trip.ics");
                        match std::fs::write(&file, self.ics()) {
                            Ok(()) => crate::android::command(command, &file.display().to_string()),
                            Err(e) => self.status = format!("Could not save: {e}"),
                        }
                    }
                }
            }
        });
    }

    fn ics(&mut self) -> String {
        // Ids keep a second import from adding everything twice.
        self.trip.assign_ids();
        calendar::to_ics(&self.trip, &jiff::tz::TimeZone::system(), jiff::Timestamp::now())
    }
}

#[cfg(not(target_os = "android"))]
fn modified(file: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(file).and_then(|m| m.modified()).ok()
}
