//! Lights that OpenRGB controls, when the user has it running on this PC with its SDK server on.
//!
//! Speaks the oldest version of its protocol, which every OpenRGB understands. Never leaves this PC.
use crate::effects::Rgb;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::Duration;
use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};

pub const PORT: u16 = 6742;
const COUNT: u32 = 0;
const DATA: u32 = 1;
const NAME: u32 = 50;
const COLORS: u32 = 1050;
const TAKE_OVER: u32 = 1100;
/// Far more than any real answer, so a wrong program on this port can't fill the memory.
const MOST: u32 = 4 << 20;

pub struct Device {
    pub name: String,
    pub kind: i32,
    pub leds: usize,
}

impl Device {
    /// Keyboards, mice, headsets, speakers, screens and room lights. The app lights the PC itself.
    pub fn on_the_desk(&self) -> bool {
        matches!(self.kind, 5..=12 | 16..=18 | 20)
    }

    pub fn is_board(&self) -> bool {
        self.kind == 0
    }
}

pub struct OpenRgb {
    line: TcpStream,
    pub devices: Vec<Device>,
}

const NO_CONSOLE: u32 = 0x0800_0000;

/// Only administrators can change this record or the folder it names.
fn program() -> Option<PathBuf> {
    let folder: String = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion").ok()?.get_value("ProgramFilesDir").ok()?;
    Some(Path::new(&folder).join(r"OpenRGB\OpenRGB.exe")).filter(|p| p.is_file())
}

pub fn installed() -> bool {
    program().is_some()
}

/// Windows' own package manager fetches OpenRGB from its authors and checks it. Takes a minute or two.
pub fn install() -> Result<(), String> {
    if installed() {
        return Ok(());
    }
    let args = ["install", "--id", "OpenRGB.OpenRGB", "--exact", "--source", "winget", "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"];
    let done = Command::new("winget").args(args).creation_flags(NO_CONSOLE).status().map_err(|_| "Windows' package manager winget is missing on this PC. You can get OpenRGB from openrgb.org instead.")?;
    if installed() { Ok(()) } else { Err(format!("OpenRGB wasn't installed. Windows' package manager stopped with code {:#x}.", done.code().unwrap_or(0))) }
}

/// OpenRGB running without a window for this app. A copy the user opened is never touched.
#[derive(Default)]
pub struct Helper(Option<Child>);

impl Helper {
    /// False when there is nothing to wait for.
    pub fn start(&mut self) -> bool {
        self.stop();
        self.0 = program().and_then(|p| Command::new(p).args(["--server", "--server-host", "127.0.0.1"]).creation_flags(NO_CONSOLE).spawn().ok());
        self.0.is_some()
    }

    pub fn stop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

type Io<T> = std::io::Result<T>;
fn broken(what: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, what)
}

fn send(line: &mut TcpStream, device: u32, id: u32, data: &[u8]) -> Io<()> {
    let mut p = b"ORGB".to_vec();
    for n in [device, id, data.len() as u32] {
        p.extend(n.to_le_bytes());
    }
    p.extend(data);
    line.write_all(&p)
}

/// The next answer with this id. OpenRGB may announce other things in between.
fn receive(line: &mut TcpStream, id: u32) -> Io<Vec<u8>> {
    for _ in 0..50 {
        let mut head = [0; 16];
        line.read_exact(&mut head)?;
        let n = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        if &head[..4] != b"ORGB" || n(12) > MOST {
            return Err(broken("not OpenRGB"));
        }
        let mut data = vec![0; n(12) as usize];
        line.read_exact(&mut data)?;
        if n(8) == id {
            return Ok(data);
        }
    }
    Err(broken("no answer"))
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (now, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(now)
    }
    fn short(&mut self) -> Option<usize> {
        self.take(2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
    }
    fn int(&mut self) -> Option<i32> {
        self.take(4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn text(&mut self) -> Option<String> {
        let n = self.short()?;
        Some(String::from_utf8_lossy(self.take(n)?).trim_end_matches('\0').trim().to_string())
    }
}

fn device(data: &[u8]) -> Option<Device> {
    let mut r = Reader(data);
    r.int()?;
    let kind = r.int()?;
    let name = r.text()?;
    // description, version, serial number, location
    for _ in 0..4 {
        r.text()?;
    }
    let modes = r.short()?;
    r.int()?;
    for _ in 0..modes {
        r.text()?;
        r.take(9 * 4)?;
        let colors = r.short()?;
        r.take(colors * 4)?;
    }
    for _ in 0..r.short()? {
        r.text()?;
        r.take(4 * 4)?;
        let map = r.short()?;
        r.take(map)?;
    }
    Some(Device { name, kind, leds: r.short()? })
}

impl OpenRgb {
    pub fn connect(at: SocketAddr) -> Io<Self> {
        let mut line = TcpStream::connect_timeout(&at, Duration::from_millis(250))?;
        line.set_nodelay(true)?;
        line.set_read_timeout(Some(Duration::from_secs(2)))?;
        line.set_write_timeout(Some(Duration::from_secs(2)))?;
        send(&mut line, 0, NAME, b"Ultimate Toolset\0")?;
        send(&mut line, 0, COUNT, &[])?;
        let count = receive(&mut line, COUNT)?.first_chunk().map(|b| u32::from_le_bytes(*b)).ok_or_else(|| broken("no count"))?;
        let mut devices = vec![];
        for i in 0..count.min(64) {
            send(&mut line, i, DATA, &[])?;
            devices.push(device(&receive(&mut line, DATA)?).ok_or_else(|| broken("unreadable device"))?);
        }
        Ok(Self { line, devices })
    }

    /// Asks a device to take colours from outside instead of running its own effect.
    pub fn take_over(&mut self, device: usize) -> Io<()> {
        send(&mut self.line, device as u32, TAKE_OVER, &[])
    }

    pub fn show(&mut self, device: usize, colors: &[Rgb]) -> Io<()> {
        let mut data = ((6 + colors.len() * 4) as u32).to_le_bytes().to_vec();
        data.extend((colors.len() as u16).to_le_bytes());
        colors.iter().for_each(|&[r, g, b]| data.extend([r, g, b, 0]));
        send(&mut self.line, device as u32, COLORS, &data)
    }

    /// OpenRGB speaks up only when its list of devices changes, and then the old numbers are no longer right.
    pub fn changed(&self) -> bool {
        let _ = self.line.set_read_timeout(Some(Duration::from_millis(1)));
        let said = !matches!(self.line.peek(&mut [0]), Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut));
        let _ = self.line.set_read_timeout(Some(Duration::from_secs(2)));
        said
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Vec<u8> {
        let mut b = (s.len() as u16 + 1).to_le_bytes().to_vec();
        b.extend(s.bytes());
        b.push(0);
        b
    }

    /// Laid out by hand from OpenRGB's own description of version 0.
    fn sample() -> Vec<u8> {
        let mut b = vec![0; 4];
        b.extend(1i32.to_le_bytes());
        for s in ["Test Memory", "about", "1.0", "", "here"] {
            b.extend(text(s));
        }
        b.extend([1, 0, 0, 0, 0, 0]); // one mode, the active one
        b.extend(text("Direct"));
        b.extend([0; 36]);
        b.extend([2, 0]);
        b.extend([0; 8]);
        b.extend([1, 0]); // one zone
        b.extend(text("Strip"));
        b.extend([0; 16]);
        b.extend([8, 0]);
        b.extend([0; 8]);
        b.extend([10, 0]);
        b
    }

    #[test]
    fn a_device_is_read_and_a_cut_off_one_is_not() {
        let all = sample();
        let d = device(&all).unwrap();
        assert_eq!((d.name.as_str(), d.kind, d.leds, d.on_the_desk()), ("Test Memory", 1, 10, false));
        for n in 0..all.len() {
            assert!(device(&all[..n]).is_none(), "{n}");
        }
    }

    #[test]
    fn a_whole_conversation_works() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = server.local_addr().unwrap();
        let other = std::thread::spawn(move || {
            let (mut s, _) = server.accept().unwrap();
            assert_eq!(receive(&mut s, NAME).unwrap(), b"Ultimate Toolset\0");
            receive(&mut s, COUNT).unwrap();
            // An announcement first, as a real one may do.
            send(&mut s, 0, 100, &[]).unwrap();
            send(&mut s, 0, COUNT, &1u32.to_le_bytes()).unwrap();
            receive(&mut s, DATA).unwrap();
            send(&mut s, 0, DATA, &sample()).unwrap();
            receive(&mut s, TAKE_OVER).unwrap();
            let colors = receive(&mut s, COLORS).unwrap();
            send(&mut s, 0, 100, &[]).unwrap();
            colors
        });
        let mut o = OpenRgb::connect(at).unwrap();
        assert_eq!(o.devices.len(), 1);
        assert!(!o.changed());
        o.take_over(0).unwrap();
        o.show(0, &[[1, 2, 3], [4, 5, 6]]).unwrap();
        assert_eq!(other.join().unwrap(), [14, 0, 0, 0, 2, 0, 1, 2, 3, 0, 4, 5, 6, 0]);
        assert!(o.changed());
        assert!(OpenRgb::connect(at).is_err());
    }
}
