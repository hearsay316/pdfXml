// 在 Windows 上编成不带控制台窗口的程序：双击启动时不会多出一个黑色的窗口。
// 日志写进文件，见下面的 init_logging。
#![cfg_attr(windows, windows_subsystem = "windows")]

mod actions;
mod service;
mod state;
mod view;

use gpui_kit::*;
use state::PdfXmlGuiApp;
use std::io::Write;

fn init_logging() {
    // 没设 `RUST_LOG` 时打到 info 级，设了就按它来。
    let mut builder =
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"));

    // 日志写进系统临时目录；写不进去时改写到标准错误输出。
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
    // 每次启动都在日志里留一行，分得清是哪一次启动的。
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
                    title: Some("PDF 注释转换工具".into()),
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
        .expect("打不开窗口");
    });
}
