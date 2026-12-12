//! Short sound cues (job done, alarm, tool change, probe touch). Uses the
//! system's own sounds through its player command, so no audio library is
//! needed. Errors are ignored: a missing player only means no sound.

pub const CUES: &[(&str, &str)] = &[
    ("job_done", "Job finished"),
    ("alarm", "Alarm or error"),
    ("tool_change", "Tool change needed"),
    ("probe_ok", "Probe touched"),
    ("approval", "An agent asks for approval"),
];

pub fn play(cue: &str) {
    #[cfg(target_os = "macos")]
    {
        let f = match cue {
            "job_done" => "Glass",
            "alarm" => "Basso",
            "tool_change" => "Ping",
            "approval" => "Submarine",
            _ => "Pop",
        };
        let _ = std::process::Command::new("afplay").arg(format!("/System/Library/Sounds/{f}.aiff")).spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let id = match cue {
            "job_done" => "complete",
            "alarm" => "dialog-error",
            "tool_change" => "dialog-warning",
            "approval" => "dialog-question",
            _ => "message",
        };
        let _ = std::process::Command::new("canberra-gtk-play").args(["-i", id]).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let (f, d) = match cue {
            "job_done" => (880, 300),
            "alarm" => (220, 600),
            "tool_change" => (660, 400),
            "approval" => (990, 250),
            _ => (1200, 120),
        };
        let _ = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &format!("[console]::beep({f},{d})")]).spawn();
    }
}
