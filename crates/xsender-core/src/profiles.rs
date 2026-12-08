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
        MachineProfile {
            id: "twotrees_ttc450_ultra",
            name: "TwoTrees TTC450 Ultra",
            maker: "TwoTrees",
            travel: Some([460.0, 460.0, 100.0]),
            settings: vec![(110, "3000"), (111, "3000"), (112, "3000"), (120, "500"), (121, "500"), (122, "500"), (130, "460"), (131, "460"), (132, "100")],
            rotary: Some(tt_rotary(
                RotaryPort::AAxis,
                "Dedicated A-axis socket at the rear: A moves go to A, never to Y. TwoTrees rotary: 3-jaw chuck, 4:1 gear, 4–60 mm stock, axis 50 mm above the bed.",
            )),
            controller: "TwoTrees board, grbl, USB at 115200; max 3000 mm/min, 500 mm/s²",
            notes: "Steps per mm are not published, so they are not written: calibrate with Tools > Calibrate.",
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
        assert_eq!(suggest(Some([460.0, 460.0, 100.0])), Some("twotrees_ttc450_ultra"));
        assert_eq!(suggest(Some([450.0, 450.0, 80.0])), Some("twotrees_ttc450"));
        assert_eq!(suggest(Some([300.0, 300.0, 100.0])), None);
        let ultra = get("twotrees_ttc450_ultra").unwrap();
        assert!(ultra.settings.iter().all(|(k, _)| !(100..=103).contains(k)), "no guessed steps per mm");
        let r = ultra.rotary.unwrap();
        assert_eq!(r.port, RotaryPort::AAxis);
        assert!(r.resolution_estimated);
    }
}
