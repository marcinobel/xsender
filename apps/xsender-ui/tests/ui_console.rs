//! The console list stays still when no new line arrives (it used to jump).

mod common;
use common::*;
use egui_kittest::kittest::Queryable;
use xsender_ui::app::Tab;

/// The y position of the newest console line, frame by frame.
fn last_line_ys(h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>, frames: usize, label: &str) -> Vec<f32> {
    let mut ys = vec![];
    for _ in 0..frames {
        h.step();
        ys.push(h.get_by_label(label).rect().min.y as f32);
    }
    ys
}

#[test]
fn console_list_does_not_jump() {
    let mut h = harness(Tab::Probe, status(&machine("Idle")));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        // A real connect fills the console with the board's settings.
        for i in 0..120 {
            s.console.push_back(("in".into(), format!("$1{i:02}=5.000")));
        }
        s.console.push_back(("in".into(), "newest line".into()));
    }
    h.run_steps(5);
    let ys = last_line_ys(&mut h, 30, "newest line");
    let (min, max) = ys.iter().fold((f32::MAX, f32::MIN), |(a, b), y| (a.min(*y), b.max(*y)));
    assert!(max - min < 0.5, "the newest line moved between frames with no new data: {ys:?}");
    // Rows sit one under the other without overlap.
    let prev = h.get_by_label("$1119=5.000").rect();
    let last = h.get_by_label("newest line").rect();
    assert!(last.min.y >= prev.max.y - 0.5, "rows overlap: {prev:?} {last:?}");
    // A new line scrolls into view and then stays still too.
    h.state().be.shared.lock().unwrap().console.push_back(("out".into(), "$J=G91 X10 F800".into()));
    h.run_steps(3);
    let ys = last_line_ys(&mut h, 20, "$J=G91 X10 F800");
    assert!(ys.windows(2).all(|w| (w[0] - w[1]).abs() < 0.5), "{ys:?}");
    let old = h.get_by_label("newest line").rect();
    assert!(ys[0] > old.min.y as f32, "the new line is below the old newest line");
}
