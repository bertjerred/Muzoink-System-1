//! Zero-dependency Linux idle-inhibit guard for live performance (`Awake` toggle).
//!
//! Uses `systemd-inhibit` when available on Arch/Manjaro/systemd desktops so the
//! screen and session stay awake while the toggle is on, and automatically releases
//! the lock on toggle-off or process exit.

use std::process::{Child, Command, Stdio};

pub struct IdleInhibitor {
    child: Option<Child>,
}

impl IdleInhibitor {
    pub fn new() -> Self {
        Self { child: None }
    }

    pub fn set_active(&mut self, active: bool) {
        if active {
            if self.child.is_some() {
                return;
            }
            let spawned = Command::new("systemd-inhibit")
                .args([
                    "--what=idle:sleep",
                    "--who=Muzoink System 1",
                    "--why=Live MIDI synthesizer session",
                    "--mode=block",
                    "sleep",
                    "infinity",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            if let Ok(child) = spawned {
                self.child = Some(child);
            }
        } else {
            self.release();
        }
    }

    pub fn release(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for IdleInhibitor {
    fn drop(&mut self) {
        self.release();
    }
}
