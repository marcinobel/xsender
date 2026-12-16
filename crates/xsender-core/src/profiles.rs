//! Machine profiles: travel, firmware values and rotary presets for known
//! machines (TwoTrees models) plus a generic profile.
//!
//! Values come from TwoTrees product pages and a stock TTC450 settings dump
//! (see docs/twotrees.md). Values nobody has published (for example the
//! TTC450 Ultra steps per mm) are left out, so applying a profile never
//! writes a guess. The rotary steps per degree is an estimate and is marked so.

use crate::config::RotaryPort;
use schemars::JsonSchema;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct RotaryPreset {
    pub port: RotaryPort,
    /// Steps per degree.
    pub resolution: f64,
    /// True when `resolution` is worked out, not published: check it with a
    /// 360° turn.
    pub resolution_estimated: bool,
    /// Degrees per minute.
    pub max_rate: f64,
    /// Height of the rotation axis above the bed (mm), when known.
    pub axis_height: Option<f64>,
    pub note: &'static str,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct MachineProfile {
    pub id: &'static str,
    pub name: &'static str,
    pub maker: &'static str,
    /// Work area X, Y, Z (mm).
    pub travel: Option<[f64; 3]>,
    /// Firmware values this profile restores: (setting number, value).
    pub settings: Vec<(u32, &'static str)>,
    pub rotary: Option<RotaryPreset>,
    /// Controller and firmware facts.
    pub controller: &'static str,
    pub notes: &'static str,
}

/// 200 steps × 16 microsteps × 4:1 gear / 360°. Not published by TwoTrees.
pub const TWOTREES_ROTARY_STEPS_PER_DEG: f64 = 35.556;

fn tt_rotary(port: RotaryPort, note: &'static str) -> RotaryPreset {
    RotaryPreset { port, resolution: TWOTREES_ROTARY_STEPS_PER_DEG, resolution_estimated: true, max_rate: 3600.0, axis_height: Some(50.0), note }
}

const TTC450_MOTION: [(u32, &str); 12] = [
    (100, "800"),
    (101, "800"),
    (102, "800"),
    (110, "800"),
    (111, "800"),
    (112, "800"),
    (120, "400"),
    (121, "400"),
    (122, "400"),
    (130, "450"),
    (131, "450"),
    (132, "80"),
];

pub fn all() -> Vec<MachineProfile> {
    vec![
        MachineProfile {
            id: "generic",
            name: "Generic grbl / grblHAL machine",
            maker: "Any",
            travel: None,
            settings: vec![],
            rotary: None,
            controller: "Any grbl 1.1, Grbl_ESP32 or grblHAL controller",
            notes: "No firmware values are written. Travel comes from $130–$132.",
        },
        MachineProfile {
            id: "twotrees_ttc450",
            name: "TwoTrees TTC450",
            maker: "TwoTrees",
            travel: Some([450.0, 450.0, 80.0]),
            settings: TTC450_MOTION.to_vec(),
            rotary: Some(tt_rotary(RotaryPort::Auto, "Rotary on the 4-pin port; Auto picks A when the board reports an A axis.")),
            controller: "MKS DLC32 (ESP32), Grbl_ESP32, USB CH340 at 115200",
            notes: "Values from a stock TTC450 settings dump. 500 W spindle on a relay: no speed control ($30=10000).",
        },
        MachineProfile {
            id: "twotrees_ttc450_pro",
            name: "TwoTrees TTC450 Pro",
            maker: "TwoTrees",
            travel: Some([450.0, 450.0, 80.0]),
            settings: TTC450_MOTION.iter().copied().chain([(20, "1")]).collect(),
            rotary: Some(tt_rotary(RotaryPort::Auto, "Rotary on the 4-pin front port; Auto picks A when the board reports an A axis.")),
            controller: "MKS DLC32 (ESP32), Grbl_ESP32, USB CH340 at 115200",
            notes: "Soft limits on from the factory. Has a probe port.",
        },
        // Values read from a real TTC450 Ultra on 2026-12-11 (board firmware
        // 1.0.41 of 2025-07-22, Grbl 1.1h). Z is much slower than X and Y.
        MachineProfile {
            id: "twotrees_ttc450_ultra",
            name: "TwoTrees TTC450 Ultra",
            maker: "TwoTrees",
            travel: Some([465.0, 465.0, 100.0]),
            settings: vec![(110, "3000"), (111, "3000"), (112, "800"), (120, "500"), (121, "500"), (122, "500"), (130, "465"), (131, "465"), (132, "100")],
            rotary: Some(RotaryPreset {
                port: RotaryPort::AAxis,
                resolution: TWOTREES_ROTARY_STEPS_PER_DEG,
                resolution_estimated: false,
                max_rate: 4000.0,
                axis_height: Some(50.0),
                note: "Dedicated A-axis socket at the rear: A moves go to A, never to Y. TwoTrees rotary: 3-jaw chuck, 4:1 gear, 4–60 mm stock, axis 50 mm above the bed. The board ships with $103=35.556 and $113=4000; xsender keeps the board's values.",
            }),
            controller: "TwoTrees board (firmware 1.0.41, Grbl 1.1h), CH340 USB at 115200; X/Y 3000 mm/min, Z 800 mm/min, 500 mm/s²; says `mechine:LKS_TTC-450Ultra` in $I",
            notes: "Factory steps per mm: $100=533.33, $101=533, $102=800 (not written by the profile: calibrate with Tools > Calibrate).",
        },
        MachineProfile {
            id: "twotrees_ttc6050",
            name: "TwoTrees TTC6050",
            maker: "TwoTrees",
            travel: Some([600.0, 500.0, 100.0]),
            settings: vec![(110, "5000"), (111, "5000"), (112, "5000"), (120, "500"), (121, "500"), (122, "500"), (130, "600"), (131, "500"), (132, "100")],
            rotary: Some(tt_rotary(RotaryPort::AAxis, "A motor port at the rear (DRV8825 A driver).")),
            controller: "TWO TREES CNC KIT V1.3 (DRV8825 X Y Z A), USB CH340 at 115200",
            notes: "Steps per mm are not published, so they are not written.",
        },
        MachineProfile {
            id: "twotrees_ttc3018",
            name: "TwoTrees TTC3018",
            maker: "TwoTrees",
            travel: Some([300.0, 180.0, 40.0]),
            settings: vec![(130, "300"), (131, "180"), (132, "40")],
            rotary: Some(RotaryPreset {
                port: RotaryPort::YPort,
                resolution: 19.75308642,
                resolution_estimated: true,
                max_rate: 8000.0,
                axis_height: None,
                note: "3-axis board: plug the rotary into the Y port.",
            }),
            controller: "3-axis grbl board, USB at 115200",
            notes: "Small 3018 frame.",
        },
    ]
}

pub fn get(id: &str) -> Option<MachineProfile> {
    all().into_iter().find(|p| p.id == id)
}

/// Why a profile is suggested.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestedBy {
    /// The board names the machine (`$I`).
    Name,
    /// The firmware travel ($130–$132) matches.
    Travel,
}

/// Whether a board shows its probe input (`Pn:P`) in its status reports,
/// from the machine name it reports in `$I`. The TwoTrees TTC450 Ultra
/// (board firmware 1.0.41) never does, though its probe works (seen on a real
/// machine on 2026-12-15).
pub fn shows_probe_pin(machine: Option<&str>) -> bool {
    machine.and_then(by_name) != Some("twotrees_ttc450_ultra")
}

/// The profile for a machine name a board reports, such as TwoTrees'
/// `LKS_TTC-450Ultra`. Spelling, case and separators do not matter.
pub fn by_name(name: &str) -> Option<&'static str> {
    let n: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
    // Most specific first: "ttc450ultra" also contains "ttc450".
    [
        ("ttc450ultra", "twotrees_ttc450_ultra"),
        ("ttc450pro", "twotrees_ttc450_pro"),
        ("ttc450", "twotrees_ttc450"),
        ("ttc6050", "twotrees_ttc6050"),
        ("ttc3018", "twotrees_ttc3018"),
    ]
    .iter()
    .find(|(k, _)| n.contains(k))
    .map(|(_, id)| *id)
}

/// The profile for this machine: by the name the board reports, else by travel.
pub fn suggest_for(st: &crate::state::MachineState) -> Option<(&'static str, SuggestedBy)> {
    if let Some(id) = st.connection.machine.as_deref().and_then(by_name) {
        return Some((id, SuggestedBy::Name));
    }
    let travel = match (st.setting_f64(130), st.setting_f64(131), st.setting_f64(132)) {
        (Some(x), Some(y), Some(z)) => Some([x, y, z]),
        _ => None,
    };
    suggest(travel).map(|id| (id, SuggestedBy::Travel))
}

/// The profile whose travel matches the firmware's $130–$132 (within 1 mm).
pub fn suggest(travel: Option<[f64; 3]>) -> Option<&'static str> {
    let t = travel?;
    all().into_iter().filter(|p| p.id != "twotrees_ttc450_pro").find(|p| p.travel.is_some_and(|pt| (0..3).all(|i| (pt[i] - t[i]).abs() <= 1.0))).map(|p| p.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_are_unique_and_suggested_by_travel() {
        let all = all();
        let mut ids: Vec<_> = all.iter().map(|p| p.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all.len());
        assert_eq!(suggest(Some([465.0, 465.0, 100.0])), Some("twotrees_ttc450_ultra"));
        assert_eq!(suggest(Some([450.0, 450.0, 80.0])), Some("twotrees_ttc450"));
        assert_eq!(suggest(Some([300.0, 300.0, 100.0])), None);
        let ultra = get("twotrees_ttc450_ultra").unwrap();
        assert!(ultra.settings.iter().all(|(k, _)| !(100..=103).contains(k)), "no guessed steps per mm");
        let r = ultra.rotary.unwrap();
        assert_eq!(r.port, RotaryPort::AAxis);
        assert_eq!((r.resolution, r.max_rate, r.resolution_estimated), (35.556, 4000.0, false), "the real board's values");
        // The real board: Z max 800 mm/min. A profile must never raise it.
        assert!(ultra.settings.contains(&(112, "800")), "{:?}", ultra.settings);
    }

    #[test]
    fn profile_from_the_name_the_board_reports() {
        assert_eq!(by_name("LKS_TTC-450Ultra"), Some("twotrees_ttc450_ultra"));
        assert_eq!(by_name("TTC450 Pro"), Some("twotrees_ttc450_pro"));
        assert_eq!(by_name("ttc-450"), Some("twotrees_ttc450"));
        assert_eq!(by_name("TTC6050"), Some("twotrees_ttc6050"));
        assert_eq!(by_name("Shapeoko"), None);
        let mut st = crate::state::MachineState::default();
        st.settings.insert(130, "300".into());
        st.settings.insert(131, "300".into());
        st.settings.insert(132, "100".into());
        assert_eq!(suggest_for(&st), None);
        st.connection.machine = Some("LKS_TTC-450Ultra".into());
        assert_eq!(suggest_for(&st), Some(("twotrees_ttc450_ultra", SuggestedBy::Name)), "the name wins over travel");
    }
}
