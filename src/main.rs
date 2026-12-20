#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(unix)]
mod alloc;
mod app;
mod cli;

use app::{App, Start, home};
use eframe::egui;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

/// A windowed program starts without a console on Windows. Borrow the one it was called from, if any.
#[cfg(windows)]
fn borrow_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
    }
    // SAFETY: takes no pointers; -1 is the parent, and failing means there is no console to borrow.
    unsafe { AttachConsole(u32::MAX) };
}

/// Quit closes the window, as its red button does. Otherwise a Mac ends the program on the spot, and nobody is asked
/// about unsaved work in an editor.
// shortcut: Quit in the Dock's menu still ends it at once; answer applicationShouldTerminate when winit lets one.
#[cfg(target_os = "macos")]
fn quit_by_closing() {
    use objc2::runtime::{AnyObject, Sel};
    use objc2::{class, msg_send, sel};
    // SAFETY: on the main thread, with the menu winit made; every object is looked at before it is used.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let mut menu: *mut AnyObject = msg_send![app, mainMenu];
        for _ in 0..2 {
            let n: isize = if menu.is_null() { 0 } else { msg_send![menu, numberOfItems] };
            let mut within = std::ptr::null_mut();
            for i in 0..n {
                let item: *mut AnyObject = msg_send![menu, itemAtIndex: i];
                let action: Option<Sel> = msg_send![item, action];
                if action == Some(sel!(terminate:)) {
                    let () = msg_send![item, setAction: sel!(performClose:)];
                }
                if i == 0 {
                    within = msg_send![item, submenu];
                }
            }
            menu = within;
        }
    }
}

fn main() {
    let begun = Instant::now();
    #[cfg(windows)]
    borrow_console();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let bench = args.iter().position(|a| a == "--bench").map(|i| args.remove(i)).map(|_| begun);
    let done = cli::run(&args).unwrap_or_else(|| window(args.first().map(PathBuf::from), bench).map(|()| 0));
    std::process::exit(done.unwrap_or_else(|e| {
        eprintln!("platen: {e}");
        2
    }));
}

fn window(path: Option<PathBuf>, bench: Option<Instant>) -> Result<(), String> {
    let settings = home::Settings::load();
    let (opened, art) = match &path {
        None => (home::resume(settings.last.as_deref()), None),
        Some(p) if p.is_file() && p.file_name() != Some(platen::project::FILE.as_ref()) => {
            let name = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            (home::create(&name), Some(p.clone()))
        }
        Some(p) => (home::open(&cli::project_dir(&p.to_string_lossy())), None),
    };
    let (dir, project) = opened?;
    let start = Start::new(dir, project, settings).art(art).bench(bench);

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("a valid icon");
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Platen")
        .with_app_id("platen")
        .with_icon(icon)
        .with_inner_size([1360.0, 860.0])
        .with_min_inner_size([1040.0, 660.0])
        .with_drag_and_drop(true);
    if cfg!(target_os = "macos") {
        // The paper runs up behind the window buttons.
        viewport = viewport.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false);
    }
    let mut options =
        eframe::NativeOptions { viewport, system_font_fallback: true, centered: true, ..Default::default() };
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        setup.device_descriptor = Arc::new(platen::render::device_descriptor);
    }
    eframe::run_native(
        "platen",
        options,
        Box::new(|cc| {
            #[cfg(target_os = "macos")]
            quit_by_closing();
            Ok(Box::new(App::new(cc, start)))
        }),
    )
    .map_err(|e| e.to_string())
}
