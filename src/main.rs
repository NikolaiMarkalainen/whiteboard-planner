#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod board;
mod claude;
mod color_wheel;
mod duck;
mod export;
mod icons;
mod links;
mod photo;
mod physics;
mod picture;
mod planning;
mod sound;
mod surface;
mod update;
mod writing;

use eframe::egui;

fn main() -> eframe::Result {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|a| a == "export") {
        std::process::exit(export_command(&args[1..]));
    }
    if args.first().is_some_and(|a| a == "update") {
        match update::command() {
            Ok(done) => println!("{done}"),
            Err(problem) => {
                eprintln!("{problem}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    update::program();
    update::clean_up();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(window_icon())
            .with_app_id("whiteboard-planner")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([640.0, 400.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Whiteboard Planner",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            icons::install(&cc.egui_ctx);
            let mut app = app::App::default();
            app.restore(cc.storage);
            // Builds made while developing would only find themselves outdated.
            if !cfg!(debug_assertions) {
                app.check_at_start(&cc.egui_ctx);
            }
            if let Some(path) = args.into_iter().next() {
                app.open(path.into());
            }
            Ok(Box::new(app))
        }),
    )
}

fn window_icon() -> egui::IconData {
    // Without one, the window simply keeps the default icon.
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default()
}

/// `whiteboard-planner export case.board out-folder` (or `out.png`, or `out.pdf`): works
/// without opening a window.
fn export_command(args: &[std::ffi::OsString]) -> i32 {
    let [file, dir] = args else {
        eprintln!("Usage: whiteboard-planner export <file.board> <output folder, .png or .pdf>");
        return 2;
    };
    let file = std::path::Path::new(file);
    let name = file.file_stem().unwrap_or_default().to_string_lossy();
    let result = board::Board::load(file).and_then(|board| {
        let out = std::path::Path::new(dir);
        let ending = out.extension().map(|e| e.to_string_lossy().to_lowercase());
        match ending.as_deref() {
            Some("png" | "pdf") => picture::export(&board, out),
            _ => export::export(&board, &name, out),
        }
    });
    match result {
        Ok(path) => {
            println!("{}", path.display());
            0
        }
        Err(e) => {
            eprintln!("Couldn't export {}: {e}", file.display());
            1
        }
    }
}
