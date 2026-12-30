use crate::Event;
use serde_json::{json, Value};
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Write},
    os::{fd::AsRawFd, unix::net::UnixStream},
    process::Command,
    time::Duration,
};

pub struct Devices {
    mouse: File,
    keyboard: File,
}
fn device(mouse: bool) -> io::Result<File> {
    let f = File::options().write(true).open("/dev/uinput")?;
    // Linux uinput.h _IOW('U', nr, int), x86_64.
    let set = |nr: u32, code: i32| -> io::Result<()> {
        if unsafe { libc::ioctl(f.as_raw_fd(), (0x40045500u32 + nr) as _, code) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    };
    set(100, 1)?;
    if mouse {
        set(100, 2)?;
        for code in [0, 1, 6, 8] {
            set(102, code)?
        }
    }
    for code in if mouse { 272..=276 } else { 1..=248 } {
        set(101, code)?
    }
    let mut setup: libc::uinput_setup = unsafe { std::mem::zeroed() };
    setup.id.bustype = 6;
    let name = if mouse {
        "Legion Desktop Mouse"
    } else {
        "Legion Desktop Keyboard"
    };
    for (dst, b) in setup.name.iter_mut().zip(name.bytes()) {
        *dst = b as _
    }
    unsafe {
        if libc::ioctl(f.as_raw_fd(), 0x405c5503, &setup) < 0
            || libc::ioctl(f.as_raw_fd(), 0x5501) < 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(f)
}
impl Devices {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            mouse: device(true)?,
            keyboard: device(false)?,
        })
    }
    pub fn emit(&mut self, e: Event) -> io::Result<()> {
        let (f, kind, code, value) = match e {
            Event::Key(c, v) => (
                if c >= 272 {
                    &mut self.mouse
                } else {
                    &mut self.keyboard
                },
                1u16,
                c,
                i32::from(v),
            ),
            Event::Rel(c, v) => (&mut self.mouse, 2u16, c, v),
            _ => unreachable!(),
        };
        // Two x86_64 input_events with zero timestamps, ending in SYN_REPORT.
        let mut buf = [0u8; 48];
        buf[16..18].copy_from_slice(&kind.to_ne_bytes());
        buf[18..20].copy_from_slice(&code.to_ne_bytes());
        buf[20..24].copy_from_slice(&value.to_ne_bytes());
        f.write_all(&buf)
    }
}

fn send(mut s: UnixStream, action: Value) -> io::Result<()> {
    let timeout = Some(Duration::from_millis(500));
    s.set_read_timeout(timeout)?;
    s.set_write_timeout(timeout)?;
    writeln!(s, "{}", json!({"Action":action}))?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line)?;
    let reply: Value = serde_json::from_str(&line)?;
    if reply.get("Ok").is_none() {
        return Err(io::Error::other(line));
    }
    Ok(())
}

pub fn dispatch(e: Event, commands: &Value) -> io::Result<()> {
    match e {
        Event::Action(action) => send(
            UnixStream::connect(
                std::env::var_os("NIRI_SOCKET")
                    .ok_or_else(|| io::Error::other("missing NIRI_SOCKET"))?,
            )?,
            action,
        ),
        Event::Command(name) => {
            let args = commands[&name]
                .as_array()
                .filter(|a| !a.is_empty() && a.iter().all(Value::is_string))
                .ok_or_else(|| io::Error::other(format!("invalid command {name}")))?;
            let mut argv = args.iter().map(|s| s.as_str().unwrap());
            let mut cmd = Command::new(argv.next().unwrap());
            cmd.args(argv);
            std::thread::spawn(move || {
                if name == "gaming" {
                    let confirmed = Command::new("zenity")
                        .args([
                            "--question",
                            "--text=End the desktop session and return to Gaming Mode?",
                        ])
                        .status();
                    match confirmed {
                        Ok(s) if s.success() => (),
                        Ok(_) => return,
                        Err(e) => {
                            eprintln!("Cannot confirm Gaming Mode: {e}");
                            return;
                        }
                    }
                }
                match cmd.status() {
                    Ok(s) if s.success() => (),
                    result => eprintln!("{name}: {result:?}"),
                }
            });
            Ok(())
        }
        _ => unreachable!(),
    }
}

#[test]
fn ipc_framing() {
    let (client, server) = UnixStream::pair().unwrap();
    let t = std::thread::spawn(move || {
        let mut r = BufReader::new(server);
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        assert_eq!(line, "{\"Action\":{\"FocusColumnLeft\":{}}}\n");
        writeln!(r.get_mut(), "{{\"Ok\":\"Handled\"}}").unwrap();
    });
    send(client, json!({"FocusColumnLeft":{}})).unwrap();
    t.join().unwrap();
}
