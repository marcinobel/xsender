//! Parsing what a Grbl / grblHAL controller sends back.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub type V3 = [f64; 3];

/// One line received from the controller.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    Ok,
    Error(u32),
    Alarm(u32),
    Status(StatusReport),
    /// Startup banner, e.g. `GrblHAL 1.1f ['$' or '$HELP' for help]`.
    Welcome { firmware: Firmware, version: String },
    /// `$n=value`
    Setting(u32, String),
    /// `[KEY:value]` feedback such as `[MSG:..]`, `[G54:..]`, `[PRB:..]`, `[GC:..]`, `[VER:..]`.
    Bracket { key: String, value: String },
    Other(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Firmware {
    Grbl,
    GrblHal,
}

/// Parsed `<...>` real-time status report. Fields absent in a report are `None`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StatusReport {
    pub state: String,
    pub substate: Option<i32>,
    pub mpos: Option<V3>,
    pub wpos: Option<V3>,
    pub wco: Option<V3>,
    pub a_axis: Option<f64>,
    /// (planner blocks free, rx bytes free)
    pub buffer: Option<(u32, u32)>,
    pub line: Option<u32>,
    pub feed: Option<f64>,
    pub spindle: Option<f64>,
    /// (feed %, rapid %, spindle %)
    pub overrides: Option<(u32, u32, u32)>,
    /// Accessory flags: S (cw), C (ccw), F (flood), M (mist). Empty string = all off.
    pub accessories: Option<String>,
    /// Input pins: X Y Z P D H R S ...
    pub pins: Option<String>,
    /// grblHAL `H:` homed flag.
    pub homed: Option<bool>,
    /// grblHAL `TLR:` tool length reference set.
    pub tlr: Option<bool>,
    /// grblHAL `T:` current tool.
    pub tool: Option<u32>,
}

fn parse_v(s: &str) -> Option<Vec<f64>> {
    s.split(',').map(|p| p.trim().parse::<f64>().ok()).collect()
}

fn v3(s: &str) -> Option<(V3, Option<f64>)> {
    let v = parse_v(s)?;
    if v.len() < 3 {
        return None;
    }
    Some(([v[0], v[1], v[2]], v.get(3).copied()))
}

pub fn parse_status(s: &str) -> Option<StatusReport> {
    let inner = s.strip_prefix('<')?.strip_suffix('>')?;
    let mut parts = inner.split('|');
    let st = parts.next()?;
    let mut r = StatusReport::default();
    if let Some((name, sub)) = st.split_once(':') {
        r.state = name.to_string();
        r.substate = sub.parse().ok();
    } else {
        r.state = st.to_string();
    }
    for p in parts {
        let (k, v) = p.split_once(':').unwrap_or((p, ""));
        match k {
            "MPos" => {
                if let Some((x, a)) = v3(v) {
                    r.mpos = Some(x);
                    r.a_axis = a;
                }
            }
            "WPos" => {
                if let Some((x, a)) = v3(v) {
                    r.wpos = Some(x);
                    r.a_axis = a;
                }
            }
            "WCO" => r.wco = v3(v).map(|x| x.0),
            "Bf" => {
                let b = parse_v(v)?;
                if b.len() >= 2 {
                    r.buffer = Some((b[0] as u32, b[1] as u32));
                }
            }
            "Ln" => r.line = v.parse().ok(),
            "F" => r.feed = v.parse().ok(),
            "FS" => {
                let b = parse_v(v)?;
                r.feed = b.first().copied();
                r.spindle = b.get(1).copied();
            }
            "Ov" => {
                let b = parse_v(v)?;
                if b.len() >= 3 {
                    r.overrides = Some((b[0] as u32, b[1] as u32, b[2] as u32));
                }
            }
            "A" => r.accessories = Some(v.to_string()),
            "Pn" => r.pins = Some(v.to_string()),
            "H" => r.homed = v.split(',').next().map(|x| x == "1"),
            "TLR" => r.tlr = Some(v == "1"),
            "T" => r.tool = v.parse().ok(),
            _ => {}
        }
    }
    Some(r)
}

pub fn parse_line(line: &str) -> Incoming {
    let l = line.trim();
    if l == "ok" {
        return Incoming::Ok;
    }
    if let Some(c) = l.strip_prefix("error:") {
        return Incoming::Error(c.trim().parse().unwrap_or(0));
    }
    if let Some(c) = l.strip_prefix("ALARM:") {
        return Incoming::Alarm(c.trim().parse().unwrap_or(0));
    }
    if l.starts_with('<') && l.ends_with('>') {
        if let Some(s) = parse_status(l) {
            return Incoming::Status(s);
        }
    }
    if let Some(rest) = l.strip_prefix("GrblHAL ") {
        return Incoming::Welcome {
            firmware: Firmware::GrblHal,
            version: rest.split_whitespace().next().unwrap_or("").to_string(),
        };
    }
    if let Some(rest) = l.strip_prefix("Grbl ") {
        return Incoming::Welcome {
            firmware: Firmware::Grbl,
            version: rest.split_whitespace().next().unwrap_or("").to_string(),
        };
    }
    if l.starts_with('$') {
        if let Some((k, v)) = l[1..].split_once('=') {
            if let Ok(n) = k.parse::<u32>() {
                return Incoming::Setting(n, v.to_string());
            }
        }
    }
    if l.starts_with('[') && l.ends_with(']') {
        let inner = &l[1..l.len() - 1];
        let (k, v) = inner.split_once(':').unwrap_or((inner, ""));
        return Incoming::Bracket { key: k.to_string(), value: v.to_string() };
    }
    Incoming::Other(l.to_string())
}

/// Parses `[PRB:x,y,z:1]` values into (position, success).
pub fn parse_probe(value: &str) -> Option<(V3, bool)> {
    let (pos, ok) = value.rsplit_once(':')?;
    let (p, _) = v3(pos)?;
    Some((p, ok.trim() == "1"))
}

/// Parses a coordinate list like `0.000,1.000,2.000`.
pub fn parse_coords(value: &str) -> Option<V3> {
    let first = value.split(':').next()?;
    v3(first).map(|x| x.0)
}

/// `[TLO:…]` from `$#`: one value is the Z offset, three are X, Y and Z.
pub fn parse_tlo(value: &str) -> Option<V3> {
    let v = parse_v(value.split(':').next()?)?;
    match v.as_slice() {
        [z] => Some([0.0, 0.0, *z]),
        [x, y, z, ..] => Some([*x, *y, *z]),
        _ => None,
    }
}

/// Real-time command bytes (sent outside the line buffer).
pub mod rt {
    pub const STATUS: u8 = b'?';
    pub const HOLD: u8 = b'!';
    pub const RESUME: u8 = b'~';
    pub const RESET: u8 = 0x18;
    pub const SAFETY_DOOR: u8 = 0x84;
    pub const JOG_CANCEL: u8 = 0x85;
    pub const FEED_100: u8 = 0x90;
    pub const FEED_PLUS_10: u8 = 0x91;
    pub const FEED_MINUS_10: u8 = 0x92;
    pub const FEED_PLUS_1: u8 = 0x93;
    pub const FEED_MINUS_1: u8 = 0x94;
    pub const RAPID_100: u8 = 0x95;
    pub const RAPID_50: u8 = 0x96;
    pub const RAPID_25: u8 = 0x97;
    pub const SPINDLE_100: u8 = 0x99;
    pub const SPINDLE_PLUS_10: u8 = 0x9A;
    pub const SPINDLE_MINUS_10: u8 = 0x9B;
    pub const SPINDLE_PLUS_1: u8 = 0x9C;
    pub const SPINDLE_MINUS_1: u8 = 0x9D;
    pub const SPINDLE_STOP: u8 = 0x9E;
    pub const FLOOD_TOGGLE: u8 = 0xA0;
    pub const MIST_TOGGLE: u8 = 0xA1;
    /// grblHAL: complete status report (all fields).
    pub const STATUS_FULL: u8 = 0x87;
    /// grblHAL: acknowledge a tool change.
    pub const TOOL_ACK: u8 = 0xA3;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tlo_with_one_value_is_the_z_offset() {
        // Classic Grbl and grblHAL send one value for the Z tool length offset.
        assert_eq!(parse_tlo("2.500"), Some([0.0, 0.0, 2.5]));
        assert_eq!(parse_tlo("1.000,2.000,3.000"), Some([1.0, 2.0, 3.0]));
        assert_eq!(parse_tlo("x"), None);
    }

    #[test]
    fn status_grblhal() {
        let r = parse_status("<Hold:0|MPos:-1.000,-1.000,-15.152|Bf:98,1023|FS:500,12000|Ov:100,50,100|A:SF|H:1|Pn:XP>").unwrap();
        assert_eq!(r.state, "Hold");
        assert_eq!(r.substate, Some(0));
        assert_eq!(r.mpos, Some([-1.0, -1.0, -15.152]));
        assert_eq!(r.buffer, Some((98, 1023)));
        assert_eq!(r.feed, Some(500.0));
        assert_eq!(r.spindle, Some(12000.0));
        assert_eq!(r.overrides, Some((100, 50, 100)));
        assert_eq!(r.accessories.as_deref(), Some("SF"));
        assert_eq!(r.homed, Some(true));
        assert_eq!(r.pins.as_deref(), Some("XP"));
    }

    #[test]
    fn lines() {
        assert_eq!(parse_line("ok\r"), Incoming::Ok);
        assert_eq!(parse_line("error:20"), Incoming::Error(20));
        assert_eq!(parse_line("ALARM:9"), Incoming::Alarm(9));
        assert_eq!(parse_line("$110=500.000"), Incoming::Setting(110, "500.000".into()));
        assert!(matches!(parse_line("Grbl 1.1h ['$' for help]"), Incoming::Welcome { firmware: Firmware::Grbl, .. }));
        assert!(matches!(parse_line("GrblHAL 1.1f ['$' or '$HELP' for help]"), Incoming::Welcome { firmware: Firmware::GrblHal, .. }));
        match parse_line("[PRB:-1.000,-1.000,-60.000:1]") {
            Incoming::Bracket { key, value } => {
                assert_eq!(key, "PRB");
                assert_eq!(parse_probe(&value), Some(([-1.0, -1.0, -60.0], true)));
            }
            x => panic!("{x:?}"),
        }
        match parse_line("[HOME:0.000,0.000,0.000:0]") {
            Incoming::Bracket { value, .. } => assert_eq!(parse_coords(&value), Some([0.0; 3])),
            x => panic!("{x:?}"),
        }
    }
}
