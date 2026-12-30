//! Desktop backend for InputPlumber's virtual Xbox Elite 2, on x86_64 Linux.
use crate::Pad;
use std::{
    fs::{self, File},
    io::{self, Read},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    process::Command,
    time::{Duration, Instant},
};

pub struct Controller {
    file: File,
    last: Option<Instant>,
}

pub fn open(monitor: bool) -> io::Result<Controller> {
    // Only the managed daemon may change targets. Standalone monitoring
    // must never modify the controller or require a Niri session.
    if !monitor {
        if let Some(helper) = std::env::var_os("LEGION_TARGET") {
            if !Command::new(helper).arg("start").status()?.success() {
                return Err(io::Error::other("waiting for Legion InputPlumber target"));
            }
        }
    }
    let mut matched = None;
    for entry in fs::read_dir("/sys/devices/virtual/input")? {
        let path = entry?.path();
        if fs::read_to_string(path.join("name"))
            .unwrap_or_default()
            .trim()
            != "Microsoft X-Box One Elite 2 pad"
            || fs::read_to_string(path.join("id/vendor"))
                .unwrap_or_default()
                .trim()
                != "045e"
            || fs::read_to_string(path.join("id/product"))
                .unwrap_or_default()
                .trim()
                != "0b00"
        {
            continue;
        }
        for node in fs::read_dir(&path)? {
            let name = node?.file_name();
            if !name.as_encoded_bytes().starts_with(b"event") {
                continue;
            }
            let file = File::options()
                .read(true)
                .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
                .open(std::path::Path::new("/dev/input").join(&name))?;
            if fs::canonicalize(
                std::path::Path::new("/sys/class/input")
                    .join(name)
                    .join("device"),
            )? == path
            {
                if matched.is_some() {
                    return Err(io::Error::other("multiple virtual Elite gamepads"));
                }
                matched = Some(Controller { file, last: None });
            }
        }
    }
    matched.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "virtual Elite gamepad"))
}

fn decode(keys: &[u8; 96], axes: [i32; 8]) -> Pad {
    let mut pad = Pad::default();
    pad.axes = [axes[0], axes[1], axes[3], axes[4]].map(|x| (x as f64 / 32767.).clamp(-1., 1.));
    pad.triggers = [axes[2], axes[5]].map(|x| x as f64 / 255.);
    // InputPlumber maps Legion Y1/Y2 to LeftPaddle1/2 (BTN_TRIGGER_HAPPY7/8).
    for (code, key) in [
        (304, "a"),
        (305, "b"),
        (307, "x"),
        (308, "y"),
        (310, "lb"),
        (311, "rb"),
        (315, "start"),
        (318, "r3"),
        (710, "y1"),
        (711, "y2"),
    ] {
        if keys[code / 8] & (1 << (code % 8)) != 0 {
            pad.buttons.push(key);
        }
    }
    for (pressed, key) in [
        (axes[2] >= 128, "lt"),
        (axes[5] >= 128, "rt"),
        (axes[6] < 0, "left"),
        (axes[6] > 0, "right"),
        (axes[7] < 0, "up"),
        (axes[7] > 0, "down"),
    ] {
        if pressed {
            pad.buttons.push(key);
        }
    }
    pad
}

pub fn read(input: &mut Controller) -> io::Result<Option<Pad>> {
    // evdev emits changes, not periodic HID reports. Refresh held controls
    // before the daemon's 300 ms watchdog and resync even after SYN_DROPPED.
    let mut buf = [0u8; 24 * 64];
    match input.file.read(&mut buf) {
        Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
            if input
                .last
                .is_some_and(|t| t.elapsed() < Duration::from_millis(120))
            {
                return Ok(None);
            }
        }
        Err(e) => return Err(e),
        _ => {}
    }
    let fd = input.file.as_raw_fd();
    let mut keys = [0u8; 96];
    // EVIOCGKEY(96) and EVIOCGABS(axis) from linux/input.h.
    if unsafe { libc::ioctl(fd, 0x80604518u32 as _, keys.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut axes = [0; 8];
    for (value, axis) in axes.iter_mut().zip([0u32, 1, 2, 3, 4, 5, 16, 17]) {
        let mut info = [0i32; 6];
        if unsafe { libc::ioctl(fd, (0x80184540u32 + axis) as _, info.as_mut_ptr()) } < 0 {
            return Err(io::Error::last_os_error());
        }
        *value = info[0];
    }
    input.last = Some(Instant::now());
    Ok(Some(decode(&keys, axes)))
}

#[test]
fn elite_layout() {
    let mut keys = [0; 96];
    for code in [304, 318, 710, 711] {
        keys[code / 8] |= 1 << (code % 8);
    }
    let pad = decode(&keys, [-32768, 0, 127, 32767, 0, 128, -1, 1]);
    assert_eq!(pad.buttons, ["a", "r3", "y1", "y2", "rt", "left", "down"]);
    assert_eq!(pad.axes, [-1., 0., 1., 0.]);
    assert_eq!(decode(&[0; 96], [0; 8]), Pad::default());
}
