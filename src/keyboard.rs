//! Inspect the state of the physical keyboards through evdev (`/dev/input/event*`).
//!
//! Requires read access to the input devices (usually by being in the `input` group).

use std::{
    fs::{self, File},
    os::fd::AsRawFd,
    time::{Duration, Instant},
};

use log::{debug, trace, warn};

/// Linux keycodes (see /usr/include/linux/input-event-codes.h) that act as modifiers.
/// Caps Lock is included because it is commonly remapped to Super/Ctrl.
const MODIFIER_KEYS: &[(usize, &str)] = &[
    (29, "LeftCtrl"),
    (97, "RightCtrl"),
    (42, "LeftShift"),
    (54, "RightShift"),
    (56, "LeftAlt"),
    (100, "RightAlt"),
    (125, "LeftMeta"),
    (126, "RightMeta"),
    (58, "CapsLock"),
];

/// KEY_MAX is 0x2ff, so the key state bitmap is 768 bits long
const KEY_STATE_BYTES: usize = 0x300 / 8;

/// EVIOCGKEY(len) = _IOC(_IOC_READ, 'E', 0x18, len)
const EVIOCGKEY: libc::c_ulong =
    (2 << 30) | ((KEY_STATE_BYTES as libc::c_ulong) << 16) | ((b'E' as libc::c_ulong) << 8) | 0x18;

const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Delay after the release so the compositor processes it before we inject keys
const SETTLE_DELAY: Duration = Duration::from_millis(30);

/// Block until no modifier key is held down on any keyboard, or until `timeout` elapses.
///
/// Injected keystrokes are combined with whatever the user is physically holding, so e.g.
/// typing while Shift is still down (after selecting with Shift+Enter) produces the wrong
/// characters.
pub fn wait_for_modifiers_release(timeout: Duration) {
    let devices = open_devices();
    if devices.is_empty() {
        warn!("Can't read any input device, not waiting for modifiers to be released");
        return;
    }

    let start = Instant::now();
    let mut waited = false;
    loop {
        let held = held_modifiers(&devices);
        if held.is_empty() {
            break;
        }
        if start.elapsed() >= timeout {
            warn!("Modifiers still held after {timeout:?}: {held:?}");
            return;
        }
        if !waited {
            debug!("Waiting for modifiers to be released: {held:?}");
            waited = true;
        }
        std::thread::sleep(POLL_INTERVAL);
    }

    if waited {
        trace!("Modifiers released after {:?}", start.elapsed());
        std::thread::sleep(SETTLE_DELAY);
    }

    // Closing evdev devices takes several ms each, don't make the caller wait for it
    std::thread::spawn(move || drop(devices));
}

fn open_devices() -> Vec<File> {
    let Ok(entries) = fs::read_dir("/dev/input") else {
        return vec![];
    };
    entries
        .filter_map(Result::ok)
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with("event") && has_modifier_keys(&name)
        })
        .filter_map(|e| File::open(e.path()).ok())
        .collect()
}

/// Whether the device can emit any modifier key, according to its capabilities in sysfs.
/// The bitmap is a list of hex words, most significant first.
fn has_modifier_keys(event: &str) -> bool {
    let Ok(caps) = fs::read_to_string(format!("/sys/class/input/{event}/device/capabilities/key"))
    else {
        return false;
    };
    let words = caps
        .split_whitespace()
        .rev()
        .map(|w| u64::from_str_radix(w, 16).unwrap_or(0))
        .collect::<Vec<_>>();
    MODIFIER_KEYS.iter().any(|&(code, _)| {
        words
            .get(code / 64)
            .is_some_and(|w| w & (1 << (code % 64)) != 0)
    })
}

fn held_modifiers(devices: &[File]) -> Vec<&'static str> {
    let mut held = Vec::new();
    for device in devices {
        let mut state = [0u8; KEY_STATE_BYTES];
        // SAFETY: EVIOCGKEY writes at most KEY_STATE_BYTES bytes into `state`
        let res = unsafe { libc::ioctl(device.as_raw_fd(), EVIOCGKEY as _, state.as_mut_ptr()) };
        if res < 0 {
            continue;
        }
        for &(code, name) in MODIFIER_KEYS {
            if state[code / 8] & (1 << (code % 8)) != 0 && !held.contains(&name) {
                held.push(name);
            }
        }
    }
    held
}
