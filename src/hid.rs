use crate::Pad;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

const REPORT_LEN: usize = 64;
const DATA_LEN: usize = 60;

pub fn open() -> io::Result<File> {
    let mut last_error = None;
    for entry in fs::read_dir("/sys/class/hidraw")? {
        let entry = entry?;
        let Ok(device) = entry.path().join("device").canonicalize() else {
            continue;
        };
        let Some(interface) = device.parent() else {
            continue;
        };
        let Ok(identity) = fs::read_to_string(device.join("uevent")) else {
            continue;
        };
        let Ok(interface_number) = fs::read_to_string(interface.join("bInterfaceNumber")) else {
            continue;
        };
        if !is_controller(&identity, &interface_number) {
            continue;
        }
        let node = Path::new("/dev").join(entry.file_name());
        match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
            .open(&node)
        {
            Ok(file) => {
                // A node number can be recycled during a detach. Recheck the
                // sysfs link after opening the corresponding device node.
                if entry.path().join("device").canonicalize().as_ref().ok() == Some(&device) {
                    return Ok(file);
                }
            }
            Err(error) => {
                last_error = Some(io::Error::new(
                    error.kind(),
                    format!("{}: {error}", node.display()),
                ));
            }
        }
    }
    Err(last_error.unwrap_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "Legion Go XInput HID interface (17ef:6182 or 17ef:61eb, interface 02) not found",
        )
    }))
}

fn is_controller(identity: &str, interface_number: &str) -> bool {
    interface_number.trim() == "02"
        && identity.lines().any(|line| {
            matches!(
                line,
                "HID_ID=0003:000017EF:00006182" | "HID_ID=0003:000017EF:000061EB"
            )
        })
}

pub fn read(file: &mut File) -> io::Result<Option<Pad>> {
    let mut report = [0; REPORT_LEN];
    // Other report IDs can share the endpoint. Bound the work done here so
    // unrelated packets can't starve the daemon's timers or shutdown handler.
    for _ in 0..32 {
        match file.read(&mut report) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Legion Go HID disconnected",
                ));
            }
            Ok(length) => {
                if let Some(pad) = decode(&report[..length]) {
                    return Ok(Some(pad));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(None),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

// Interface 02 device reports captured from a Legion Go in XInput mode:
// https://www.reddit.com/r/LegionGo/comments/17u5nz4/
// InputPlumber also documents the 60-byte data layout:
// https://github.com/ShadowBlip/InputPlumber/blob/main/src/drivers/legion_go/hid_report.rs
// The report ID is byte zero. The hardware capture labels bytes starting at one.
fn decode(report: &[u8]) -> Option<Pad> {
    if !matches!(report.len(), DATA_LEN | REPORT_LEN) || report[0] != 0x04 || report[2] != 0x74 {
        return None;
    }

    let axes = [report[14], report[15], report[16], report[17]].map(normalize_stick);
    let triggers = [report[22], report[23]].map(|value| f64::from(value) / 255.0);
    let buttons = [
        (18, 0x10, "r3"),
        (18, 0x08, "up"),
        (18, 0x04, "down"),
        (18, 0x02, "left"),
        (18, 0x01, "right"),
        (19, 0x80, "a"),
        (19, 0x40, "b"),
        (19, 0x20, "x"),
        (19, 0x10, "y"),
        (19, 0x08, "lb"),
        (19, 0x04, "lt"),
        (19, 0x02, "rb"),
        (19, 0x01, "rt"),
        (20, 0x80, "y1"),
        (20, 0x40, "y2"),
        (20, 0x01, "start"),
    ]
    .into_iter()
    .filter_map(|(offset, mask, name)| (report[offset] & mask != 0).then_some(name))
    .collect();
    Some(Pad {
        axes,
        triggers,
        buttons,
    })
}

fn normalize_stick(raw: u8) -> f64 {
    let centered = f64::from(raw) - 128.0;
    centered / if centered < 0.0 { 128.0 } else { 127.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn neutral_report() -> [u8; REPORT_LEN] {
        let mut report = [0; REPORT_LEN];
        report[..18].copy_from_slice(&[
            0x04, 0x19, 0x74, 0x01, 0x00, 0x64, 0x04, 0x64, 0x04, 0x01, 0x01, 0x01, 0x02, 0x02,
            0x80, 0x80, 0x80, 0x80,
        ]);
        report[24] = 0x02;
        report[25] = 0x80;
        report[30..34].fill(0x80);
        report
    }

    #[test]
    fn restricts_device_identity_and_interface() {
        let legacy = "DRIVER=hid-generic\nHID_ID=0003:000017EF:00006182\n";
        let updated = "DRIVER=hid-lenovo-go\nHID_ID=0003:000017EF:000061EB\n";
        assert!(is_controller(legacy, "02\n"));
        assert!(is_controller(updated, "02\n"));
        assert!(!is_controller(legacy, "01\n"));
        assert!(!is_controller("HID_ID=0003:000017EF:00006185", "02"));
    }

    #[test]
    fn rejects_other_reports() {
        let mut report = neutral_report();
        assert!(decode(&report[..23]).is_none());
        assert!(decode(&report[..DATA_LEN]).is_some());
        report[0] = 1;
        assert!(decode(&report).is_none());
        report[0] = 4;
        report[2] = 0;
        assert!(decode(&report).is_none());
    }

    #[test]
    fn separates_y1_y2_and_start_from_real_button_masks() {
        let mut report = neutral_report();
        for (byte, buttons) in [
            (0x00, &[][..]),
            (0x80, &["y1"][..]),
            (0x40, &["y2"][..]),
            (0xc1, &["y1", "y2", "start"][..]),
        ] {
            report[20] = byte;
            assert_eq!(decode(&report).unwrap().buttons, buttons);
        }
    }

    #[test]
    fn decodes_axes_and_simultaneous_buttons() {
        let mut report = neutral_report();
        let neutral = decode(&report).unwrap();
        assert_eq!(neutral.axes, [0.0; 4]);
        assert_eq!(neutral.triggers, [0.0; 2]);

        report[14..18].copy_from_slice(&[0x00, 0xff, 0x80, 0x40]);
        report[18] = 0x19;
        report[19] = 0x87;
        report[22..24].copy_from_slice(&[0x40, 0xff]);
        let pad = decode(&report).unwrap();
        assert_eq!(pad.axes, [-1.0, 1.0, 0.0, -0.5]);
        assert_eq!(pad.triggers, [64.0 / 255.0, 1.0]);
        assert_eq!(pad.buttons, ["r3", "up", "right", "a", "lt", "rb", "rt"]);
    }
}
