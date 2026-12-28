//! Screenshots attached to flights and hotels. They are stored as PNG files in a
//! folder next to the trip file; the trip only keeps the file names.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eframe::egui::{self, TextureHandle, Ui};

use crate::files;

pub fn folder(data_file: &Path) -> PathBuf {
    data_file.with_file_name("screenshots")
}

/// Writes RGBA pixels as a new PNG in `dir` and returns the file name.
pub fn store(dir: &Path, width: usize, height: usize, rgba: Vec<u8>) -> Result<String, String> {
    let picture = image::RgbaImage::from_raw(width as u32, height as u32, rgba)
        .ok_or("The clipboard image is damaged.")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let stamp = jiff::Timestamp::now().as_millisecond();
    let name = (0..)
        .map(|n| format!("shot-{stamp}-{n}.png"))
        .find(|name| !dir.join(name).exists())
        .expect("endless range");
    picture
        .save(dir.join(&name))
        .map_err(|e| format!("Could not save the screenshot: {e}"))?;
    Ok(name)
}

#[cfg(not(target_os = "android"))]
fn paste(dir: &Path) -> Result<String, String> {
    let picture = arboard::Clipboard::new()
        .and_then(|mut c| c.get_image())
        .map_err(|_| "There is no picture on the clipboard. Take one with Win+Shift+S.")?;
    store(dir, picture.width, picture.height, picture.bytes.into_owned())
}

/// Loaded pictures and what is being looked at.
pub struct Gallery {
    dir: PathBuf,
    /// `None` remembers a file that could not be read.
    textures: HashMap<String, Option<TextureHandle>>,
    viewing: Option<String>,
    pub message: Option<String>,
    /// Android picks files in another screen: who asked, and what came back.
    #[cfg(target_os = "android")]
    waiting: Option<egui::Id>,
    #[cfg(target_os = "android")]
    arrived: Option<String>,
}

impl Gallery {
    pub fn new(dir: PathBuf) -> Self {
        Gallery {
            dir,
            textures: HashMap::new(),
            viewing: None,
            message: None,
            #[cfg(target_os = "android")]
            waiting: None,
            #[cfg(target_os = "android")]
            arrived: None,
        }
    }

    /// The attached documents, with a button to add another. Removing one
    /// leaves the file on disk, like a picture.
    pub fn attachments(&mut self, ui: &mut Ui, names: &mut Vec<String>) {
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            for (i, name) in names.iter().enumerate() {
                if ui.link(files::title(name)).on_hover_text("Open").clicked() {
                    self.open(name);
                }
                if ui.small_button("✖").on_hover_text("Remove attachment").clicked() {
                    remove = Some(i);
                }
            }
            self.attach_button(ui, names);
        });
        if let Some(i) = remove {
            names.remove(i);
        }
    }

    #[cfg(not(target_os = "android"))]
    fn attach_button(&mut self, ui: &mut Ui, names: &mut Vec<String>) {
        if !ui.button("Attach ticket or file…").clicked() {
            return;
        }
        let Some(picked) = rfd::FileDialog::new()
            .add_filter("Tickets and documents", &files::KINDS)
            .pick_files()
        else {
            return;
        };
        for source in picked {
            let name = source.file_name().unwrap_or_default().to_string_lossy();
            match files::store(&files::folder(&self.dir), &source, &name) {
                Ok(stored) => names.push(stored),
                Err(e) => self.message = Some(e),
            }
        }
    }

    #[cfg(target_os = "android")]
    fn attach_button(&mut self, ui: &mut Ui, names: &mut Vec<String>) {
        let who = ui.scope_id().with("attach");
        if let Some(name) = self.claim(who) {
            names.push(name);
        }
        if ui.button("Attach ticket or file").clicked() {
            self.ask(who, "pickFile");
        }
    }

    /// Takes a document Android copied to `file` into the attachments folder.
    #[cfg(target_os = "android")]
    pub fn receive_file(&mut self, file: &Path) {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        match files::store(&files::folder(&self.dir), file, &name) {
            Ok(stored) => self.arrived = Some(stored),
            Err(e) => self.message = Some(e),
        }
    }

    fn open(&mut self, name: &str) {
        let path = files::folder(&self.dir).join(name);
        if !files::safe_name(name) || !path.exists() {
            self.message = Some(format!("{} is missing from this device.", files::title(name)));
            return;
        }
        #[cfg(not(target_os = "android"))]
        if let Err(e) = std::process::Command::new("explorer.exe").arg(&path).spawn() {
            self.message = Some(format!("Could not open it: {e}"));
        }
        #[cfg(target_os = "android")]
        crate::android::command("openFile", &path.display().to_string());
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Shows `name` enlarged.
    pub fn view(&mut self, name: &str) {
        self.viewing = Some(name.to_string());
    }

    pub fn texture(&mut self, ctx: &egui::Context, name: &str) -> Option<TextureHandle> {
        let dir = &self.dir;
        self.textures
            .entry(name.to_string())
            .or_insert_with(|| {
                let mut picture = image::open(dir.join(name)).ok()?;
                // Very large textures are not supported by every graphics card.
                if picture.width().max(picture.height()) > 2048 {
                    picture = picture.resize(2048, 2048, image::imageops::FilterType::Triangle);
                }
                let size = [picture.width() as usize, picture.height() as usize];
                let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &picture.to_rgba8());
                Some(ctx.load_texture(name, pixels, egui::TextureOptions::LINEAR))
            })
            .clone()
    }

    /// Small pictures to look at; a click enlarges one.
    pub fn thumbnails(&mut self, ui: &mut Ui, names: &mut [String]) {
        ui.horizontal_wrapped(|ui| {
            for name in names.iter() {
                if let Some(t) = self.texture(ui.ctx(), name) {
                    let thumb = egui::Image::new(&t).max_size(egui::vec2(160.0, 100.0)).sense(egui::Sense::click());
                    if ui.add(thumb).on_hover_text("Click to enlarge").clicked() {
                        self.viewing = Some(name.clone());
                    }
                }
            }
        });
    }

    /// Thumbnails of `names` with a button to paste another one.
    pub fn strip(&mut self, ui: &mut Ui, names: &mut Vec<String>) {
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            for (i, name) in names.iter().enumerate() {
                ui.vertical(|ui| {
                    match self.texture(ui.ctx(), name) {
                        Some(t) => {
                            let thumb = egui::Image::new(&t)
                                .max_size(egui::vec2(220.0, 130.0))
                                .sense(egui::Sense::click());
                            if ui.add(thumb).on_hover_text("Click to enlarge").clicked() {
                                self.viewing = Some(name.clone());
                            }
                        }
                        None => {
                            ui.weak(format!("Missing: {name}"));
                        }
                    }
                    if ui.small_button("Remove picture").clicked() {
                        remove = Some(i);
                    }
                });
            }
            self.add_buttons(ui, names);
        });
        // The file stays on disk, so a mistaken removal loses nothing.
        if let Some(i) = remove {
            names.remove(i);
        }
    }

    #[cfg(not(target_os = "android"))]
    fn add_buttons(&mut self, ui: &mut Ui, names: &mut Vec<String>) {
        if ui.button("📋 Paste screenshot").clicked() {
            match paste(&self.dir) {
                Ok(name) => {
                    names.push(name);
                    self.message = Some("Screenshot added.".into());
                }
                Err(e) => self.message = Some(e),
            }
        }
    }

    #[cfg(target_os = "android")]
    fn add_buttons(&mut self, ui: &mut Ui, names: &mut Vec<String>) {
        if let Some(name) = self.claim(ui.scope_id()) {
            names.push(name);
        }
        if ui.button("Add picture").clicked() {
            self.ask(ui.scope_id(), "pickPicture");
        }
        if ui.button("Paste picture").clicked() {
            self.ask(ui.scope_id(), "pastePicture");
        }
    }

    /// Asks Android for a picture on behalf of `who`.
    #[cfg(target_os = "android")]
    pub fn ask(&mut self, who: egui::Id, command: &str) {
        self.waiting = Some(who);
        self.arrived = None;
        crate::android::command(command, "");
    }

    /// The picture `who` asked for, once it is there.
    #[cfg(target_os = "android")]
    pub fn claim(&mut self, who: egui::Id) -> Option<String> {
        if self.waiting != Some(who) {
            return None;
        }
        let name = self.arrived.take()?;
        self.waiting = None;
        Some(name)
    }

    /// Takes a picture Android wrote to `file` into the pictures folder.
    #[cfg(target_os = "android")]
    pub fn receive(&mut self, file: &Path) {
        let stored = image::open(file).map_err(|e| e.to_string()).and_then(|picture| {
            let rgba = picture.to_rgba8();
            store(&self.dir, rgba.width() as usize, rgba.height() as usize, rgba.into_raw())
        });
        match stored {
            Ok(name) => self.arrived = Some(name),
            Err(e) => self.message = Some(e),
        }
    }

    /// Closes the enlarged view; false if it was not open.
    pub fn close_viewer(&mut self) -> bool {
        self.viewing.take().is_some()
    }

    /// The enlarged view, if a thumbnail was clicked.
    pub fn show_viewer(&mut self, ctx: &egui::Context) {
        let Some(name) = self.viewing.clone() else {
            return;
        };
        let Some(texture) = self.texture(ctx, &name) else {
            self.viewing = None;
            return;
        };
        let room = ctx.content_rect().size() * 0.85;
        let response = egui::Modal::new(egui::Id::unique("viewer")).show(ctx, |ui| {
            ui.add(egui::Image::new(&texture).max_size(room));
            ui.button("Close").clicked()
        });
        if response.inner || response.should_close() {
            self.viewing = None;
        }
    }
}
