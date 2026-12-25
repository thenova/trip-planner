//! The Ideas tab: free-form pages with text boxes and pictures that can be put
//! anywhere, in the spirit of OneNote. Ideas are shared by all proposals.

use eframe::egui::{self, Color32, Pos2, Rect, Sense, TextEdit, Ui, UiBuilder, pos2, vec2};

use crate::model::{Content, IdeaPage, Item};
use crate::shots::{self, Gallery};

const DEFAULT_TEXT_WIDTH: f32 = 320.0;
const DEFAULT_PICTURE_WIDTH: f32 = 500.0;
/// Height of the bar above an item, used to move and delete it.
const HANDLE: f32 = 16.0;

#[derive(Default)]
pub struct IdeasView {
    page: usize,
    /// Where the next pasted thing goes.
    cursor: Option<Pos2>,
    /// Spot under the text box being typed in.
    below: Option<Pos2>,
    /// Text box that should get the keyboard.
    focus: Option<u64>,
    /// The last removed item and the page it was on.
    removed: Option<(usize, Item)>,
    confirm_delete: bool,
}

fn add(page: &mut IdeaPage, at: Pos2, width: f32, content: Content) -> u64 {
    let id = crate::model::new_id();
    page.items.push(Item {
        id,
        x: at.x.max(0.0),
        y: at.y.max(HANDLE),
        width,
        content,
    });
    id
}

impl IdeasView {
    pub fn current<'a>(&self, pages: &'a [IdeaPage]) -> Option<&'a IdeaPage> {
        pages.get(self.page)
    }

    pub fn page_list(&mut self, ui: &mut Ui, pages: &mut Vec<IdeaPage>) {
        for (i, page) in pages.iter().enumerate() {
            let title = if page.title.trim().is_empty() {
                "Untitled page"
            } else {
                page.title.as_str()
            };
            if ui.selectable_label(self.page == i, title).clicked() {
                self.page = i;
                self.cursor = None;
                self.confirm_delete = false;
            }
        }
        ui.separator();
        if ui.button("➕ New page").clicked() {
            pages.push(IdeaPage::default());
            self.page = pages.len() - 1;
            self.cursor = None;
            self.confirm_delete = false;
        }
    }

    pub fn show(&mut self, ui: &mut Ui, pages: &mut Vec<IdeaPage>, gallery: &mut Gallery) {
        if pages.is_empty() {
            pages.push(IdeaPage {
                title: "Ideas".into(),
                items: Vec::new(),
                uid: 0,
            });
        }
        self.page = self.page.min(pages.len() - 1);

        let mut delete_page = false;
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut pages[self.page].title)
                    .hint_text("Page title")
                    .desired_width(260.0),
            );
            let text = if self.confirm_delete {
                "Really delete this page?"
            } else {
                "Delete page"
            };
            if ui.button(text).clicked() {
                delete_page = self.confirm_delete;
                self.confirm_delete = !self.confirm_delete;
            }
            if let Some((page, _)) = &self.removed
                && *page == self.page
                && ui.button("↩ Undo remove").clicked()
                && let Some((page, item)) = self.removed.take()
            {
                pages[page].items.push(item);
            }
        });
        if delete_page {
            pages.remove(self.page);
            self.page = self.page.saturating_sub(1);
            self.removed = None;
            return;
        }
        #[cfg(not(target_os = "android"))]
        ui.weak("Click to choose a spot, double-click to type, Ctrl+V to paste text or pictures. Drag the bar above an item to move it.");
        #[cfg(target_os = "android")]
        self.phone_buttons(ui, &mut pages[self.page], gallery);

        let page = &mut pages[self.page];
        egui::ScrollArea::both()
            .id_salt(("canvas", self.page))
            .auto_shrink(false)
            .show(ui, |ui| self.canvas(ui, page, gallery));
    }

    /// Touch screens have no double-click or Ctrl+V to speak of.
    #[cfg(target_os = "android")]
    fn phone_buttons(&mut self, ui: &mut Ui, page: &mut IdeaPage, gallery: &mut Gallery) {
        // Under whatever is already on the page.
        let lowest = page.items.iter().map(|i| i.y + 140.0).fold(30.0, f32::max);
        let spot = self.cursor.unwrap_or(pos2(10.0, lowest));
        let who = egui::Id::unique("idea picture");
        ui.horizontal_wrapped(|ui| {
            if ui.button("➕ Text").clicked() {
                self.focus = Some(add(page, spot, 260.0, Content::Text(String::new())));
                self.cursor = None;
            }
            if ui.button("Add picture").clicked() {
                gallery.ask(who, "pickPicture");
            }
            if ui.button("Paste").clicked() {
                crate::android::command("pasteText", "");
            }
        });
        if let Some(name) = gallery.claim(who) {
            add(page, spot, 300.0, Content::Picture(name));
            self.cursor = None;
        }
    }

    fn canvas(&mut self, ui: &mut Ui, page: &mut IdeaPage, gallery: &mut Gallery) {
        // Room for everything on the page, plus space to grow into.
        let mut extent = ui.available_size();
        for item in &page.items {
            extent = extent.max(vec2(item.x + item.width + 200.0, item.y + 500.0));
        }
        let (area, background) = ui.allocate_exact_size(extent, Sense::click());
        let origin = area.min.to_vec2();

        if let Some(pointer) = background.interact_pointer_pos() {
            let spot = pointer - origin;
            if background.double_clicked() {
                let id = add(page, spot, DEFAULT_TEXT_WIDTH, Content::Text(String::new()));
                self.focus = Some(id);
                self.cursor = None;
            } else if background.clicked() {
                self.cursor = Some(spot);
                if let Some(focused) = ui.memory(|m| m.focused()) {
                    ui.memory_mut(|m| m.surrender_focus(focused));
                }
            }
        }

        self.paste(ui, page, gallery, ui.clip_rect().min - origin);

        let mut remove = None;
        for item in &mut page.items {
            let corner = area.min + vec2(item.x, item.y);
            let bar = Rect::from_min_size(corner - vec2(0.0, HANDLE), vec2(item.width, HANDLE));
            let id = ui.scope_id().with(("item", item.id));

            let moving = ui.interact(bar, id.with("move"), Sense::drag());
            let close = Rect::from_min_size(pos2(bar.right() - HANDLE, bar.top()), vec2(HANDLE, HANDLE));
            let closing = ui.interact(close, id.with("close"), Sense::click());
            if closing.clicked() {
                remove = Some(item.id);
            }

            let mut child = ui.new_child(
                UiBuilder::new()
                    .id_salt(item.id)
                    .max_rect(Rect::from_min_size(corner, vec2(item.width, f32::INFINITY))),
            );
            let body = match &mut item.content {
                Content::Text(text) => {
                    let edit = child.add(
                        TextEdit::multiline(text)
                            .id(id.with("text"))
                            .desired_width(item.width - 8.0)
                            .desired_rows(1),
                    );
                    if self.focus == Some(item.id) {
                        edit.request_focus();
                        self.focus = None;
                    } else if edit.lost_focus() && text.trim().is_empty() {
                        // Like OneNote, an empty box disappears.
                        remove = Some(item.id);
                    }
                    if edit.has_focus() {
                        // A picture pasted while typing lands below this box.
                        self.cursor = None;
                        self.below = Some(pos2(item.x, item.y + edit.rect.height() + HANDLE + 20.0));
                    }
                    edit.rect
                }
                Content::Picture(name) => match gallery.texture(child.ctx(), name) {
                    Some(t) => {
                        let size = t.resolution_vec2();
                        let shown = vec2(item.width, item.width * size.y / size.x);
                        let picture = child.add(
                            egui::Image::new(&t)
                                .fit_to_exact_size(shown)
                                .sense(Sense::click_and_drag()),
                        );
                        if picture.dragged() {
                            item.x += picture.drag_delta().x;
                            item.y += picture.drag_delta().y;
                        }
                        if picture.double_clicked() {
                            gallery.view(name);
                        }
                        picture.rect
                    }
                    None => child.weak(format!("Missing picture: {name}")).rect,
                },
            };

            let grip = Rect::from_center_size(body.right_bottom(), vec2(12.0, 12.0));
            let resizing = ui
                .interact(grip, id.with("resize"), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
            item.width = (item.width + resizing.drag_delta().x).clamp(80.0, 1600.0);

            item.x = (item.x + moving.drag_delta().x).max(0.0);
            item.y = (item.y + moving.drag_delta().y).max(HANDLE);

            let hovered = ui.rect_contains_pointer(bar.union(body).expand(6.0));
            moving.on_hover_cursor(egui::CursorIcon::Grab);
            if hovered || resizing.dragged() {
                let painter = ui.painter();
                painter.rect_filled(bar, 2.0, Color32::from_gray(90));
                painter.text(
                    close.center(),
                    egui::Align2::CENTER_CENTER,
                    "✖",
                    egui::FontId::proportional(11.0),
                    Color32::WHITE,
                );
                painter.rect_filled(grip.shrink(2.0), 1.0, Color32::from_gray(150));
            }
        }

        if let Some(spot) = self.cursor {
            let at = area.min + spot.to_vec2();
            ui.painter()
                .line_segment([at, at + vec2(0.0, 16.0)], (2.0, Color32::from_rgb(80, 160, 255)));
        }

        if let Some(id) = remove
            && let Some(i) = page.items.iter().position(|item| item.id == id)
        {
            let item = page.items.remove(i);
            if !matches!(&item.content, Content::Text(t) if t.trim().is_empty()) {
                self.removed = Some((self.page, item));
            }
        }
    }

    /// Ctrl+V. Text goes into the box being typed in, if there is one;
    /// otherwise a new item appears at the chosen spot.
    fn paste(&mut self, ui: &mut Ui, page: &mut IdeaPage, gallery: &mut Gallery, visible: Pos2) {
        let typing = ui.memory(|m| m.focused()).is_some();
        let events = ui.input(|i| i.events.clone());
        for event in events {
            let below = self.below.filter(|_| typing);
            let spot = self.cursor.or(below).unwrap_or(visible + vec2(30.0, 40.0));
            match event {
                egui::Event::Paste(text) if !typing => {
                    let lines = text.lines().count().max(1) as f32;
                    add(page, spot, DEFAULT_TEXT_WIDTH, Content::Text(text));
                    self.cursor = Some(spot + vec2(0.0, lines * 18.0 + HANDLE + 20.0));
                }
                egui::Event::PasteImage(picture) => {
                    let [w, h] = picture.resolution();
                    let rgba = picture
                        .pixels()
                        .iter()
                        .flat_map(|p| p.to_srgba_unmultiplied())
                        .collect();
                    match shots::store(gallery.dir(), w, h, rgba) {
                        Ok(name) => {
                            let natural = w as f32 / ui.ctx().pixels_per_point();
                            let width = natural.clamp(80.0, DEFAULT_PICTURE_WIDTH);
                            add(page, spot, width, Content::Picture(name));
                            let height = width * h as f32 / w.max(1) as f32;
                            self.cursor = Some(spot + vec2(0.0, height + HANDLE + 20.0));
                        }
                        Err(e) => gallery.message = Some(e),
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput};

    struct Harness {
        ctx: egui::Context,
        view: IdeasView,
        pages: Vec<IdeaPage>,
        gallery: Gallery,
        time: f64,
    }

    impl Harness {
        fn frame(&mut self, events: Vec<Event>) {
            self.time += 0.05;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let (view, pages, gallery) = (&mut self.view, &mut self.pages, &mut self.gallery);
            let mut output = self.ctx.run_ui(input, |ui| view.show(ui, pages, gallery));
            output.textures_delta.clear();
        }

        fn click(&mut self, at: Pos2) {
            for pressed in [true, false] {
                self.frame(vec![
                    Event::PointerMoved(at),
                    Event::PointerButton {
                        pos: at,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
        }

        fn texts(&self) -> Vec<&str> {
            self.pages[0]
                .items
                .iter()
                .filter_map(|i| match &i.content {
                    Content::Text(t) => Some(t.as_str()),
                    Content::Picture(_) => None,
                })
                .collect()
        }
    }

    #[test]
    fn typing_and_pasting_on_the_canvas() {
        let dir = std::env::temp_dir().join(format!("jp-ideas-{}", std::process::id()));
        let mut h = Harness {
            ctx: egui::Context::default(),
            view: IdeasView::default(),
            pages: Vec::new(),
            gallery: Gallery::new(dir.clone()),
            time: 0.0,
        };
        h.frame(vec![]);

        // Paste text with nothing focused: a new box appears.
        h.frame(vec![Event::Paste("from a website".into())]);
        assert_eq!(h.texts(), ["from a website"]);

        // Double-click an empty spot and type.
        let spot = pos2(600.0, 400.0);
        h.click(spot);
        h.click(spot);
        h.frame(vec![]);
        h.frame(vec![Event::Text("ramen".into())]);
        h.frame(vec![Event::Paste(" bar".into())]);
        assert_eq!(h.texts(), ["from a website", "ramen bar"]);

        // A picture pasted while typing goes under the box.
        let picture = egui::ColorImage::filled([40, 20], Color32::RED);
        h.frame(vec![Event::PasteImage(std::sync::Arc::new(picture))]);
        let items = &h.pages[0].items;
        assert_eq!(items.len(), 3);
        assert!(matches!(items[2].content, Content::Picture(_)));
        assert!(items[2].y > items[1].y && items[2].x == items[1].x);
        h.frame(vec![]);

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
