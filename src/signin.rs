//! Starting at sign-in without the wait. Explorer opens what is in the "Run"
//! list late: it waits until the PC is idle, for minutes when much starts at
//! once. A scheduled task of the user's own runs at the sign-in itself, and
//! needs no administrator. The Run entry (`autostart.rs`) stays beside it: where
//! a task isn't allowed the app starts as before, else the second copy ends.
//!
//! The Store's copy has no task: Windows starts that one itself.

use std::ffi::c_void;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW};
use windows::Win32::System::TaskScheduler::{ITaskFolder, ITaskService, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN, TaskScheduler};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::WindowsAndMessaging::GetShellWindow;
use windows::core::{BSTR, PWSTR, Result, w};

use crate::log;

/// Written into the task: another number makes copies write theirs again.
const MARK: &str = "Starts PixelPerch at sign-in (1)";
/// How often Explorer is looked at while it starts, and for how long at most.
const LOOK: Duration = Duration::from_millis(50);
const AT_MOST: Duration = Duration::from_secs(20);

/// What the last `apply` asked for.
static WANTED: Mutex<Option<bool>> = Mutex::new(None);
/// Held while the scheduler is asked, one after the other.
static ASKING: Mutex<()> = Mutex::new(());

/// Notes what is wanted now; whether that is news.
fn is_news(wanted: &mut Option<bool>, on: bool) -> bool {
    wanted.replace(on) != Some(on)
}

/// Adds or removes the task for this exe. Asks the scheduler on a thread, and
/// only when the switch changed: every saved setting comes through here.
pub fn apply(on: bool) {
    if !is_news(&mut WANTED.lock().unwrap_or_else(|e| e.into_inner()), on) {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    crate::net::spawn("sign-in task", move || {
        let _one_by_one = ASKING.lock().unwrap_or_else(|e| e.into_inner());
        // Switched back meanwhile: what counts is how it is now.
        let on = WANTED.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or(on);
        let done = if on { add(&exe) } else { delete() };
        if let Err(e) = done {
            log::debug(&format!("sign-in task: {e}; the Run entry does it"));
        }
    });
}

/// When the app is removed from this PC.
pub fn remove() {
    // COM may not be there on the caller's thread.
    let (tx, rx) = std::sync::mpsc::channel();
    crate::net::spawn("sign-in task", move || {
        if let Err(e) = delete() {
            log::debug(&format!("sign-in task stays: {e}"));
        }
        let _ = tx.send(());
    });
    let _ = rx.recv_timeout(Duration::from_secs(10));
}

fn add(exe: &Path) -> Result<()> {
    let user = user_sid()?;
    let folder = folder()?;
    let name = BSTR::from(task_name(&user));
    unsafe {
        // One the user switched off in Windows' Task Scheduler stays off.
        if let Ok(xml) = folder.GetTask(&name).and_then(|t| t.Xml())
            && is_ours(&String::from_utf16_lossy(&xml), exe)
        {
            return Ok(());
        }
        let none = VARIANT::default();
        folder.RegisterTask(&name, &BSTR::from(task_xml(exe, &user)), TASK_CREATE_OR_UPDATE.0, &none, &none, TASK_LOGON_INTERACTIVE_TOKEN, &none)?;
    }
    Ok(())
}

fn delete() -> Result<()> {
    let folder = folder()?;
    let name = BSTR::from(task_name(&user_sid()?));
    unsafe {
        if folder.GetTask(&name).is_err() {
            return Ok(());
        }
        folder.DeleteTask(&name, 0)
    }
}

fn folder() -> Result<ITaskFolder> {
    unsafe {
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let none = VARIANT::default();
        service.Connect(&none, &none, &none, &none)?;
        service.GetFolder(&BSTR::from("\\"))
    }
}

/// Everybody's tasks share one place, so each user's has its own name.
fn task_name(user: &str) -> String {
    format!("PixelPerch {user}")
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn command_line(exe: &Path) -> String {
    format!("<Command>{}</Command>", escaped(&exe.display().to_string()))
}

/// Whether a task already is the one we would write for `exe`.
fn is_ours(xml: &str, exe: &Path) -> bool {
    xml.contains(MARK) && xml.contains(&command_line(exe))
}

/// The trigger names the user: without that, only an administrator may add it.
/// Left alone, a task wouldn't start on battery, would end after three days,
/// and would run below the usual priority (7; 4 is a normal program's).
fn task_xml(exe: &Path, user: &str) -> String {
    let (command, flag) = (command_line(exe), crate::launch::SIGN_IN);
    format!(
        r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Description>{MARK}</Description></RegistrationInfo>
<Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger></Triggers>
<Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings>
<MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>
<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
<Priority>4</Priority>
</Settings>
<Actions Context="Author"><Exec>{command}<Arguments>{flag}</Arguments></Exec></Actions>
</Task>"#
    )
}

/// Who runs this, as "S-1-5-21-...".
fn user_sid() -> Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        // u64s, as the structure in it must be aligned.
        let mut buf = [0u64; 32];
        let mut len = 0;
        let read = GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr().cast::<c_void>()), size_of_val(&buf) as u32, &mut len);
        let _ = CloseHandle(token);
        read?;
        let mut text = PWSTR::null();
        ConvertSidToStringSidW((*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text)?;
        let sid = text.to_string().unwrap_or_default();
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(sid)
    }
}

/// Whether the user switched the app off among the startup apps in Windows'
/// Settings or Task Manager. That holds back the Run entry only, so a copy the
/// task started asks for itself.
pub fn is_switched_off() -> bool {
    let mut data = [0u8; 32];
    let mut len = data.len() as u32;
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, crate::autostart::VALUE, RRF_RT_REG_BINARY, None, Some(data.as_mut_ptr().cast()), Some(&mut len)) };
    read.is_ok() && says_off(&data[..(len as usize).min(data.len())])
}

/// Windows writes 2 for on and 3 for off, then when it was switched off.
fn says_off(data: &[u8]) -> bool {
    data.first().is_some_and(|b| b & 1 == 1)
}

/// The task may be quicker than Explorer. The dock reads and hides Windows'
/// taskbar, so that has to be there first; Explorer also takes a desktop that
/// already has a taskbar for one that is running.
pub fn wait_for_windows() {
    // A task starts in System32; what the dock opens would start there too.
    if let Some(home) = std::env::var_os("USERPROFILE") {
        let _ = std::env::set_current_dir(home);
    }
    let from = Instant::now();
    while !is_ready() {
        if from.elapsed() >= AT_MOST {
            log::debug("sign-in: Windows' taskbar didn't come; starting without it");
            return;
        }
        std::thread::sleep(LOOK);
    }
}

fn is_ready() -> bool {
    !unsafe { GetShellWindow() }.is_invalid() && crate::taskbar::explorer::is_up()
}

#[cfg(test)]
mod tests {
    use super::*;

    const USER: &str = "S-1-5-21-1-2-3-1001";

    #[test]
    fn the_task_is_the_users_own_and_starts_the_exe_quietly() {
        let xml = task_xml(Path::new(r"E:\My Apps\pixelperch.exe"), USER);
        assert!(xml.contains(r"<Command>E:\My Apps\pixelperch.exe</Command><Arguments>--startup</Arguments>"));
        let trigger = xml.split_once("<LogonTrigger>").unwrap().1.split_once("</LogonTrigger>").unwrap().0;
        assert!(trigger.contains(USER), "a trigger for everybody needs an administrator");
    }

    #[test]
    fn the_task_also_starts_on_battery_and_is_never_ended() {
        let xml = task_xml(Path::new("a.exe"), USER);
        assert!(xml.contains("<DisallowStartIfOnBatteries>false<") && xml.contains("<StopIfGoingOnBatteries>false<"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S<"));
    }

    #[test]
    fn a_task_is_written_again_only_for_another_exe_or_an_older_text() {
        let exe = Path::new(r"E:\Tom & Co\pixelperch.exe");
        let xml = task_xml(exe, USER);
        assert!(xml.contains(r"E:\Tom &amp; Co\pixelperch.exe"));
        assert!(is_ours(&xml, exe));
        assert!(!is_ours(&xml, Path::new(r"C:\pixelperch.exe")));
        assert!(!is_ours(&xml.replace(MARK, "Starts PixelPerch"), exe));
    }

    #[test]
    fn the_scheduler_is_asked_at_the_start_and_when_the_switch_changes() {
        let mut wanted = None;
        let news = [true, true, false, false, true].map(|on| is_news(&mut wanted, on));
        assert_eq!(news, [true, false, true, false, true]);
        assert!(is_news(&mut None, false), "one left behind is taken away at the start");
    }

    #[test]
    fn switched_off_in_task_manager_is_told_from_on_and_from_never_touched() {
        assert!(says_off(&[3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8]));
        assert!(!says_off(&[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]) && !says_off(&[6]) && !says_off(&[]));
    }

    /// Live check (run with --ignored): adds the task for this test's exe,
    /// reads it back and removes it. It is never started.
    #[test]
    #[ignore]
    fn live_task_is_added_and_removed() {
        unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) }.unwrap();
        let exe = std::env::current_exe().unwrap();
        let there = || unsafe { folder().unwrap().GetTask(&BSTR::from(task_name(&user_sid().unwrap()))) };
        assert!(there().is_err(), "a real one is there: leave it alone");
        add(&exe).unwrap();
        let xml = String::from_utf16_lossy(&unsafe { there().unwrap().Xml() }.unwrap());
        println!("{xml}");
        let ours = is_ours(&xml, &exe);
        delete().unwrap();
        assert!(ours && there().is_err());
    }
}
