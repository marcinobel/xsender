//! A tiny stand-in for a classic Grbl 1.1 board over TCP, for behaviour the
//! grblHAL simulator cannot show (grbl banner, silent boards, Y-axis rotary).

use std::sync::{Arc, Mutex};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// Prints `Grbl 1.1h ['$' for help]` and answers `$I` with a grbl version.
    Grbl11,
    /// Never says what it is (no banner, `$I` answers only `ok`).
    Silent,
    /// A grblHAL board with two spindles (PWM and a Modbus VFD).
    HalTwoSpindles,
}

pub struct FakeGrbl {
    pub address: String,
    /// Every line received (real-time bytes excluded).
    pub received: Arc<Mutex<Vec<String>>>,
}

pub async fn start(kind: Kind) -> FakeGrbl {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = l.local_addr().unwrap().to_string();
    let received = Arc::new(Mutex::new(Vec::new()));
    let rec = received.clone();
    tokio::spawn(async move {
        while let Ok((s, _)) = l.accept().await {
            let rec = rec.clone();
            tokio::spawn(async move {
                let (r, mut w) = s.into_split();
                if kind == Kind::Grbl11 {
                    let _ = w.write_all(b"\r\nGrbl 1.1h ['$' for help]\r\n").await;
                }
                let mut r = BufReader::new(r);
                let mut buf = Vec::new();
                loop {
                    let mut b = [0u8; 1];
                    match tokio::io::AsyncReadExt::read(&mut r, &mut b).await {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                    match b[0] {
                        b'?' => {
                            let _ = w.write_all(b"<Idle|MPos:0.000,0.000,0.000|FS:0,0|WCO:0.000,0.000,0.000>\r\n").await;
                        }
                        b'\n' => {
                            let line = String::from_utf8_lossy(&buf).trim().to_string();
                            buf.clear();
                            if line.is_empty() {
                                continue;
                            }
                            rec.lock().unwrap().push(line.clone());
                            let reply: String = match line.as_str() {
                                "$I" if kind == Kind::Grbl11 => "[VER:1.1h.20190825:]\r\n[OPT:V,15,128]\r\nok\r\n".into(),
                                "$I" if kind == Kind::HalTwoSpindles => "[VER:1.1f.20250101:]\r\n[OPT:VNML+,100,1024,3,0]\r\n[FIRMWARE:grblHAL]\r\nok\r\n".into(),
                                "$spindles" if kind == Kind::HalTwoSpindles => "0 - PWM, active as spindle 0\r\n1 - Huanyang VFD\r\nok\r\n".into(),
                                "$$" => "$0=10\r\n$1=25\r\n$22=0\r\n$100=250.000\r\n$101=250.000\r\n$102=250.000\r\n$110=500.000\r\n$130=200.000\r\n$131=200.000\r\n$132=200.000\r\nok\r\n".into(),
                                "$#" => "[G54:0.000,0.000,0.000]\r\n[G92:0.000,0.000,0.000]\r\n[TLO:0.000]\r\n[PRB:0.000,0.000,0.000:0]\r\nok\r\n".into(),
                                "$G" => "[GC:G0 G54 G17 G21 G90 G94 M5 M9 T0 F0 S0]\r\nok\r\n".into(),
                                _ => "ok\r\n".into(),
                            };
                            let _ = w.write_all(reply.as_bytes()).await;
                        }
                        b'\r' => {}
                        c if c >= 0x80 || c == 0x18 || c == b'!' || c == b'~' => {}
                        c => buf.push(c),
                    }
                }
            });
        }
    });
    FakeGrbl { address, received }
}
