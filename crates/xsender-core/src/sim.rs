//! Starts the patched grblHAL simulator for tests and demos.
//!
//! The binary is found at `$XSENDER_SIM` or `<workspace>/.refs/Simulator/build/grblHAL_sim`
//! (built by `scripts/fetch-refs.sh sim`).

use anyhow::{bail, Context, Result};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub struct Sim {
    child: Child,
    pub port: u16,
    _dir: PathBuf,
    _slot: slots::Slot,
}

impl Sim {
    pub fn binary() -> Option<PathBuf> {
        Self::binary_for(3)
    }

    /// The simulator built for `axes` axes (3, or 4 with an A axis: build4).
    pub fn binary_for(axes: u8) -> Option<PathBuf> {
        if let Ok(p) = std::env::var(if axes == 4 { "XSENDER_SIM4" } else { "XSENDER_SIM" }) {
            return Some(PathBuf::from(p));
        }
        let build = if axes == 4 { "build4" } else { "build" };
        let mut dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        loop {
            let cand = dir.join(format!(".refs/Simulator/{build}/grblHAL_sim"));
            if cand.exists() {
                return Some(cand);
            }
            if !dir.pop() {
                return None;
            }
        }
    }

    /// Starts a simulator. `time_factor` 1.0 is real time, 0 is as fast as possible.
    /// `probe_box` is `xmin,xmax,ymin,ymax,ztop` in machine mm.
    pub fn start(time_factor: f64, probe_box: Option<&str>) -> Result<Sim> {
        Self::start_axes(time_factor, probe_box, 3)
    }

    /// Like [`Sim::start`], with a 3- or 4-axis (XYZA) simulator.
    pub fn start_axes(time_factor: f64, probe_box: Option<&str>, axes: u8) -> Result<Sim> {
        // Real-time simulators starve each other when many run at once.
        let slot = slots::take();
        let bin = Self::binary_for(axes).context("grblHAL simulator not found; run scripts/fetch-refs.sh sim")?;
        let port = free_port()?;
        let dir = std::env::temp_dir().join(format!("xsender-sim-{}-{port}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let mut cmd = Command::new(bin);
        cmd.args(["-n", "-p", &port.to_string(), "-t", &time_factor.to_string()])
            .args(["-s", "/dev/null", "-b", "/dev/null"])
            .arg("-e")
            .arg(dir.join("EEPROM.DAT"))
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(b) = probe_box {
            cmd.env("XSENDER_SIM_PROBE", b);
        }
        let child = cmd.spawn().context("start simulator")?;
        // The simulator ignores SIGTERM and keeps running when its parent dies
        // (for example a test run that is killed). A watchdog force-stops it
        // as soon as this process is gone.
        let _ = Command::new("/bin/sh")
            .arg("-c")
            .arg("while kill -0 \"$0\" 2>/dev/null && kill -0 \"$1\" 2>/dev/null; do sleep 1; done; kill -9 \"$1\" 2>/dev/null")
            .arg(std::process::id().to_string())
            .arg(child.id().to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let start = Instant::now();
        while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            if start.elapsed() > Duration::from_secs(10) {
                bail!("simulator did not open port {port}");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        // The probe connection above may be taken as the client; give the sim a moment
        // to notice it closed before the real client connects.
        std::thread::sleep(Duration::from_millis(300));
        Ok(Sim { child, port, _dir: dir, _slot: slot })
    }

    pub fn address(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    /// Kills the simulator (used to test a lost connection).
    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Sim {
    fn drop(&mut self) {
        self.kill();
        let _ = std::fs::remove_dir_all(&self._dir);
    }
}

fn free_port() -> Result<u16> {
    let l = std::net::TcpListener::bind("127.0.0.1:0")?;
    Ok(l.local_addr()?.port())
}

/// Caps simulators running in one process (`XSENDER_MAX_SIMS`, default 4).
mod slots {
    use std::sync::{Condvar, Mutex};
    static USED: Mutex<usize> = Mutex::new(0);
    static FREED: Condvar = Condvar::new();

    fn max() -> usize {
        std::env::var("XSENDER_MAX_SIMS").ok().and_then(|v| v.parse().ok()).unwrap_or(4)
    }

    /// Held by a running simulator; frees the slot when dropped.
    pub struct Slot;
    impl Drop for Slot {
        fn drop(&mut self) {
            give();
        }
    }

    pub fn take() -> Slot {
        let mut n = USED.lock().unwrap();
        while *n >= max() {
            n = FREED.wait(n).unwrap();
        }
        *n += 1;
        Slot
    }

    fn give() {
        let mut n = USED.lock().unwrap();
        *n = n.saturating_sub(1);
        FREED.notify_one();
    }
}
