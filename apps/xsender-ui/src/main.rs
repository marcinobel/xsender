//! xsender desktop window. It is a client of the xsender daemon, like the CLI
//! and the MCP server, so a person and an agent see the same machine.
//!
//! ```sh
//! xsender-ui                                   # open the window
//! xsender-ui --screenshot out.png --after 4 --tab probe --size 1600x1000
//! ```

use xsender_ui::app;

use std::sync::{Arc, Mutex};

fn main() -> eframe::Result {
    let mut shot: Option<app::Screenshot> = None;
    let mut page: Option<String> = None;
    let mut tab = app::Tab::Control;
    let mut size = [1600.0f32, 1000.0];
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--screenshot" => {
                let path = args.next().expect("--screenshot needs a path").into();
                shot = Some(app::Screenshot { path, after: 4.0, requested: false, done: Arc::new(Mutex::new(None)) });
            }
            "--after" => {
                let s: f32 = args.next().and_then(|s| s.parse().ok()).expect("--after needs seconds");
                if let Some(x) = shot.as_mut() {
                    x.after = s;
                }
            }
            "--tab" => tab = app::Tab::from_name(&args.next().unwrap_or_default()).expect("--tab: control, probe, macros, tools, settings or info"),
            "--page" => page = args.next(),
            "--size" => {
                let s = args.next().unwrap_or_default();
                let (w, h) = s.split_once('x').expect("--size WxH");
                size = [w.parse().expect("width"), h.parse().expect("height")];
            }
            "-h" | "--help" => {
                println!("xsender-ui [--screenshot PATH [--after SECONDS]] [--tab NAME] [--page NAME] [--size WxH]");
                return Ok(());
            }
            other => panic!("unknown argument {other}"),
        }
    }
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default().with_inner_size(size).with_min_inner_size([640.0, 600.0]).with_title("xsender"),
        ..Default::default()
    };
    eframe::run_native("xsender", options, Box::new(move |cc| {
        let mut a = app::App::new(cc, tab, shot);
        if let Some(p) = &page {
            a.open_page(p);
        }
        Ok(Box::new(a))
    }))
}
