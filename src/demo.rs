//! A made-up network for trying the app without Tailscale.

use crate::{
    backend::Backend,
    model::{Device, Network},
};
use anyhow::{Result, ensure};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

#[derive(Default)]
pub struct Demo {
    cancelled: AtomicBool,
}

impl Demo {
    pub fn new() -> Demo {
        Demo::default()
    }

    /// Takes about a second, like a small transfer.
    fn pretend(&self) -> Result<()> {
        for _ in 0..50 {
            ensure!(!self.cancelled.load(Ordering::Relaxed), "Cancelled");
            thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }
}

impl Backend for Demo {
    fn network(&self) -> Result<Network> {
        let devices = [
            ("studio-laptop", "macOS", true),
            ("pixel-phone", "android", true),
            ("living-room-pc", "windows", true),
            ("backup-server", "linux", false),
            ("old-tablet", "iOS", false),
        ];
        Ok(Network {
            state: "Running".into(),
            devices: devices
                .into_iter()
                .zip(1..)
                .map(|((name, os, online), n)| Device {
                    id: format!("demo-{n}"),
                    name: name.into(),
                    os: os.into(),
                    address: format!("100.64.0.{n}"),
                    online,
                    can_receive: online,
                })
                .collect(),
        })
    }

    fn send(&self, _file: &Path, _to: &Device) -> Result<()> {
        self.pretend()
    }

    fn receive(&self, _into: &Path) -> Result<String> {
        self.pretend()?;
        Ok("Demo: 2 files would be saved to Downloads".into())
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn demo_has_online_and_offline_devices() {
        let devices = Demo::new().network().unwrap().devices;
        assert!(devices.iter().any(|d| d.can_receive));
        assert!(devices.iter().any(|d| !d.online && !d.can_receive));
    }

    #[test]
    fn receive_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        Demo::new().receive(dir.path()).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn cancelled_demo_does_not_send() {
        let demo = Demo::new();
        let device = demo.network().unwrap().devices.remove(0);
        demo.cancel();
        let start = Instant::now();
        assert!(demo.send(Path::new("/a"), &device).is_err());
        assert!(start.elapsed() < Duration::from_millis(500));
    }
}
