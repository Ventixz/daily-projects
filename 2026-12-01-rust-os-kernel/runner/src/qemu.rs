//! Starting QEMU, collecting the serial output, typing on its keyboard and
//! reading its exit status.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// QEMU exits with `(value << 1) | 1` for a value written to isa-debug-exit.
pub const EXIT_SUCCESS: i32 = (0x10 << 1) | 1;
pub const EXIT_FAILED: i32 = (0x11 << 1) | 1;
pub const EXIT_NO_LONG_MODE: i32 = (0x12 << 1) | 1;

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub append: Option<String>,
    pub cpu: Option<String>,
    /// `-display` backend: gtk, sdl, curses (VGA text in the terminal), none.
    /// [`Qemu::spawn`] defaults to none; [`command`] leaves it to QEMU.
    pub display: Option<String>,
    /// Create a monitor socket so we can send keys and take screenshots.
    pub monitor: bool,
}

pub struct Qemu {
    child: Child,
    output: Arc<Mutex<String>>,
    monitor: Option<UnixStream>,
    monitor_path: Option<PathBuf>,
}

fn qemu_binary() -> String {
    std::env::var("QEMU").unwrap_or_else(|_| "qemu-system-x86_64".into())
}

pub fn command(image: &Path, opts: &Options) -> Command {
    let mut cmd = Command::new(qemu_binary());
    cmd.arg("-kernel").arg(image);
    cmd.args(["-m", "128M", "-no-reboot", "-device", "isa-debug-exit,iobase=0xf4,iosize=0x04"]);
    if let Some(a) = &opts.append {
        cmd.args(["-append", a]);
    }
    if let Some(c) = &opts.cpu {
        cmd.args(["-cpu", c]);
    }
    if let Some(d) = &opts.display {
        cmd.args(["-display", d]);
    }
    cmd
}

impl Qemu {
    /// Starts QEMU with the serial port on a pipe we read in the background.
    pub fn spawn(image: &Path, opts: &Options) -> std::io::Result<Qemu> {
        let mut cmd = command(image, opts);
        if opts.display.is_none() {
            cmd.args(["-display", "none"]);
        }
        cmd.args(["-serial", "stdio"]);
        let monitor_path = opts.monitor.then(|| {
            static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            std::env::temp_dir().join(format!("kernel-monitor-{}-{n}.sock", std::process::id()))
        });
        if let Some(p) = &monitor_path {
            let _ = std::fs::remove_file(p);
            cmd.arg("-monitor").arg(format!("unix:{},server=on,wait=off", p.display()));
        }
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn()?;

        let output = Arc::new(Mutex::new(String::new()));
        for stream in [
            Box::new(child.stdout.take().unwrap()) as Box<dyn Read + Send>,
            Box::new(child.stderr.take().unwrap()),
        ] {
            let output = Arc::clone(&output);
            thread::spawn(move || {
                let mut reader = BufReader::new(stream);
                let mut buf = Vec::new();
                while let Ok(n) = reader.read_until(b'\n', &mut buf) {
                    if n == 0 {
                        break;
                    }
                    output.lock().unwrap().push_str(&String::from_utf8_lossy(&buf));
                    buf.clear();
                }
            });
        }

        let mut q = Qemu {
            child,
            output,
            monitor: None,
            monitor_path,
        };
        if let Some(p) = q.monitor_path.clone() {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                match UnixStream::connect(&p) {
                    Ok(s) => {
                        let mut drain = s.try_clone()?;
                        thread::spawn(move || {
                            let mut sink = [0u8; 1024];
                            while matches!(drain.read(&mut sink), Ok(n) if n > 0) {}
                        });
                        q.monitor = Some(s);
                        break;
                    }
                    Err(e) if Instant::now() > deadline => return Err(e),
                    Err(_) => thread::sleep(Duration::from_millis(20)),
                }
            }
        }
        Ok(q)
    }

    pub fn output(&self) -> String {
        self.output.lock().unwrap().clone()
    }

    /// Waits until the serial output contains `needle`.
    pub fn wait_for(&mut self, needle: &str, timeout: Duration) -> Result<(), String> {
        let deadline = Instant::now() + timeout;
        loop {
            if self.output().contains(needle) {
                return Ok(());
            }
            if let Ok(Some(status)) = self.child.try_wait() {
                return Err(format!("QEMU exited ({status}) before printing {needle:?}. Output:\n{}", self.output()));
            }
            if Instant::now() > deadline {
                return Err(format!("timed out waiting for {needle:?}. Output so far:\n{}", self.output()));
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn monitor_command(&mut self, command: &str) -> std::io::Result<()> {
        let m = self.monitor.as_mut().expect("QEMU was started without a monitor");
        m.write_all(command.as_bytes())?;
        m.write_all(b"\n")
    }

    /// Types `text` on the emulated PS/2 keyboard.
    pub fn type_text(&mut self, text: &str) -> std::io::Result<()> {
        for c in text.chars() {
            let key = key_name(c).unwrap_or_else(|| panic!("no QEMU key name for {c:?}"));
            // A short hold time; the guest sees a make code then a break code.
            self.monitor_command(&format!("sendkey {key} 10"))?;
            thread::sleep(Duration::from_millis(30));
        }
        Ok(())
    }

    /// Waits for QEMU to exit and returns its status code and all output.
    /// Kills it if it takes longer than `timeout`.
    pub fn wait_exit(mut self, timeout: Duration) -> Result<(i32, String), String> {
        let deadline = Instant::now() + timeout;
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    // Give the reader threads a moment to collect the tail.
                    thread::sleep(Duration::from_millis(50));
                    return Ok((status.code().unwrap_or(-1), self.output()));
                }
                Ok(None) if Instant::now() > deadline => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    return Err(format!("QEMU did not exit within {timeout:?}. Output:\n{}", self.output()));
                }
                Ok(None) => thread::sleep(Duration::from_millis(20)),
                Err(e) => return Err(e.to_string()),
            }
        }
    }
}

impl Drop for Qemu {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(p) = &self.monitor_path {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// QEMU's `sendkey` names for the characters our tests type.
pub fn key_name(c: char) -> Option<String> {
    let name = match c {
        'a'..='z' | '0'..='9' => c.to_string(),
        'A'..='Z' => format!("shift-{}", c.to_ascii_lowercase()),
        ' ' => "spc".into(),
        '\n' => "ret".into(),
        '\x08' => "backspace".into(),
        '-' => "minus".into(),
        '_' => "shift-minus".into(),
        '=' => "equal".into(),
        '.' => "dot".into(),
        ',' => "comma".into(),
        '/' => "slash".into(),
        '!' => "shift-1".into(),
        '?' => "shift-slash".into(),
        _ => return None,
    };
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names() {
        assert_eq!(key_name('a').as_deref(), Some("a"));
        assert_eq!(key_name('H').as_deref(), Some("shift-h"));
        assert_eq!(key_name(' ').as_deref(), Some("spc"));
        assert_eq!(key_name('\n').as_deref(), Some("ret"));
        assert_eq!(key_name('~'), None);
    }

    #[test]
    fn exit_codes_follow_isa_debug_exit() {
        assert_eq!((EXIT_SUCCESS, EXIT_FAILED, EXIT_NO_LONG_MODE), (33, 35, 37));
    }
}
