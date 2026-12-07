//! Descriptions that grblHAL reports about itself: settings (`$ES`), setting
//! groups (`$EG`), alarm texts (`$EA`) and error texts (`$EE`).

use schemars::JsonSchema;
use serde::Serialize;
use std::collections::BTreeMap;

/// `$ES` data types (grblHAL `setting_datatype_t`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SettingKind {
    Bool,
    Bitfield,
    ExclusiveBitfield,
    RadioButtons,
    AxisMask,
    Integer,
    Decimal,
    String,
    Password,
    Ipv4,
    Other,
}

impl SettingKind {
    fn from_code(c: u32) -> SettingKind {
        match c {
            0 => SettingKind::Bool,
            1 => SettingKind::Bitfield,
            2 => SettingKind::ExclusiveBitfield,
            3 => SettingKind::RadioButtons,
            4 => SettingKind::AxisMask,
            5 => SettingKind::Integer,
            6 => SettingKind::Decimal,
            7 => SettingKind::String,
            8 => SettingKind::Password,
            9 => SettingKind::Ipv4,
            _ => SettingKind::Other,
        }
    }
}

#[derive(Debug, Clone, Serialize, JsonSchema, PartialEq)]
pub struct FwSetting {
    pub id: u32,
    pub group: u32,
    pub name: String,
    pub unit: String,
    pub kind: SettingKind,
    /// Bit or option names for bitfields and radio buttons; number format otherwise.
    pub format: String,
    pub min: Option<String>,
    pub max: Option<String>,
}

impl FwSetting {
    /// Bit/option labels for bitfield and radio-button settings.
    pub fn options(&self) -> Vec<String> {
        match self.kind {
            SettingKind::Bitfield | SettingKind::ExclusiveBitfield | SettingKind::RadioButtons => {
                self.format.split(',').map(|s| s.trim().to_string()).collect()
            }
            _ => vec![],
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, JsonSchema)]
pub struct FwInfo {
    pub settings: BTreeMap<u32, FwSetting>,
    pub groups: BTreeMap<u32, String>,
    pub alarms: BTreeMap<u32, String>,
    pub errors: BTreeMap<u32, String>,
}

fn bracket<'a>(line: &'a str, tag: &str) -> Option<&'a str> {
    line.strip_prefix('[')?.strip_suffix(']')?.strip_prefix(tag)?.strip_prefix(':')
}

impl FwInfo {
    /// Reads every line of `$ES`, `$EG`, `$EA` and `$EE` replies.
    pub fn absorb(&mut self, line: &str) {
        let line = line.trim();
        if let Some(v) = bracket(line, "SETTING") {
            // id|group|name|unit|datatype|format|min|max|...
            let f: Vec<&str> = v.split('|').collect();
            if f.len() >= 6 {
                if let Ok(id) = f[0].parse() {
                    let opt = |i: usize| f.get(i).filter(|s| !s.is_empty()).map(|s| s.to_string());
                    self.settings.insert(
                        id,
                        FwSetting {
                            id,
                            group: f[1].parse().unwrap_or(0),
                            name: f[2].to_string(),
                            unit: f[3].to_string(),
                            kind: SettingKind::from_code(f[4].parse().unwrap_or(99)),
                            format: f[5].to_string(),
                            min: opt(6),
                            max: opt(7),
                        },
                    );
                }
            }
        } else if let Some(v) = bracket(line, "SETTINGGROUP") {
            let f: Vec<&str> = v.split('|').collect();
            if let (Some(id), Some(name)) = (f.first().and_then(|s| s.parse().ok()), f.get(2)) {
                self.groups.insert(id, name.to_string());
            }
        } else if let Some(v) = bracket(line, "ALARMCODE") {
            let f: Vec<&str> = v.splitn(3, '|').collect();
            if let (Some(id), Some(text)) = (f.first().and_then(|s| s.parse().ok()), f.get(2)) {
                self.alarms.insert(id, text.to_string());
            }
        } else if let Some(v) = bracket(line, "ERRORCODE") {
            let f: Vec<&str> = v.splitn(3, '|').collect();
            if let (Some(id), Some(text)) = (f.first().and_then(|s| s.parse().ok()), f.get(2)) {
                if !text.is_empty() {
                    self.errors.insert(id, text.to_string());
                }
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.settings.is_empty() && self.alarms.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_grblhal_enumerations() {
        let mut f = FwInfo::default();
        for l in [
            "[SETTING:0|36|Step pulse time|microseconds|6|#0.0|2.0||0|0]",
            "[SETTING:9|6|PWM spindle options||2|Enable,RPM controls spindle enable signal,Disable laser mode capability|||0|0]",
            "[SETTING:3|36|Step direction invert||4||||0|0]",
            "[SETTINGGROUP:11|0|Homing]",
            "[ALARMCODE:1||Hard limit has been triggered. Re-homing is highly recommended.]",
            "[ERRORCODE:0||]",
            "[ERRORCODE:20||Unsupported or invalid g-code command found in block.]",
        ] {
            f.absorb(l);
        }
        let s0 = &f.settings[&0];
        assert_eq!((s0.name.as_str(), s0.unit.as_str(), s0.kind, s0.min.as_deref()), ("Step pulse time", "microseconds", SettingKind::Decimal, Some("2.0")));
        assert_eq!(f.settings[&9].options().len(), 3);
        assert_eq!(f.settings[&3].kind, SettingKind::AxisMask);
        assert_eq!(f.groups[&11], "Homing");
        assert!(f.alarms[&1].starts_with("Hard limit"));
        assert!(!f.errors.contains_key(&0));
        assert!(f.errors[&20].contains("Unsupported"));
    }
}
