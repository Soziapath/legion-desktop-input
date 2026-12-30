#[cfg_attr(feature = "inputplumber", path = "inputplumber.rs")]
mod hid;
mod mapping;
mod output;
use serde_json::{json, Value};
use std::{
    env, fs,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    thread::sleep,
    time::{Duration, Instant},
};

#[derive(Default, Debug, Clone, PartialEq)]
pub struct Pad {
    pub axes: [f64; 4],
    pub triggers: [f64; 2],
    pub buttons: Vec<&'static str>,
}
#[derive(Debug, PartialEq, Clone)]
pub enum Event {
    Key(u16, bool),
    Rel(u16, i32),
    Action(Value),
    Command(String),
}
static STOP: AtomicBool = AtomicBool::new(false);
extern "C" fn stop(_: i32) {
    STOP.store(true, Ordering::Relaxed)
}

fn path(names: &[&str], suffix: &str) -> PathBuf {
    for (i, key) in names.iter().enumerate() {
        if let Some(p) = env::var_os(key).filter(|p| !p.is_empty()) {
            let mut p = PathBuf::from(p);
            if i == 0 {
                return p;
            }
            if *key == "HOME" {
                p.push(suffix)
            }
            return p.join("legion-desktop-input");
        }
    }
    PathBuf::new()
}
fn merge(base: &mut Value, v: Value) {
    if let (Some(a), Some(b)) = (base.as_object_mut(), v.as_object()) {
        if ["key", "action", "command", "disabled"]
            .iter()
            .any(|k| b.contains_key(*k))
            || (b.contains_key("relative")
                && (a.contains_key("negative") || a.contains_key("positive")))
            || ((b.contains_key("negative") || b.contains_key("positive"))
                && a.contains_key("relative"))
            || a.contains_key("disabled")
        {
            *base = v;
            return;
        }
        for (k, v) in b {
            merge(a.entry(k).or_insert(Value::Null), v.clone())
        }
    } else {
        *base = v
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        libc::umask(0o077);
    }
    let config = path(&["APP_CONFIG_DIR", "XDG_CONFIG_HOME", "HOME"], ".config");
    let mut file = config.join("config.json");
    let mut explicit = false;
    let mut mode = String::new();
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => {
                file = args.next().ok_or("missing config file")?.into();
                explicit = true
            }
            "--help" | "-h" => {
                println!("legion-desktop-input [--config FILE] [--check | --monitor | --defaults | paths]");
                return Ok(());
            }
            "paths" => {
                for (name, p) in [
                    (
                        "data",
                        path(
                            &["APP_DATA_DIR", "PROJECT_DATA_HOME", "XDG_DATA_HOME", "HOME"],
                            ".local/share",
                        ),
                    ),
                    ("config", config),
                    (
                        "state",
                        path(&["APP_STATE_DIR", "XDG_STATE_HOME", "HOME"], ".local/state"),
                    ),
                    (
                        "cache",
                        path(&["APP_CACHE_DIR", "XDG_CACHE_HOME", "HOME"], ".cache"),
                    ),
                    ("runtime", path(&["APP_RUNTIME_DIR", "XDG_RUNTIME_DIR"], "")),
                ] {
                    if !p.as_os_str().is_empty() && !p.is_absolute() {
                        return Err("expected absolute storage path".into());
                    }
                    println!("{name}={}", p.display())
                }
                return Ok(());
            }
            "--check" | "--monitor" | "--defaults" => mode = arg,
            _ => return Err(format!("unknown argument {arg}").into()),
        }
    }
    let mut settings: Value = serde_json::from_str(include_str!("../default.json"))?;
    settings["commands"] = json!({"launcher":["fuzzel"],"terminal":["foot"],"keyboard":["pkill","-USR1","-x","wvkbd-mobintl"],"gaming":["steamosctl","switch-to-game-mode"]});
    if mode == "--defaults" {
        println!("{}", serde_json::to_string_pretty(&settings)?);
        return Ok(());
    }
    if explicit || file.try_exists()? {
        merge(&mut settings, serde_json::from_slice(&fs::read(file)?)?)
    }
    let commands = settings
        .as_object_mut()
        .ok_or("expected config object")?
        .remove("commands")
        .unwrap();
    for argv in commands
        .as_object()
        .ok_or("expected commands object")?
        .values()
    {
        if !argv
            .as_array()
            .is_some_and(|a| !a.is_empty() && a.iter().all(Value::is_string))
        {
            return Err("expected nonempty command array".into());
        }
    }
    let mut engine = mapping::Engine::new(settings)?;
    if mode == "--check" {
        println!("valid configuration");
        return Ok(());
    }
    let monitor = mode == "--monitor";
    if !monitor && env::var_os("NIRI_SOCKET").is_none() {
        return Err("run in a Niri session".into());
    }
    unsafe {
        for sig in [libc::SIGTERM, libc::SIGINT] {
            libc::signal(sig, stop as *const () as libc::sighandler_t);
        }
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(32);
    std::thread::spawn(move || {
        for event in rx {
            if let Err(e) = output::dispatch(event, &commands) {
                eprintln!("action: {e}")
            }
        }
    });
    let mut last_error = String::new();
    let runtime = path(&["APP_RUNTIME_DIR", "XDG_RUNTIME_DIR"], "");
    let mut layer = String::new();
    let lock = if !monitor && runtime.is_absolute() {
        fs::create_dir_all(&runtime)?;
        let file = fs::File::create(runtime.join("daemon.lock"))?;
        if unsafe {
            libc::flock(
                std::os::fd::AsRawFd::as_raw_fd(&file),
                libc::LOCK_EX | libc::LOCK_NB,
            )
        } != 0
        {
            return Err("another daemon holds the session lock".into());
        }
        let _ = fs::remove_file(runtime.join("layer"));
        Some(file)
    } else {
        None
    };
    while !STOP.load(Ordering::Relaxed) {
        #[cfg(feature = "inputplumber")]
        let opened = hid::open(monitor);
        #[cfg(not(feature = "inputplumber"))]
        let opened = hid::open();
        let mut input = match opened {
            Ok(f) => f,
            Err(e) => {
                if last_error != e.to_string() {
                    eprintln!("waiting for controller: {e}");
                    last_error = e.to_string()
                }
                sleep(Duration::from_millis(750));
                continue;
            }
        };
        last_error.clear();
        let mut devices = if monitor {
            None
        } else {
            Some(output::Devices::new()?)
        };
        let mut state = Pad::default();
        let mut last = Instant::now();
        let mut received = last;
        while !STOP.load(Ordering::Relaxed) {
            let now = Instant::now();
            let dt = now.duration_since(last);
            last = now;
            if dt > Duration::from_secs(1) {
                break;
            }
            let fresh = match hid::read(&mut input) {
                Ok(Some(p)) => {
                    if monitor && state != p {
                        println!("{p:?}")
                    }
                    state = p;
                    received = now;
                    true
                }
                Ok(None) => false,
                Err(e) => {
                    eprintln!("controller: {e}");
                    break;
                }
            };
            if received.elapsed() > Duration::from_millis(300) {
                state = Pad::default()
            }
            if let Some(d) = devices.as_mut() {
                for e in engine.tick(&state, dt.as_secs_f64().min(0.04)) {
                    match e {
                        Event::Key(..) | Event::Rel(..) => d.emit(e)?,
                        _ => {
                            if tx.try_send(e).is_err() {
                                eprintln!("action queue full")
                            }
                        }
                    }
                }
            }
            if lock.is_some() && layer != engine.layer() {
                layer = engine.layer().to_owned();
                fs::write(runtime.join("layer.tmp"), &layer)?;
                fs::rename(runtime.join("layer.tmp"), runtime.join("layer"))?;
            }
            if !fresh {
                sleep(Duration::from_millis(4))
            }
        }
        if let Some(mut d) = devices {
            layer.clear();
            if lock.is_some() {
                let _ = fs::remove_file(runtime.join("layer"));
            }
            for e in engine.reset() {
                d.emit(e)?
            }
        }
        sleep(Duration::from_millis(100))
    }
    Ok(())
}

#[test]
fn overrides() {
    let mut v = json!({"a":{"key":1},"rx":{"relative":0,"sensitivity":2}});
    merge(
        &mut v,
        json!({"a":{"command":"terminal"},"rx":{"sensitivity":3}}),
    );
    assert_eq!(
        v,
        json!({"a":{"command":"terminal"},"rx":{"relative":0,"sensitivity":3}})
    );
}
