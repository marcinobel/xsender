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
}

impl Sim {
    pub fn binary() -> Option<PathBuf> {
        if let Ok(p) = std::env::var("XSENDER_SIM") {
            return Some(PathBuf::from(p));
        }
        let mut dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        loop {
            let cand = dir.join(".refs/Simulator/build/grblHAL_sim");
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
        let bin = Self::binary().context("grblHAL simulator not found; run scripts/fetch-refs.sh sim")?;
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
        Ok(Sim { child, port, _dir: dir })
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
