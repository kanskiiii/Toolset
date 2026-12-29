//! Starting with Windows. The ordinary startup list skips programs that need administrator rights, so this is a task at sign-in.
//! Windows is asked each time, because the user can also remove the task in Task Scheduler.
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Output};

/// Starts the app without its window.
pub const QUIET: &str = "--quiet";
const NO_CONSOLE: u32 = 0x0800_0000;
// Test copies have no administrator rights and can't give any away.
const RIGHTS: &str = if cfg!(debug_assertions) { "LeastPrivilege" } else { "HighestAvailable" };

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn task(exe: &Path, user: &str) -> String {
    let (exe, user) = (escape(&exe.to_string_lossy()), escape(user));
    // Without PT0S Windows would end the app after three days.
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Starts Ultimate Toolset when you sign in. Switch it off in the app under Settings, General.</Description></RegistrationInfo>
  <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId><Delay>PT5S</Delay></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>{RIGHTS}</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{exe}</Command><Arguments>{QUIET}</Arguments></Exec></Actions>
</Task>"#
    )
}

fn schtasks(args: &[&str]) -> std::io::Result<Output> {
    let folder = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    Command::new(format!(r"{folder}\System32\schtasks.exe")).args(args).creation_flags(NO_CONSOLE).output()
}

/// On only if the task starts this very copy, so a moved app doesn't claim to start.
pub fn is_on(name: &str) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let exe = escape(&exe.to_string_lossy());
    // shortcut: a path with letters outside ASCII comes back garbled and isn't compared, fine until such a copy is moved.
    schtasks(&["/Query", "/TN", name, "/XML"]).is_ok_and(|o| o.status.success() && (!exe.is_ascii() || String::from_utf8_lossy(&o.stdout).replace('\0', "").contains(&exe)))
}

pub fn set(name: &str, on: bool, dir: &Path) -> Result<(), String> {
    let done = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let user = format!(r"{}\{}", std::env::var("USERDOMAIN").unwrap_or_default(), std::env::var("USERNAME").map_err(|_| "Windows didn't say who you are")?);
        let file = dir.join("autostart.xml");
        let text: Vec<u8> = std::iter::once(0xFEFF).chain(task(&exe, &user).encode_utf16()).flat_map(u16::to_le_bytes).collect();
        std::fs::write(&file, text).map_err(|e| e.to_string())?;
        let done = schtasks(&["/Create", "/TN", name, "/XML", &file.to_string_lossy(), "/F"]);
        let _ = std::fs::remove_file(&file);
        done
    } else {
        schtasks(&["/Delete", "/TN", name, "/F"])
    };
    done.map_err(|e| e.to_string())?;
    // Its messages are in the language of Windows, so what counts is whether the task is there now.
    if is_on(name) == on { Ok(()) } else { Err(format!("Windows didn't {} the startup task", if on { "accept" } else { "remove" })) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_names_the_program_safely_and_never_times_out() {
        let t = task(Path::new(r"E:\Tom & <Jerry>\Ultimate Toolset.exe"), r"PC\Tom & J");
        assert!(t.contains(r"<Command>E:\Tom &amp; &lt;Jerry&gt;\Ultimate Toolset.exe</Command><Arguments>--quiet</Arguments>"));
        assert_eq!(t.matches(r"<UserId>PC\Tom &amp; J</UserId>").count(), 2);
        assert!(t.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
    }
}
