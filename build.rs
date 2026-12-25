//! Puts the icon and the product name into the Windows program file.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/icon.ico")
            .set("ProductName", "Trip Planner")
            .set("FileDescription", "Trip Planner")
            .compile()
            .expect("could not add the icon to the program");
    }
}
