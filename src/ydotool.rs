use std::{io::Write, time::Duration};

use anyhow::{bail, Context};
use log::trace;

use crate::keyboard;

/// How long to wait for the user to release the modifiers (e.g. Shift from Shift+Enter)
const MODIFIER_RELEASE_TIMEOUT: Duration = Duration::from_secs(2);

pub struct Ydotool {
    bin: String,
}

pub fn new(bin: impl Into<String>) -> Ydotool {
    Ydotool { bin: bin.into() }
}

impl Ydotool {
    /// Paste the clipboard contents into the focused window by simulating Ctrl+V
    pub fn paste(&self) -> anyhow::Result<()> {
        trace!("Pasting from clipboard");
        keyboard::wait_for_modifiers_release(MODIFIER_RELEASE_TIMEOUT);
        // "29:1 47:1 47:0 29:0" = Ctrl+V
        // Alternatively, we could use "42:1 110:1 110:0 42:0" = Shift+Insert
        let mut child = std::process::Command::new(&self.bin)
            .arg("key")
            .arg("29:1")
            .arg("47:1")
            .arg("47:0")
            .arg("29:0")
            .spawn()
            .context("Error executing ydotool")?;

        let status = child.wait().context("Error executing ydotool")?;
        if !status.success() {
            bail!("Error executing ydotool");
        }
        Ok(())
    }

    /// Type `content` into the focused window key by key
    pub fn type_text(&self, content: &[u8]) -> anyhow::Result<()> {
        trace!("Typing {} bytes", content.len());
        keyboard::wait_for_modifiers_release(MODIFIER_RELEASE_TIMEOUT);

        // Reading from stdin disables escape sequences, so the text is typed verbatim
        let mut child = std::process::Command::new(&self.bin)
            .arg("type")
            // Half of ydotool's defaults (20ms each); 0 drops/garbles characters
            .arg("--key-delay=10")
            .arg("--key-hold=10")
            .arg("--file=-")
            .stdin(std::process::Stdio::piped())
            .spawn()
            .context("Error executing ydotool")?;

        // Take stdin so it is closed (EOF) once written
        child
            .stdin
            .take()
            .context("Failed to open stdin")?
            .write_all(content)
            .context("Failed to write to stdin")?;

        let status = child.wait().context("Error executing ydotool")?;
        if !status.success() {
            bail!("Error executing ydotool");
        }
        Ok(())
    }
}
