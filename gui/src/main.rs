// Build as a Windows GUI application so launching the exe does not open a
// console window. Logs are written to a file instead (see init_logging).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod service;

use app::PdfXmlGuiApp;
use gpui_kit::*;
use std::io::Write;

fn init_logging() {
    let mut builder = env_logger::Builder::from_default_env();
    builder.filter_level(log::LevelFilter::Info);

    // Resolve to a writable location; fall back to stderr when unavailable.
    let log_path = std::env::temp_dir().join("pdfxml-gui.log");
    match std::fs::File::create(&log_path) {
        Ok(file) => {
            builder.target(env_logger::Target::Pipe(Box::new(file)));
        }
        Err(_) => {
            builder.target(env_logger::Target::Stderr);
        }
    }
    let _ = builder.try_init();
    // Keep the path visible for users who need to inspect logs.
    if let Ok(mut file) = std::fs::OpenOptions::new().append(true).open(&log_path) {
        let _ = writeln!(file, "=== pdfxml-gui started ===");
    }
}

fn main() {
    init_logging();

    let app = gpui_kit::application().with_assets(gpui_kit::assets::Assets);

    app.run(move |cx| {
        gpui_kit::init(cx);

        let bounds = Bounds::centered(None, size(px(1000.0), px(800.0)), cx);

        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("PDF 批注转换工具".into()),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                focus: true,
                show: true,
                kind: WindowKind::Normal,
                is_movable: true,
                display_id: None,
                app_id: Some("com.pdfxml.gui".to_string()),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| PdfXmlGuiApp::new(window, cx)),
        )
        .expect("Failed to open window");
    });
}
