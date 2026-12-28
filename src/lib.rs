//! Trip Planner: the code shared by the Windows and Android apps.

#[cfg(target_os = "android")]
mod android;
mod app;
mod calendar;
mod export;
mod files;
mod ideas;
mod links;
mod lock;
mod model;
mod onenote;
mod places;
mod planner;
mod report;
mod route;
mod savefile;
mod shots;
mod staticmap;
mod sync;
mod theme;
mod undo;

fn start(options: eframe::NativeOptions) -> eframe::Result {
    eframe::run_native(
        "Trip Planner",
        options,
        Box::new(|cc| {
            theme::install(&cc.egui_ctx);
            #[cfg(target_os = "android")]
            android::ready(&cc.egui_ctx);
            Ok(Box::new(app::App::new()))
        }),
    )
}

#[cfg(not(target_os = "android"))]
pub fn run() -> eframe::Result {
    start(eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1460.0, 820.0])
            .with_min_inner_size([1060.0, 640.0])
            .with_title("Trip Planner")
            // The window and taskbar; the program file gets its own in build.rs.
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
                    .expect("assets/icon.png is a valid PNG"),
            ),
        ..Default::default()
    })
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android::AndroidApp) {
    android::start(app.clone());
    let options = eframe::NativeOptions {
        android_app: Some(app),
        ..Default::default()
    };
    if let Err(e) = start(options) {
        log::error!("the app stopped: {e}");
    }
}
