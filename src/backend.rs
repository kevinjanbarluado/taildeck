//! What the app needs from Tailscale, so the demo and tests can stand in for it.

use crate::model::{Device, Network};
use anyhow::Result;
use std::path::Path;

pub trait Backend: Send + Sync {
    fn network(&self) -> Result<Network>;
    /// Sends one file and waits until it arrives or fails.
    fn send(&self, file: &Path, to: &Device) -> Result<()>;
    /// Moves waiting files into a folder and returns a message for the user.
    fn receive(&self, into: &Path) -> Result<String>;
    /// Stops the current transfer and refuses any later ones.
    fn cancel(&self);
}
