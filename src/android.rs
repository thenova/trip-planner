//! The bridge to the Java side (`android/java`), which does what native code
//! cannot: the keyboard, file and picture pickers, and the clipboard.
//!
//! Rust asks with [`command`]; Java answers through `send`, which queues the
//! answer until the next frame.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use eframe::egui;
use jni::objects::{JObject, JString, JValue};
use jni::{EnvUnowned, JavaVM, jni_sig, jni_str};
pub use winit::platform::android::activity::AndroidApp;

pub enum Notice {
    Picture(PathBuf),
    SaveFile(PathBuf),
    Message(String),
    Paused,
    Resumed,
    /// A copy of a document picked to attach.
    Attachment(PathBuf),
    /// The address of the shared file.
    SyncPicked(String),
    /// A copy of the shared file, `None` if it is empty, or why it failed.
    SyncRead(Result<Option<PathBuf>, String>),
    /// Empty when the shared file was written.
    SyncWritten(String),
}

static APP: OnceLock<AndroidApp> = OnceLock::new();
static CONTEXT: Mutex<Option<egui::Context>> = Mutex::new(None);
/// Typed text and key presses for egui.
static INPUT: Mutex<Vec<egui::Event>> = Mutex::new(Vec::new());
static NOTICES: Mutex<Vec<Notice>> = Mutex::new(Vec::new());
/// Heights in pixels taken by the status bar and by the keyboard or buttons.
static INSETS: Mutex<(f32, f32)> = Mutex::new((0.0, 0.0));
static KEYBOARD_WANTED: AtomicBool = AtomicBool::new(false);
static KEYBOARD_CLOSED: AtomicBool = AtomicBool::new(false);

pub fn start(app: AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info));
    if let Some(dir) = app.internal_data_path() {
        // The planner finds its data through this.
        // SAFETY: nothing else is running yet that could read the environment.
        unsafe { std::env::set_var("JAPAN_PLANNER_DATA", dir.join("trip.json")) };
    }
    let _ = APP.set(app);
}

pub fn ready(ctx: &egui::Context) {
    *CONTEXT.lock().unwrap() = Some(ctx.clone());
}

/// A scratch file the Java side can read.
pub fn cache_file(name: &str) -> PathBuf {
    let dir = APP
        .get()
        .and_then(AndroidApp::internal_data_path)
        .unwrap_or_default()
        .join("shared");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(name)
}

/// Calls `MainActivity.command`.
pub fn command(name: &str, argument: &str) {
    let Some(app) = APP.get() else { return };
    // SAFETY: both pointers come from the running activity.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let result = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
        let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr().cast()) };
        let name = env.new_string(name)?;
        let argument = env.new_string(argument)?;
        env.call_method(
            &activity,
            jni_str!("command"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
            &[JValue::Object(&name), JValue::Object(&argument)],
        )?;
        Ok(())
    });
    if let Err(e) = result {
        log::error!("command failed: {e}");
    }
}

fn key(key: egui::Key) -> [egui::Event; 2] {
    [true, false].map(|pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    })
}

/// Adds what was typed to egui's input and keeps the page clear of the system
/// bars and the keyboard.
pub fn feed(input: &mut egui::RawInput) {
    // The keyboard has its own window, but the typing is still ours.
    if KEYBOARD_WANTED.load(Ordering::SeqCst) {
        input.focused = true;
    }
    input.events.append(&mut INPUT.lock().unwrap());
    let (top, bottom) = *INSETS.lock().unwrap();
    let scale = APP
        .get()
        .and_then(|app| app.config().density())
        .map_or(1.0, |dpi| dpi as f32 / 160.0);
    if let Some(rect) = &mut input.screen_rect {
        rect.min.y += top / scale;
        rect.max.y -= bottom / scale;
    }
}

pub fn take_notices() -> Vec<Notice> {
    std::mem::take(&mut *NOTICES.lock().unwrap())
}

/// Shows or hides the keyboard to match whether a text field has the cursor.
pub fn sync_keyboard(ctx: &egui::Context) {
    if KEYBOARD_CLOSED.swap(false, Ordering::SeqCst) {
        // The user put the keyboard away: leave the field, so a tap reopens it.
        if let Some(id) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        KEYBOARD_WANTED.store(false, Ordering::SeqCst);
        return;
    }
    // Stops the window from raising a keyboard that cannot type.
    ctx.output_mut(|o| o.ime = None);
    let wanted = ctx.egui_wants_keyboard_input();
    if KEYBOARD_WANTED.swap(wanted, Ordering::SeqCst) != wanted {
        command("keyboard", if wanted { "show" } else { "hide" });
    }
}

fn wake() {
    if let Some(ctx) = CONTEXT.lock().unwrap().as_ref() {
        ctx.request_repaint();
    }
}

fn receive(kind: i32, value: String) {
    let notice = |n| NOTICES.lock().unwrap().push(n);
    let mut input = INPUT.lock().unwrap();
    match kind {
        // "<characters to delete>\n<text to insert>"
        1 => {
            let (delete, text) = value.split_once('\n').unwrap_or(("0", ""));
            for _ in 0..delete.parse().unwrap_or(0) {
                input.extend(key(egui::Key::Backspace));
            }
            for (i, part) in text.split('\n').enumerate() {
                if i > 0 {
                    input.extend(key(egui::Key::Enter));
                }
                if !part.is_empty() {
                    input.push(egui::Event::Text(part.to_string()));
                }
            }
        }
        2 => input.extend(key(egui::Key::Enter)),
        3 => {
            if let Some((top, bottom)) = value.split_once(',') {
                *INSETS.lock().unwrap() = (top.parse().unwrap_or(0.0), bottom.parse().unwrap_or(0.0));
            }
        }
        4 => KEYBOARD_CLOSED.store(true, Ordering::SeqCst),
        5 => notice(Notice::Picture(value.into())),
        6 => notice(Notice::SaveFile(value.into())),
        7 => notice(Notice::Message(value)),
        8 => notice(Notice::Paused),
        9 => input.push(egui::Event::Paste(value)),
        10 => notice(Notice::Attachment(value.into())),
        11 => notice(Notice::SyncPicked(value)),
        12 => notice(Notice::SyncRead(match value.strip_prefix('!') {
            Some(error) => Err(error.to_string()),
            None => Ok((!value.is_empty()).then(|| value.into())),
        })),
        13 => notice(Notice::SyncWritten(value)),
        14 => notice(Notice::Resumed),
        _ => {}
    }
    drop(input);
    wake();
}

/// `MainActivity.setUp`: lets secure connections use Android's certificates.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tripplanner_MainActivity_setUp<'local>(
    mut env: EnvUnowned<'local>,
    _this: JObject<'local>,
    context: JObject<'local>,
) {
    env.with_env(|env| rustls_platform_verifier::android::init_with_env(env, context))
        .resolve::<jni::errors::LogErrorAndDefault>();
}

/// `MainActivity.send`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tripplanner_MainActivity_send<'local>(
    mut env: EnvUnowned<'local>,
    _this: JObject<'local>,
    kind: i32,
    value: JString<'local>,
) {
    env.with_env(|env| -> jni::errors::Result<()> {
        receive(kind, value.try_to_string(env)?);
        Ok(())
    })
    .resolve::<jni::errors::LogErrorAndDefault>();
}
