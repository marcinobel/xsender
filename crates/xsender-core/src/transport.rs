//! Byte transports to a controller: USB/serial and TCP (grblHAL Ethernet/WiFi, simulator).

use anyhow::{Context, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::pin::Pin;
use tokio::io::{AsyncRead, AsyncWrite};

pub type Reader = Pin<Box<dyn AsyncRead + Send>>;
pub type Writer = Pin<Box<dyn AsyncWrite + Send>>;

/// Where to connect.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    /// Serial / USB port such as `/dev/tty.usbmodem1101` or `COM3`.
    Serial { port: String, #[serde(default = "default_baud")] baud: u32 },
    /// Raw TCP (telnet) such as `192.168.5.1:23`.
    Tcp { address: String },
}

fn default_baud() -> u32 {
    115200
}

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Target::Serial { port, baud } => write!(f, "{port} @ {baud}"),
            Target::Tcp { address } => write!(f, "tcp://{address}"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PortInfo {
    pub port: String,
    pub kind: String,
    pub description: Option<String>,
    /// True for USB chips used on CNC controller boards; others are listed as
    /// "other ports" but can still be chosen.
    pub recognized: bool,
}

/// USB vendor ids of chips found on Grbl/grblHAL boards: Arduino, FTDI, CH340,
/// CP210x, STM32 (ST), Raspberry Pi RP2040/RP2350, Teensy (PJRC), Espressif, Prolific.
pub fn is_cnc_usb_vendor(vid: u16) -> bool {
    matches!(vid, 0x2341 | 0x2A03 | 0x0403 | 0x1A86 | 0x10C4 | 0x0483 | 0x2E8A | 0x16C0 | 0x303A | 0x067B)
}

pub fn list_ports() -> Vec<PortInfo> {
    match tokio_serial::available_ports() {
        Ok(ports) => ports
            .into_iter()
            .map(|p| {
                let mut recognized = false;
                let (kind, description) = match p.port_type {
                    tokio_serial::SerialPortType::UsbPort(u) => (
                        {
                            recognized = is_cnc_usb_vendor(u.vid);
                            "usb".to_string()
                        },
                        Some(format!(
                            "{} {} ({:04x}:{:04x})",
                            u.manufacturer.unwrap_or_default(),
                            u.product.unwrap_or_default(),
                            u.vid,
                            u.pid
                        )),
                    ),
                    tokio_serial::SerialPortType::BluetoothPort => ("bluetooth".into(), None),
                    tokio_serial::SerialPortType::PciPort => ("pci".into(), None),
                    tokio_serial::SerialPortType::Unknown => ("unknown".into(), None),
                };
                PortInfo { port: p.port_name, kind, description, recognized }
            })
            .collect(),
        Err(_) => vec![],
    }
}

pub async fn open(target: &Target) -> Result<(Reader, Writer)> {
    match target {
        Target::Tcp { address } => {
            let s = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                tokio::net::TcpStream::connect(address),
            )
            .await
            .context("TCP connect timed out")?
            .with_context(|| format!("TCP connect to {address}"))?;
            s.set_nodelay(true).ok();
            let (r, w) = s.into_split();
            Ok((Box::pin(r), Box::pin(w)))
        }
        Target::Serial { port, baud } => {
            use tokio_serial::SerialPortBuilderExt;
            let s = tokio_serial::new(port, *baud)
                .timeout(std::time::Duration::from_millis(100))
                .open_native_async()
                .with_context(|| format!("open serial port {port}"))?;
            let (r, w) = tokio::io::split(s);
            Ok((Box::pin(r), Box::pin(w)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cnc_usb_vendors_are_recognized() {
        assert!(is_cnc_usb_vendor(0x2341)); // Arduino Uno (grbl)
        assert!(is_cnc_usb_vendor(0x0483)); // STM32 grblHAL boards
        assert!(is_cnc_usb_vendor(0x1A86)); // CH340 clones
        assert!(!is_cnc_usb_vendor(0x05AC)); // Apple keyboard
        assert!(!is_cnc_usb_vendor(0x046D)); // Logitech mouse
    }
}
