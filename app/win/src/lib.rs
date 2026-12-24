//! The Win32 calls the app needs, declared by hand and linked with `raw-dylib`
//! (no import libraries are needed when cross-compiling from WSL). Window handles
//! are passed as `isize`. A crate of its own, apart from the app's Tauri, so that
//! its tests reach the real Windows behind laurel_app_core's traits (the game
//! detector's [`Win32`] platform); it holds nothing on other systems.
#![cfg(windows)]

mod platform;

pub use platform::Win32;

use std::ffi::c_void;

#[repr(C)]
#[derive(Default)]
struct SystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    millis: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// POINT.
#[repr(C)]
#[derive(Default)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Default)]
struct MonitorInfo {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
}

/// MONITORINFOEXW: MONITORINFO and the monitor's device name, for its display mode.
#[repr(C)]
struct MonitorInfoEx {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
    device: [u16; 32],
}

/// DEVMODEW, of which only the display fields are read.
#[repr(C)]
struct DevMode {
    device_name: [u16; 32],
    spec_version: u16,
    driver_version: u16,
    size: u16,
    driver_extra: u16,
    fields: u32,
    position: [i32; 2],
    orientation: u32,
    fixed_output: u32,
    color: i16,
    duplex: i16,
    y_resolution: i16,
    tt_option: i16,
    collate: i16,
    form_name: [u16; 32],
    log_pixels: u16,
    bits_per_pel: u32,
    pels_width: u32,
    pels_height: u32,
    display_flags: u32,
    display_frequency: u32,
    icm_method: u32,
    icm_intent: u32,
    media_type: u32,
    dither_type: u32,
    reserved1: u32,
    reserved2: u32,
    panning_width: u32,
    panning_height: u32,
}
const _: () = assert!(std::mem::size_of::<DevMode>() == 220);

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

/// FOLDERID_Videos.
const FOLDERID_VIDEOS: Guid = Guid(0x18989B1D, 0x99B5, 0x455B, [0x84, 0x1C, 0xAB, 0x7C, 0x74, 0xE4, 0xDD, 0xFC]);
/// FOLDERID_Downloads.
const FOLDERID_DOWNLOADS: Guid = Guid(0x374DE290, 0x123F, 0x4565, [0x91, 0x64, 0x39, 0xC4, 0x92, 0x5E, 0x46, 0x7B]);

/// SHFILEOPSTRUCTW (natural alignment on 64-bit Windows).
#[repr(C)]
struct ShFileOp {
    hwnd: isize,
    func: u32,
    from: *const u16,
    to: *const u16,
    flags: u16,
    any_aborted: i32,
    name_mappings: *mut c_void,
    progress_title: *const u16,
}

#[link(name = "version", kind = "raw-dylib")]
extern "system" {
    fn GetFileVersionInfoSizeW(file: *const u16, handle: *mut u32) -> u32;
    fn GetFileVersionInfoW(file: *const u16, handle: u32, len: u32, data: *mut c_void) -> i32;
    fn VerQueryValueW(block: *const c_void, sub_block: *const u16, buffer: *mut *mut c_void, len: *mut u32) -> i32;
}

#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLocalTime(time: *mut SystemTime);
    fn GetDiskFreeSpaceExW(dir: *const u16, free_to_caller: *mut u64, total: *mut u64, total_free: *mut u64) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn GetModuleHandleW(name: *const u16) -> isize;
    fn GetCurrentProcess() -> isize;
    fn WaitForSingleObject(handle: isize, ms: u32) -> u32;
    fn GetLastError() -> u32;
    fn QueryFullProcessImageNameW(process: isize, flags: u32, name: *mut u16, size: *mut u32) -> i32;
    fn CloseHandle(handle: isize) -> i32;
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
    fn GetUserDefaultUILanguage() -> u16;
    fn GetFileAttributesW(path: *const u16) -> u32;
    fn CreateMutexW(attributes: *const c_void, initial_owner: i32, name: *const u16) -> isize;
    fn CreateEventW(attributes: *const c_void, manual_reset: i32, initial_state: i32, name: *const u16) -> isize;
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> isize;
    fn SetEvent(event: isize) -> i32;
    fn SetFileAttributesW(path: *const u16, attributes: u32) -> i32;
    fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> isize;
    fn SetInformationJobObject(job: isize, class: u32, info: *const c_void, length: u32) -> i32;
    fn AssignProcessToJobObject(job: isize, process: isize) -> i32;
}

#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtQueryInformationProcess(process: isize, class: u32, info: *mut c_void, length: u32, returned: *mut u32) -> i32;
}

#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: isize, path: *mut *mut u16) -> i32;
    fn SHFileOperationW(op: *mut ShFileOp) -> i32;
    fn SHUpdateRecycleBinIcon();
    fn ShellExecuteExW(info: *mut ShellExecuteInfo) -> i32;
}

#[link(name = "winhttp", kind = "raw-dylib")]
extern "system" {
    fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> isize;
    fn WinHttpSetTimeouts(handle: isize, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
    fn WinHttpConnect(session: isize, server: *const u16, port: u16, reserved: u32) -> isize;
    fn WinHttpOpenRequest(connect: isize, verb: *const u16, object: *const u16, version: *const u16, referrer: *const u16, accept: *const *const u16, flags: u32) -> isize;
    fn WinHttpSendRequest(request: isize, headers: *const u16, headers_len: u32, optional: *const c_void, optional_len: u32, total_len: u32, context: usize) -> i32;
    fn WinHttpReceiveResponse(request: isize, reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(request: isize, info: u32, name: *const u16, buffer: *mut c_void, len: *mut u32, index: *mut u32) -> i32;
    fn WinHttpReadData(request: isize, buffer: *mut c_void, to_read: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(handle: isize) -> i32;
}

#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoTaskMemFree(p: *mut c_void);
}

#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegSetKeyValueW(key: isize, subkey: *const u16, name: *const u16, kind: u32, data: *const c_void, len: u32) -> i32;
    fn RegDeleteKeyValueW(key: isize, subkey: *const u16, name: *const u16) -> i32;
    fn RegGetValueW(key: isize, subkey: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, len: *mut u32) -> i32;
    fn OpenProcessToken(process: isize, access: u32, token: *mut isize) -> i32;
    fn GetTokenInformation(token: isize, class: u32, info: *mut c_void, len: u32, returned: *mut u32) -> i32;
    fn ConvertSidToStringSidW(sid: *mut c_void, text: *mut *mut u16) -> i32;
}

#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetSystemMetrics(index: i32) -> i32;
    fn GetSystemMetricsForDpi(index: i32, dpi: u32) -> i32;
    fn GetDpiForSystem() -> u32;
    fn GetForegroundWindow() -> isize;
    fn GetWindowRect(hwnd: isize, rect: *mut Rect) -> i32;
    fn GetClientRect(hwnd: isize, rect: *mut Rect) -> i32;
    fn ClientToScreen(hwnd: isize, point: *mut Point) -> i32;
    fn MonitorFromWindow(hwnd: isize, flags: u32) -> isize;
    /// Takes a MonitorInfo or a MonitorInfoEx, told apart by its size field.
    fn GetMonitorInfoW(monitor: isize, info: *mut c_void) -> i32;
    fn EnumDisplayMonitors(dc: isize, clip: *const Rect, callback: extern "system" fn(isize, isize, *mut Rect, isize) -> i32, param: isize) -> i32;
    fn EnumDisplaySettingsW(device: *const u16, mode: u32, dev_mode: *mut DevMode) -> i32;
    fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
    fn SetWindowLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
    fn SetWindowPos(hwnd: isize, insert_after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
    fn IsWindowVisible(hwnd: isize) -> i32;
    fn IsIconic(hwnd: isize) -> i32;
    fn IsWindow(hwnd: isize) -> i32;
    fn EnumWindows(callback: extern "system" fn(isize, isize) -> i32, param: isize) -> i32;
    fn GetWindow(hwnd: isize, cmd: u32) -> isize;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn GetWindowTextW(hwnd: isize, text: *mut u16, max: i32) -> i32;
    fn GetClassNameW(hwnd: isize, name: *mut u16, max: i32) -> i32;
    fn RegisterClassExW(class: *const WndClassExW) -> u16;
    fn CreateWindowExW(ex_style: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: isize, menu: isize, instance: isize, param: *mut c_void) -> isize;
    fn DefWindowProcW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
    fn GetMessageW(msg: *mut Msg, hwnd: isize, min: u32, max: u32) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
    fn SendMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
    fn RegisterRawInputDevices(devices: *const RawInputDevice, count: u32, size: u32) -> i32;
    fn GetRawInputData(input: isize, command: u32, data: *mut c_void, size: *mut u32, header_size: u32) -> u32;
    fn GetRawInputDeviceInfoW(device: isize, command: u32, data: *mut c_void, size: *mut u32) -> u32;
    fn GetAsyncKeyState(vk: i32) -> i16;
    fn MapVirtualKeyW(code: u32, map_type: u32) -> u32;
    fn SendInput(count: u32, inputs: *const KeyInput, size: i32) -> u32;
    fn SetWindowDisplayAffinity(hwnd: isize, affinity: u32) -> i32;
    fn GetWindowDisplayAffinity(hwnd: isize, affinity: *mut u32) -> i32;
}

#[link(name = "dwmapi", kind = "raw-dylib")]
extern "system" {
    fn DwmGetWindowAttribute(hwnd: isize, attribute: u32, value: *mut c_void, size: u32) -> i32;
}

#[link(name = "shcore", kind = "raw-dylib")]
extern "system" {
    fn GetDpiForMonitor(monitor: isize, kind: u32, dpi_x: *mut u32, dpi_y: *mut u32) -> i32;
}

#[link(name = "winmm", kind = "raw-dylib")]
extern "system" {
    fn PlaySoundW(sound: *const c_void, module: isize, flags: u32) -> i32;
}

const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;
const GWL_EXSTYLE: i32 = -20;
pub const WS_EX_TOPMOST: isize = 0x0000_0008;
pub const WS_EX_TRANSPARENT: isize = 0x0000_0020;
pub const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
pub const WS_EX_APPWINDOW: isize = 0x0004_0000;
pub const WS_EX_LAYERED: isize = 0x0008_0000;
pub const WS_EX_NOACTIVATE: isize = 0x0800_0000;
const HWND_TOPMOST: isize = -1;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const SW_HIDE: i32 = 0;
const SW_SHOWNOACTIVATE: i32 = 4;
const SW_SHOWMINNOACTIVE: i32 = 7;
const MONITOR_DEFAULTTONEAREST: u32 = 2;
const DWMWA_EXTENDED_FRAME_BOUNDS: u32 = 9;
const DWMWA_CLOAKED: u32 = 14;
const GW_OWNER: u32 = 4;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const MDT_EFFECTIVE_DPI: u32 = 0;
const MONITORINFOF_PRIMARY: u32 = 1;
const ENUM_CURRENT_SETTINGS: u32 = 0xFFFF_FFFF;
pub const WDA_EXCLUDEFROMCAPTURE: u32 = 0x11;
const SND_ASYNC: u32 = 0x0001;
const SND_NODEFAULT: u32 = 0x0002;
const SND_MEMORY: u32 = 0x0004;

pub const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
pub const HKEY_LOCAL_MACHINE: isize = 0x8000_0002u32 as i32 as isize;
const REG_SZ: u32 = 1;
const RRF_RT_REG_SZ: u32 = 0x0000_0002;
const RRF_RT_REG_DWORD: u32 = 0x0000_0010;
const SM_CXSMICON: i32 = 49;
const PERSONALIZE_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const FO_DELETE: u32 = 3;
const FOF_SILENT: u16 = 0x0004;
const FOF_NOCONFIRMATION: u16 = 0x0010;
const FOF_ALLOWUNDO: u16 = 0x0040;
const FOF_NOERRORUI: u16 = 0x0400;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

/// An HTTPS GET of `path` on `host` through WinHTTP (system proxy settings, 10 s
/// timeouts); the body when the status is 200.
pub fn https_get(host: &str, path: &str) -> Result<Vec<u8>, String> {
    let close = |h: isize| {
        if h != 0 {
            unsafe { WinHttpCloseHandle(h) };
        }
    };
    unsafe {
        let session = WinHttpOpen(wide("Laurel").as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0);
        if session == 0 {
            return Err(format!("WinHttpOpen failed ({})", GetLastError()));
        }
        WinHttpSetTimeouts(session, 10_000, 10_000, 10_000, 10_000);
        let connect = WinHttpConnect(session, wide(host).as_ptr(), 443, 0);
        let request = if connect != 0 {
            WinHttpOpenRequest(connect, wide("GET").as_ptr(), wide(path).as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE)
        } else {
            0
        };
        let result = (|| {
            if request == 0 {
                return Err(format!("could not open the request ({})", GetLastError()));
            }
            if WinHttpSendRequest(request, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(request, std::ptr::null_mut()) == 0 {
                return Err(format!("request failed ({})", GetLastError()));
            }
            let (mut status, mut len) = (0u32, 4u32);
            WinHttpQueryHeaders(request, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, std::ptr::null(), &mut status as *mut u32 as _, &mut len, std::ptr::null_mut());
            if status != 200 {
                return Err(format!("HTTP {status}"));
            }
            let mut body = Vec::new();
            let mut chunk = vec![0u8; 16384];
            loop {
                let mut read = 0u32;
                if WinHttpReadData(request, chunk.as_mut_ptr() as _, chunk.len() as u32, &mut read) == 0 {
                    return Err(format!("read failed ({})", GetLastError()));
                }
                if read == 0 {
                    return Ok(body);
                }
                body.extend_from_slice(&chunk[..read as usize]);
            }
        })();
        close(request);
        close(connect);
        close(session);
        result
    }
}

/// Local date and time in the MS-DOS format of ZIP entries: (time, date).
pub fn dos_time() -> (u16, u16) {
    let mut t = SystemTime::default();
    unsafe { GetLocalTime(&mut t) };
    (t.hour << 11 | t.minute << 5 | t.second / 2, (t.year.saturating_sub(1980)) << 9 | t.month << 5 | t.day)
}

/// Local date and time as (`YYYY-MM-DD`, `hh-mm-ss`), for file names.
pub fn date_time() -> (String, String) {
    let mut t = SystemTime::default();
    unsafe { GetLocalTime(&mut t) };
    (format!("{:04}-{:02}-{:02}", t.year, t.month, t.day), format!("{:02}-{:02}-{:02}", t.hour, t.minute, t.second))
}

/// Bytes free for this user on the volume that holds `dir`.
pub fn free_bytes(dir: &std::path::Path) -> Option<u64> {
    let path = wide(&dir.to_string_lossy());
    let (mut free, mut total, mut total_free) = (0, 0, 0);
    (unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut free, &mut total, &mut total_free) } != 0).then_some(free)
}

/// The user's Videos folder (it can be redirected, for example to OneDrive).
pub fn videos_folder() -> Option<std::path::PathBuf> {
    known_folder(&FOLDERID_VIDEOS)
}

/// The user's Downloads folder.
pub fn downloads_folder() -> Option<std::path::PathBuf> {
    known_folder(&FOLDERID_DOWNLOADS)
}

fn known_folder(id: &Guid) -> Option<std::path::PathBuf> {
    unsafe {
        let mut p: *mut u16 = std::ptr::null_mut();
        if SHGetKnownFolderPath(id, 0, 0, &mut p) != 0 || p.is_null() {
            return None;
        }
        let len = (0..).take_while(|&i| *p.add(i) != 0).count();
        let path = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
        CoTaskMemFree(p.cast());
        Some(path.into())
    }
}

/// Deletes a file, to the Recycle Bin when `recycle` is set, without any dialog.
pub fn delete_file(path: &std::path::Path, recycle: bool) -> Result<(), String> {
    if !recycle {
        return std::fs::remove_file(path).map_err(|e| e.to_string());
    }
    let mut from = wide(&path.to_string_lossy());
    from.push(0); // the list ends with a second NUL
    let mut op = ShFileOp {
        hwnd: 0,
        func: FO_DELETE,
        from: from.as_ptr(),
        to: std::ptr::null(),
        flags: FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI,
        any_aborted: 0,
        name_mappings: std::ptr::null_mut(),
        progress_title: std::ptr::null(),
    };
    match unsafe { SHFileOperationW(&mut op) } {
        0 if op.any_aborted == 0 => Ok(()),
        code => Err(format!("could not move {} to the Recycle Bin (code {code})", path.display())),
    }
}

/// An item in the user's Recycle Bin: its two files there and where it came from.
#[derive(Debug, Clone)]
pub struct Recycled {
    /// `$I<id>`: where the item came from.
    pub info: std::path::PathBuf,
    /// `$R<id>`: the file, or folder, itself.
    pub data: std::path::PathBuf,
    /// Its path before it was deleted.
    pub original: String,
}

/// The items in this user's Recycle Bin on the drive of `on` (the
/// `$Recycle.Bin\<user SID>` folder of its root), read from their `$I` files. A
/// drive without a Recycle Bin, or a network path, gives none.
pub fn recycled(on: &std::path::Path) -> Result<Vec<Recycled>, String> {
    use std::path::{Component, Prefix};
    let letter = match on.components().next() {
        Some(Component::Prefix(drive)) => match drive.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => letter as char,
            _ => return Ok(vec![]),
        },
        _ => return Ok(vec![]),
    };
    let bin = std::path::PathBuf::from(format!(r"{letter}:\$Recycle.Bin")).join(user_sid().ok_or("the user's SID could not be read")?);
    let entries = match std::fs::read_dir(&bin) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(format!("{}: {e}", bin.display())),
    };
    Ok(entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let data = laurel_app_core::recycle_bin::data_name(&name)?;
            let original = laurel_app_core::recycle_bin::original_path(&std::fs::read(entry.path()).ok()?)?;
            Some(Recycled { info: entry.path(), data: bin.join(data), original })
        })
        .collect())
}

/// Takes an item out of the Recycle Bin for good, its file (or folder) first, then
/// the `$I` file that lists it.
pub fn remove_recycled(item: &Recycled) -> Result<(), String> {
    let data = match std::fs::symlink_metadata(&item.data) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(&item.data),
        Ok(_) => std::fs::remove_file(&item.data),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    };
    data.and_then(|()| std::fs::remove_file(&item.info)).map_err(|e| format!("{}: {e}", item.original))?;
    unsafe { SHUpdateRecycleBinIcon() };
    Ok(())
}

/// The current user's SID as text ("S-1-5-21-…"), which names their folder in
/// each drive's Recycle Bin.
fn user_sid() -> Option<String> {
    unsafe {
        let mut token = 0;
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut len = 0u32;
        GetTokenInformation(token, TOKEN_USER, std::ptr::null_mut(), 0, &mut len);
        // TOKEN_USER starts with a pointer to the SID, which follows in the buffer.
        let mut buffer = vec![0usize; (len as usize).div_ceil(std::mem::size_of::<usize>())];
        let ok = len != 0 && GetTokenInformation(token, TOKEN_USER, buffer.as_mut_ptr().cast(), len, &mut len) != 0;
        CloseHandle(token);
        if !ok {
            return None;
        }
        let mut text: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(buffer[0] as *mut c_void, &mut text) == 0 || text.is_null() {
            return None;
        }
        let len = (0..).take_while(|&i| *text.add(i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        Some(sid)
    }
}

/// Marks a file or folder hidden, keeping its other attributes.
pub fn set_hidden(path: &std::path::Path) {
    const HIDDEN: u32 = 0x2;
    const DIRECTORY: u32 = 0x10;
    let name = wide(&path.to_string_lossy());
    unsafe {
        let attributes = GetFileAttributesW(name.as_ptr());
        if attributes != u32::MAX && attributes & HIDDEN == 0 {
            SetFileAttributesW(name.as_ptr(), (attributes | HIDDEN) & !DIRECTORY);
        }
    }
}

/// A REG_SZ value, if present.
pub fn reg_string(root: isize, subkey: &str, name: &str) -> Option<String> {
    let (key, value) = (wide(subkey), wide(name));
    let mut buf = vec![0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let rc = unsafe { RegGetValueW(root, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut len) };
    (rc == 0).then(|| String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]))
}

/// A REG_DWORD value, if present.
pub fn reg_dword(root: isize, subkey: &str, name: &str) -> Option<u32> {
    let (key, value) = (wide(subkey), wide(name));
    let mut data = 0u32;
    let mut len = 4u32;
    let rc = unsafe { RegGetValueW(root, key.as_ptr(), value.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&mut data as *mut u32).cast(), &mut len) };
    (rc == 0).then_some(data)
}

/// Whether the taskbar uses the light theme (Settings → Personalization → Colors).
pub fn taskbar_light() -> bool {
    reg_dword(HKEY_CURRENT_USER, PERSONALIZE_KEY, "SystemUsesLightTheme") == Some(1)
}

/// The size of a small icon, as the tray shows it, at the system's DPI.
pub fn small_icon_size() -> u32 {
    unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()) }.max(16) as u32
}

/// The command line registered to start Laurel with Windows, if any (spec app.startup).
pub fn autostart_command(name: &str) -> Option<String> {
    reg_string(HKEY_CURRENT_USER, RUN_KEY, name)
}

/// Registers (or removes) a command to run at sign-in, for this user only.
pub fn set_autostart(name: &str, command: Option<&str>) -> Result<(), String> {
    let (key, value) = (wide(RUN_KEY), wide(name));
    let rc = match command {
        Some(cmd) => {
            let data = wide(cmd);
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32) }
        }
        None => match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr()) } {
            2 => 0, // ERROR_FILE_NOT_FOUND: already off
            rc => rc,
        },
    };
    if rc == 0 { Ok(()) } else { Err(format!("registry error {rc}")) }
}

/// Local time as `hh:mm:ss.mmm`, for log lines.
pub fn clock() -> String {
    let mut t = SystemTime::default();
    unsafe { GetLocalTime(&mut t) };
    format!("{:02}:{:02}:{:02}.{:03}", t.hour, t.minute, t.second, t.millis)
}

/// Size of the primary monitor in physical pixels (the app is per-monitor DPI aware
/// through the Tauri manifest).
pub fn primary_monitor_size() -> (u32, u32) {
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    (w.max(1) as u32, h.max(1) as u32)
}

pub fn foreground_window() -> isize {
    unsafe { GetForegroundWindow() }
}

pub fn window_rect(hwnd: isize) -> Rect {
    let mut r = Rect::default();
    unsafe { GetWindowRect(hwnd, &mut r) };
    r
}

/// Where in-game notices go: the visible part of the foreground window (its frame
/// without the invisible resize borders) on its monitor, or the whole monitor when
/// the window is minimized or off screen. Also returns that monitor's scale factor.
pub fn foreground_anchor() -> (Rect, f64) {
    unsafe {
        let hwnd = GetForegroundWindow();
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MonitorInfo { size: std::mem::size_of::<MonitorInfo>() as u32, ..Default::default() };
        GetMonitorInfoW(monitor, (&mut info as *mut MonitorInfo).cast());
        let mut frame = Rect::default();
        if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&mut frame as *mut Rect).cast(), std::mem::size_of::<Rect>() as u32) != 0 {
            GetWindowRect(hwnd, &mut frame);
        }
        let m = info.monitor;
        let visible = Rect { left: frame.left.max(m.left), top: frame.top.max(m.top), right: frame.right.min(m.right), bottom: frame.bottom.min(m.bottom) };
        let anchor = if visible.right - visible.left < 200 || visible.bottom - visible.top < 150 { m } else { visible };
        let (mut dpi_x, mut dpi_y) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        (anchor, dpi_x as f64 / 96.0)
    }
}

/// The window in focus, for a refused clip's notice (A32): its program, its client
/// area (without frame and title bar) and its monitor, in screen pixels; None
/// when there is none or its program cannot be read.
pub fn foreground_window_info() -> Option<(String, Rect, Rect)> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd == 0 {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let path = process_path(pid)?;
        let mut client = Rect::default();
        let mut origin = Point::default();
        if GetClientRect(hwnd, &mut client) == 0 || ClientToScreen(hwnd, &mut origin) == 0 {
            return None;
        }
        let client = Rect { left: origin.x, top: origin.y, right: origin.x + client.right, bottom: origin.y + client.bottom };
        let mut info = MonitorInfo { size: std::mem::size_of::<MonitorInfo>() as u32, ..Default::default() };
        if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), (&mut info as *mut MonitorInfo).cast()) == 0 {
            return None;
        }
        Some((path, client, info.monitor))
    }
}

/// A monitor as the player diagnostics describe it (A30): its size in pixels, its
/// current refresh rate, whether it is the primary one and its scale.
#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub width: i32,
    pub height: i32,
    pub hz: u32,
    pub primary: bool,
    pub scale: u32,
}

impl std::fmt::Display for Display {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let role = if self.primary { "primary" } else { "secondary" };
        write!(f, "{}x{} @ {} Hz ({role}, {}%)", self.width, self.height, self.hz, self.scale)
    }
}

fn display_of(monitor: isize) -> Option<Display> {
    unsafe {
        let mut info = MonitorInfoEx { size: std::mem::size_of::<MonitorInfoEx>() as u32, monitor: Rect::default(), work: Rect::default(), flags: 0, device: [0; 32] };
        if GetMonitorInfoW(monitor, (&mut info as *mut MonitorInfoEx).cast()) == 0 {
            return None;
        }
        let mut mode: DevMode = std::mem::zeroed();
        mode.size = std::mem::size_of::<DevMode>() as u16;
        let hz = if EnumDisplaySettingsW(info.device.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) != 0 { mode.display_frequency } else { 0 };
        let (mut dpi_x, mut dpi_y) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let m = info.monitor;
        Some(Display { width: m.right - m.left, height: m.bottom - m.top, hz, primary: info.flags & MONITORINFOF_PRIMARY != 0, scale: dpi_x * 100 / 96 })
    }
}

/// The monitor that holds most of a window.
pub fn window_display(hwnd: isize) -> Option<Display> {
    display_of(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) })
}

/// Every monitor of the desktop, the primary one first.
pub fn displays() -> Vec<Display> {
    extern "system" fn add(monitor: isize, _dc: isize, _rect: *mut Rect, list: isize) -> i32 {
        let list = unsafe { &mut *(list as *mut Vec<Display>) };
        list.extend(display_of(monitor));
        1
    }
    let mut list: Vec<Display> = Vec::new();
    unsafe { EnumDisplayMonitors(0, std::ptr::null(), add, &mut list as *mut Vec<Display> as isize) };
    list.sort_by_key(|d| !d.primary);
    list
}

/// Makes a window an overlay: no activation, no taskbar button or Alt+Tab entry
/// (the app-window style Tauri sets would force one), topmost, and (unless
/// `capturable`) excluded from every screen capture API.
pub fn make_overlay(hwnd: isize, capturable: bool) -> Result<(), String> {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (ex & !WS_EX_APPWINDOW) | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST);
        if !capturable && SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) == 0 {
            return Err(format!("SetWindowDisplayAffinity failed (error {})", GetLastError()));
        }
    }
    Ok(())
}

pub fn ex_style(hwnd: isize) -> isize {
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) }
}

pub fn display_affinity(hwnd: isize) -> u32 {
    let mut affinity = 0;
    unsafe { GetWindowDisplayAffinity(hwnd, &mut affinity) };
    affinity
}

/// Shows a window at a position without activating it, above other topmost windows.
pub fn show_no_activate(hwnd: isize, x: i32, y: i32, width: i32, height: i32) {
    unsafe { SetWindowPos(hwnd, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW) };
}

pub fn hide(hwnd: isize) {
    unsafe { ShowWindow(hwnd, SW_HIDE) };
}

pub fn is_visible(hwnd: isize) -> bool {
    unsafe { IsWindowVisible(hwnd) != 0 }
}

/// Whether `hwnd` still exists and belongs to process `pid`, minimized, hidden or
/// cloaked included (app_windows leaves those out).
pub fn window_of(hwnd: isize, pid: u32) -> bool {
    let mut owner = 0;
    unsafe { IsWindow(hwnd) != 0 && GetWindowThreadProcessId(hwnd, &mut owner) != 0 && owner == pid }
}

/// Minimizes a window without activating another one (self-test).
pub fn minimize_no_activate(hwnd: isize) {
    unsafe { ShowWindow(hwnd, SW_SHOWMINNOACTIVE) };
}

/// Restores a minimized window without activating it (self-test).
pub fn restore_no_activate(hwnd: isize) {
    unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
}

#[repr(C)]
struct WndClassExW {
    size: u32,
    style: u32,
    wnd_proc: extern "system" fn(isize, u32, usize, isize) -> isize,
    cls_extra: i32,
    wnd_extra: i32,
    instance: isize,
    icon: isize,
    cursor: isize,
    background: isize,
    menu_name: *const u16,
    class_name: *const u16,
    icon_sm: isize,
}

#[repr(C)]
#[derive(Default)]
struct Msg {
    hwnd: isize,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    x: i32,
    y: i32,
    private: u32,
}

#[repr(C)]
struct RawInputDevice {
    usage_page: u16,
    usage: u16,
    flags: u32,
    target: isize,
}

/// INPUT with a KEYBDINPUT (40 bytes on 64-bit Windows, the size of the union's
/// largest member, MOUSEINPUT).
#[repr(C)]
struct KeyInput {
    kind: u32,
    _align: u32,
    vk: u16,
    scan: u16,
    flags: u32,
    time: u32,
    extra: usize,
    _pad: [u8; 8],
}

const HWND_MESSAGE: isize = -3;
const WM_INPUT: u32 = 0x00FF;
const WM_APP_RAW_INPUT: u32 = 0x8000 + 1;
const RID_INPUT: u32 = 0x1000_0003;
const RIM_TYPEMOUSE: u32 = 0;
const RIM_TYPEKEYBOARD: u32 = 1;
const RIDEV_REMOVE: u32 = 0x0000_0001;
const RIDEV_INPUTSINK: u32 = 0x0000_0100;
const RI_KEY_BREAK: u16 = 1;
const RI_KEY_E0: u16 = 2;
/// RI_MOUSE_BUTTON_1_DOWN .. RI_MOUSE_BUTTON_5_DOWN.
const MOUSE_DOWN_FLAGS: [(u16, u8); 5] = [(0x0001, 1), (0x0004, 2), (0x0010, 3), (0x0040, 4), (0x0100, 5)];
const MAPVK_VK_TO_VSC: u32 = 0;
const MAPVK_VK_TO_CHAR: u32 = 2;
const INPUT_KEYBOARD: u32 = 1;
const KEYEVENTF_KEYUP: u32 = 0x0002;

/// A key or mouse button event from Raw Input. `device` is the Raw Input device
/// handle, 0 for input that a program injected (SendInput) rather than a device.
pub enum RawInput {
    Key { vk: u16, down: bool, e0: bool, device: isize },
    MouseDown { button: u8, device: isize },
}

/// Whether Windows shows its own text in Portuguese (any country), for the
/// interface language "system".
pub fn ui_language_is_portuguese() -> bool {
    const LANG_PORTUGUESE: u16 = 0x16;
    unsafe { GetUserDefaultUILanguage() & 0x3FF == LANG_PORTUGUESE }
}

const RIDI_DEVICENAME: u32 = 0x2000_0007;

/// The vendor and product of a Raw Input device ("VID_046D&PID_C33F") from its
/// device path, or the path itself when it has none (a virtual device).
pub fn raw_input_device_id(device: isize) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    let n = unsafe { GetRawInputDeviceInfoW(device, RIDI_DEVICENAME, buf.as_mut_ptr().cast(), &mut len) };
    if n == u32::MAX || n == 0 {
        return None;
    }
    let path = String::from_utf16_lossy(&buf[..(n as usize).min(buf.len())]).trim_end_matches('\0').to_string();
    let upper = path.to_ascii_uppercase();
    let id = upper.find("VID_").and_then(|i| upper.get(i..i + 17)).filter(|id| id.get(8..13) == Some("&PID_"));
    Some(id.map_or(path, String::from))
}

static RAW_HANDLER: std::sync::OnceLock<fn(RawInput)> = std::sync::OnceLock::new();
/// Where a failed change of the Raw Input registration is reported.
static RAW_ERRORS: std::sync::OnceLock<fn(&str)> = std::sync::OnceLock::new();

fn register_devices(hwnd: isize, mouse: bool) -> Result<(), String> {
    let size = std::mem::size_of::<RawInputDevice>() as u32;
    let keyboard = RawInputDevice { usage_page: 1, usage: 6, flags: RIDEV_INPUTSINK, target: hwnd };
    if unsafe { RegisterRawInputDevices(&keyboard, 1, size) } == 0 {
        return Err("could not register for keyboard raw input".into());
    }
    let mouse_device = if mouse {
        RawInputDevice { usage_page: 1, usage: 2, flags: RIDEV_INPUTSINK, target: hwnd }
    } else {
        RawInputDevice { usage_page: 1, usage: 2, flags: RIDEV_REMOVE, target: 0 }
    };
    // Removing a mouse registration that does not exist fails harmlessly.
    if unsafe { RegisterRawInputDevices(&mouse_device, 1, size) } == 0 && mouse {
        return Err("could not register for mouse raw input".into());
    }
    Ok(())
}

extern "system" fn raw_input_proc(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize {
    match msg {
        WM_APP_RAW_INPUT => {
            if let (Err(e), Some(report)) = (register_devices(hwnd, wparam != 0), RAW_ERRORS.get()) {
                report(&e);
            }
            0
        }
        WM_INPUT => {
            let mut buf = [0u64; 8];
            let mut size = std::mem::size_of_val(&buf) as u32;
            let header = 24; // RAWINPUTHEADER on 64-bit Windows
            let n = unsafe { GetRawInputData(lparam, RID_INPUT, buf.as_mut_ptr().cast(), &mut size, header) };
            if n != u32::MAX && n as usize >= header as usize + 16 {
                let bytes: &[u8] = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast(), n as usize) };
                let u16_at = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
                let kind = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                // RAWINPUTHEADER: dwType, dwSize, hDevice, wParam.
                let device = i64::from_le_bytes(bytes[8..16].try_into().unwrap()) as isize;
                let event = match kind {
                    // RAWKEYBOARD: MakeCode, Flags, Reserved, VKey, ...
                    RIM_TYPEKEYBOARD => {
                        let flags = u16_at(24 + 2);
                        Some(RawInput::Key { vk: u16_at(24 + 6), down: flags & RI_KEY_BREAK == 0, e0: flags & RI_KEY_E0 != 0, device })
                    }
                    // RAWMOUSE: usFlags, padding, usButtonFlags, usButtonData, ...
                    RIM_TYPEMOUSE => {
                        let buttons = u16_at(24 + 4);
                        MOUSE_DOWN_FLAGS.iter().find(|(flag, _)| buttons & flag != 0).map(|(_, n)| RawInput::MouseDown { button: *n, device })
                    }
                    _ => None,
                };
                if let (Some(event), Some(handler)) = (event, RAW_HANDLER.get()) {
                    handler(event);
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Creates the hidden message-only window that receives Raw Input on the calling
/// thread, registered for the keyboard. Run `run_message_loop` on the same thread.
/// A later change of the registration that fails (`request_raw_input`) goes to
/// `errors`.
pub fn raw_input_window(handler: fn(RawInput), errors: fn(&str)) -> Result<isize, String> {
    RAW_HANDLER.set(handler).map_err(|_| "raw input already started".to_string())?;
    let _ = RAW_ERRORS.set(errors);
    let class = wide("LaurelRawInput");
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let wc = WndClassExW {
            size: std::mem::size_of::<WndClassExW>() as u32,
            style: 0,
            wnd_proc: raw_input_proc,
            cls_extra: 0,
            wnd_extra: 0,
            instance,
            icon: 0,
            cursor: 0,
            background: 0,
            menu_name: std::ptr::null(),
            class_name: class.as_ptr(),
            icon_sm: 0,
        };
        if RegisterClassExW(&wc) == 0 {
            return Err("could not register the raw input window class".into());
        }
        let hwnd = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, 0, instance, std::ptr::null_mut());
        if hwnd == 0 {
            return Err("could not create the raw input window".into());
        }
        register_devices(hwnd, false)?;
        Ok(hwnd)
    }
}

pub fn run_message_loop() {
    let mut msg = Msg::default();
    while unsafe { GetMessageW(&mut msg, 0, 0, 0) } > 0 {
        unsafe { DispatchMessageW(&msg) };
    }
}

/// Changes the mouse registration from any thread (the window's thread applies it).
pub fn request_raw_input(hwnd: isize, mouse: bool) {
    unsafe { PostMessageW(hwnd, WM_APP_RAW_INPUT, mouse as usize, 0) };
}

pub fn key_down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0 }
}

/// The character a key types in the current keyboard layout (dead keys included).
pub fn key_char(vk: u16) -> Option<char> {
    let code = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_CHAR) } & 0xFFFF;
    char::from_u32(code).filter(|c| !c.is_control() && *c != '\0')
}

/// Sends key presses as if typed (self-test only; they go to the focused window).
pub fn send_keys(keys: &[(u16, bool)]) -> u32 {
    let inputs: Vec<KeyInput> = keys
        .iter()
        .map(|&(vk, up)| KeyInput {
            kind: INPUT_KEYBOARD,
            _align: 0,
            vk,
            scan: unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16,
            flags: if up { KEYEVENTF_KEYUP } else { 0 },
            time: 0,
            extra: 0,
            _pad: [0; 8],
        })
        .collect();
    unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<KeyInput>() as i32) }
}

/// SHELLEXECUTEINFOW (natural alignment on 64-bit Windows).
#[repr(C)]
struct ShellExecuteInfo {
    size: u32,
    mask: u32,
    hwnd: isize,
    verb: *const u16,
    file: *const u16,
    parameters: *const u16,
    directory: *const u16,
    show: i32,
    inst_app: isize,
    id_list: *mut c_void,
    class: *const u16,
    hkey_class: isize,
    hot_key: u32,
    icon: isize,
    process: isize,
}

const TOKEN_QUERY: u32 = 0x0008;
const TOKEN_USER: u32 = 1;
const TOKEN_ELEVATION: u32 = 20;
const SYNCHRONIZE: u32 = 0x0010_0000;
const SW_SHOWNORMAL: i32 = 1;
const ERROR_CANCELLED: u32 = 1223;

fn token_elevated(process: isize) -> Option<bool> {
    unsafe {
        let mut token = 0;
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let (mut elevated, mut len) = (0u32, 0u32);
        let ok = GetTokenInformation(token, TOKEN_ELEVATION, (&mut elevated as *mut u32).cast(), 4, &mut len) != 0;
        CloseHandle(token);
        ok.then_some(elevated != 0)
    }
}

/// Whether Laurel itself runs as administrator.
pub fn self_elevated() -> bool {
    token_elevated(unsafe { GetCurrentProcess() }).unwrap_or(false)
}

/// Whether a process runs as administrator; None when its token cannot be read,
/// which for a process Laurel can open at all means elevated (or protected).
pub fn process_elevated(pid: u32) -> Option<bool> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process == 0 {
            return None;
        }
        let elevated = token_elevated(process);
        CloseHandle(process);
        elevated
    }
}

/// Waits up to `ms` for a process to exit.
const ERROR_ALREADY_EXISTS: u32 = 183;
const EVENT_MODIFY_STATE: u32 = 0x0002;
const INFINITE: u32 = u32::MAX;
const INSTANCE_MUTEX: &str = r"Local\Laurel.dev.laurel.app.instance";
const SHOW_EVENT: &str = r"Local\Laurel.dev.laurel.app.show";

/// One Laurel per Windows session: true when this process now holds the named
/// mutex (kept until it exits). Otherwise another Laurel holds it, or an elevated
/// one this process may not open, and the other one is asked to show its window.
pub fn single_instance() -> bool {
    unsafe {
        let name = wide(INSTANCE_MUTEX);
        let mutex = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        let error = GetLastError();
        if mutex != 0 && error != ERROR_ALREADY_EXISTS {
            return true;
        }
        if mutex != 0 {
            CloseHandle(mutex);
        }
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, wide(SHOW_EVENT).as_ptr());
        if event != 0 {
            SetEvent(event);
            CloseHandle(event);
        }
        false
    }
}

/// Calls `show` each time another start of Laurel asks this one to show its window.
pub fn on_show_request(show: impl Fn() + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let event = CreateEventW(std::ptr::null(), 0, 0, wide(SHOW_EVENT).as_ptr());
        if event == 0 {
            return;
        }
        while WaitForSingleObject(event, INFINITE) == 0 {
            show();
        }
    });
}

pub fn wait_for_exit(pid: u32, ms: u32) {
    unsafe {
        let process = OpenProcess(SYNCHRONIZE, 0, pid);
        if process != 0 {
            WaitForSingleObject(process, ms);
            CloseHandle(process);
        }
    }
}

/// Starts a program as administrator (the UAC prompt). Err("cancelled") when the
/// user says no.
pub fn run_as_admin(exe: &std::path::Path, parameters: &str) -> Result<(), String> {
    let (verb, file, params) = (wide("runas"), wide(&exe.to_string_lossy()), wide(parameters));
    let mut info = ShellExecuteInfo {
        size: std::mem::size_of::<ShellExecuteInfo>() as u32,
        mask: 0,
        hwnd: 0,
        verb: verb.as_ptr(),
        file: file.as_ptr(),
        parameters: params.as_ptr(),
        directory: std::ptr::null(),
        show: SW_SHOWNORMAL,
        inst_app: 0,
        id_list: std::ptr::null_mut(),
        class: std::ptr::null(),
        hkey_class: 0,
        hot_key: 0,
        icon: 0,
        process: 0,
    };
    if unsafe { ShellExecuteExW(&mut info) } != 0 {
        return Ok(());
    }
    match unsafe { GetLastError() } {
        ERROR_CANCELLED => Err("cancelled".into()),
        code => Err(format!("could not start as administrator (error {code})")),
    }
}

/// A top-level window a player could be looking at.
#[derive(Clone, Debug)]
pub struct AppWindow {
    pub hwnd: isize,
    pub pid: u32,
    pub title: String,
    pub class: String,
    pub rect: Rect,
}

extern "system" fn collect_window(hwnd: isize, param: isize) -> i32 {
    let list = unsafe { &mut *(param as *mut Vec<isize>) };
    list.push(hwnd);
    1
}

fn window_string(hwnd: isize, get: unsafe extern "system" fn(isize, *mut u16, i32) -> i32) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { get(hwnd, buf.as_mut_ptr(), buf.len() as i32) }.max(0) as usize;
    String::from_utf16_lossy(&buf[..n])
}

/// Visible, unowned, not minimized, not cloaked top-level windows that are not tool
/// windows, in Z order (spec game.detection).
pub fn app_windows() -> Vec<AppWindow> {
    let mut handles: Vec<isize> = Vec::new();
    unsafe { EnumWindows(collect_window, &mut handles as *mut Vec<isize> as isize) };
    handles
        .into_iter()
        .filter(|&hwnd| unsafe {
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
            IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 && GetWindow(hwnd, GW_OWNER) == 0 && cloaked == 0 && GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOOLWINDOW == 0
        })
        .map(|hwnd| {
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            AppWindow { hwnd, pid, title: window_string(hwnd, GetWindowTextW), class: window_string(hwnd, GetClassNameW), rect: window_rect(hwnd) }
        })
        .collect()
}

/// The command line a process was started with (Windows 8.1 and later), or None
/// when it cannot be read. Game detection reads it only for programs such as
/// javaw.exe, where the path does not tell which game runs (Minecraft).
pub fn process_command_line(pid: u32) -> Option<String> {
    const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
    const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process == 0 {
            return None;
        }
        let mut needed = 0u32;
        let mut buf: Vec<u64> = vec![0; 64];
        let mut status = NtQueryInformationProcess(process, PROCESS_COMMAND_LINE_INFORMATION, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut needed);
        if status == STATUS_INFO_LENGTH_MISMATCH && needed > 0 {
            buf = vec![0; (needed as usize).div_ceil(8)];
            status = NtQueryInformationProcess(process, PROCESS_COMMAND_LINE_INFORMATION, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut needed);
        }
        CloseHandle(process);
        if status < 0 {
            return None;
        }
        // A UNICODE_STRING (length in bytes, maximum, then a pointer) whose text
        // follows it in the same buffer.
        let length = (buf[0] & 0xFFFF) as usize / 2;
        let text = buf[1] as *const u16;
        let start = buf.as_ptr() as usize;
        let end = start + buf.len() * 8;
        if text.is_null() || (text as usize) < start || (text as usize) + length * 2 > end {
            return None;
        }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(text, length)))
    }
}

/// The description in a program's version resource ("Spotify"), else its product
/// name: the name players know the program by (A27 of the stability tests).
pub fn file_description(path: &str) -> Option<String> {
    unsafe {
        let file = wide(path);
        let mut handle = 0;
        let size = GetFileVersionInfoSizeW(file.as_ptr(), &mut handle);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(file.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let query = |sub: &str| -> Option<(*const u16, usize)> {
            let mut value: *mut c_void = std::ptr::null_mut();
            let mut len = 0u32;
            let ok = VerQueryValueW(data.as_ptr().cast(), wide(sub).as_ptr(), &mut value, &mut len) != 0;
            (ok && !value.is_null() && len > 0).then_some((value as *const u16, len as usize))
        };
        // The languages and code pages of the strings, then US English ones.
        let mut langs: Vec<String> = Vec::new();
        if let Some((value, len)) = query(r"\VarFileInfo\Translation") {
            let pairs = std::slice::from_raw_parts(value, len / 2);
            langs.extend(pairs.chunks_exact(2).map(|pair| format!("{:04X}{:04X}", pair[0], pair[1])));
        }
        langs.extend(["040904B0", "040904E4", "04090000"].map(String::from));
        for key in ["FileDescription", "ProductName"] {
            for lang in &langs {
                let Some((value, len)) = query(&format!(r"\StringFileInfo\{lang}\{key}")) else { continue };
                let chars = std::slice::from_raw_parts(value, len);
                let end = chars.iter().position(|&c| c == 0).unwrap_or(chars.len());
                let text = String::from_utf16_lossy(&chars[..end]).trim().to_string();
                if !text.is_empty() {
                    return Some(text);
                }
            }
        }
        None
    }
}

/// Full path of a process's executable; works for elevated and protected games too.
pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process == 0 {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(process);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// Plays a WAV image asynchronously; the image must outlive the playback.
pub fn play_wav(wav: &'static [u8]) {
    unsafe { PlaySoundW(wav.as_ptr().cast(), 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
}

const WM_QUERYENDSESSION: u32 = 0x0011;
const WM_ENDSESSION: u32 = 0x0016;
const WS_POPUP: u32 = 0x8000_0000;
const SM_SHUTTINGDOWN: i32 = 0x2000;
const ENDSESSION_CLOSEAPP: isize = 0x0000_0001;
const ENDSESSION_CRITICAL: isize = 0x4000_0000;
const ENDSESSION_LOGOFF: isize = 0x8000_0000;
/// After WM_ENDSESSION, Windows ends the app; one still running this long after
/// it was not ended (the session went on).
const SESSION_END_GRACE: std::time::Duration = std::time::Duration::from_secs(60);

/// What Windows says about the end of the session (A5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SessionEvent {
    /// WM_QUERYENDSESSION: Windows asks to end the session (sign-out, restart or
    /// shutdown, or the Restart Manager closing apps), with its flags.
    Asked(&'static str),
    /// WM_ENDSESSION with TRUE: the session ends.
    Ending,
    /// WM_ENDSESSION with FALSE: an app or the user stopped the end.
    Canceled,
}

/// 0: the session goes on; 1: asked; 2: ending (since SESSION_ENDING_AT).
static SESSION: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static SESSION_ENDING_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
static SESSION_HANDLER: std::sync::OnceLock<fn(SessionEvent)> = std::sync::OnceLock::new();
static SESSION_WINDOW: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

fn session_flags(lparam: isize) -> &'static str {
    if lparam & ENDSESSION_CLOSEAPP != 0 {
        "an installer or Windows closing apps"
    } else if lparam & ENDSESSION_LOGOFF != 0 {
        "sign-out"
    } else if lparam & ENDSESSION_CRITICAL != 0 {
        "forced"
    } else {
        "restart or shutdown"
    }
}

extern "system" fn session_proc(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize {
    use std::sync::atomic::Ordering;
    let event = match msg {
        WM_QUERYENDSESSION => {
            SESSION.store(1, Ordering::SeqCst);
            Some(SessionEvent::Asked(session_flags(lparam)))
        }
        WM_ENDSESSION if wparam != 0 => {
            *SESSION_ENDING_AT.lock().unwrap() = Some(std::time::Instant::now());
            SESSION.store(2, Ordering::SeqCst);
            Some(SessionEvent::Ending)
        }
        WM_ENDSESSION => {
            SESSION.store(0, Ordering::SeqCst);
            Some(SessionEvent::Canceled)
        }
        _ => None,
    };
    match event {
        Some(event) => {
            if let Some(handler) = SESSION_HANDLER.get() {
                handler(event);
            }
            // Laurel never holds the end of the session.
            (msg == WM_QUERYENDSESSION) as isize
        }
        None => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// A5: watches the end of the Windows session from a hidden top-level window of its
/// own thread (Windows sends WM_QUERYENDSESSION and WM_ENDSESSION to top-level
/// windows, not to message-only ones).
pub fn watch_session(handler: fn(SessionEvent)) -> Result<(), String> {
    SESSION_HANDLER.set(handler).map_err(|_| "the session is already watched".to_string())?;
    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    std::thread::spawn(move || {
        let class = wide("LaurelSession");
        let created = unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let wc = WndClassExW {
                size: std::mem::size_of::<WndClassExW>() as u32,
                style: 0,
                wnd_proc: session_proc,
                cls_extra: 0,
                wnd_extra: 0,
                instance,
                icon: 0,
                cursor: 0,
                background: 0,
                menu_name: std::ptr::null(),
                class_name: class.as_ptr(),
                icon_sm: 0,
            };
            if RegisterClassExW(&wc) == 0 {
                Err("could not register the session window class".to_string())
            } else {
                let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW as u32, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 0, 0, 0, 0, instance, std::ptr::null_mut());
                SESSION_WINDOW.store(hwnd, std::sync::atomic::Ordering::SeqCst);
                if hwnd == 0 { Err("could not create the session window".to_string()) } else { Ok(()) }
            }
        };
        let ok = created.is_ok();
        let _ = tx.send(created);
        if ok {
            run_message_loop();
        }
    });
    rx.recv().map_err(|e| e.to_string())?
}

/// True while Windows ends the session: from WM_QUERYENDSESSION until a
/// WM_ENDSESSION that cancels it (or SESSION_END_GRACE after one that does not, if
/// the app still runs), or while the system reports the session shutting down.
pub fn session_ending() -> bool {
    use std::sync::atomic::Ordering;
    let ending = match SESSION.load(Ordering::SeqCst) {
        0 => false,
        1 => true,
        _ => SESSION_ENDING_AT.lock().unwrap().is_none_or(|at| at.elapsed() < SESSION_END_GRACE),
    };
    ending || unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) } != 0
}

/// Self-test: sends the session window what Windows sends at a restart
/// (WM_QUERYENDSESSION), or the WM_ENDSESSION of an end that was stopped.
pub fn simulate_session_end(ask: bool) -> Result<(), String> {
    let hwnd = SESSION_WINDOW.load(std::sync::atomic::Ordering::SeqCst);
    if hwnd == 0 {
        return Err("no session window".into());
    }
    unsafe {
        if ask {
            SendMessageW(hwnd, WM_QUERYENDSESSION, 0, 0);
        } else {
            SendMessageW(hwnd, WM_ENDSESSION, 0, 0);
        }
    }
    Ok(())
}

/// JOBOBJECT_EXTENDED_LIMIT_INFORMATION, of which only the flags are used.
#[repr(C)]
#[derive(Default)]
struct JobLimits {
    process_time: i64,
    job_time: i64,
    flags: u32,
    working_set: [usize; 2],
    active_processes: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
    io_counters: [u64; 6],
    memory: [usize; 4],
}

/// Has Windows end `child` when this process ends, whatever ends it: the only handle of
/// the job that holds it closes with the process.
fn end_with_this_process(child: &std::process::Child) {
    use std::os::windows::io::AsRawHandle;
    const EXTENDED_LIMITS: u32 = 9;
    const KILL_ON_JOB_CLOSE: u32 = 0x2000;
    static JOB: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
    let job = *JOB.get_or_init(|| unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        let limits = JobLimits { flags: KILL_ON_JOB_CLOSE, ..Default::default() };
        SetInformationJobObject(job, EXTENDED_LIMITS, (&raw const limits).cast(), size_of::<JobLimits>() as u32);
        job
    });
    unsafe { AssignProcessToJobObject(job, child.as_raw_handle() as isize) };
}

/// Runs FFmpeg's program (`program`, the runtime's ffmpeg.exe) with `args`, without
/// a console window: the function behind laurel_app_core::media::Ffmpeg. Ok when it
/// ends well, else its error output. It ends with Laurel, also when that is killed.
pub fn run_ffmpeg(program: &std::path::Path, args: &[std::ffi::OsString]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let child = std::process::Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not run ffmpeg: {e}"))?;
    end_with_this_process(&child);
    let out = child.wait_with_output().map_err(|e| format!("could not run ffmpeg: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("ffmpeg failed: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// Windows behind the library (laurel_app_core::library::Desktop): the Recycle Bin
/// and hidden folders, with the app's log and the interface's texts given by the app.
pub struct WinDesktop {
    log: Box<dyn Fn(&str) + Send + Sync>,
    text: Box<dyn Fn(laurel_app_core::library::Text) -> String + Send + Sync>,
}

impl WinDesktop {
    pub fn new(log: impl Fn(&str) + Send + Sync + 'static, text: impl Fn(laurel_app_core::library::Text) -> String + Send + Sync + 'static) -> WinDesktop {
        WinDesktop { log: Box::new(log), text: Box::new(text) }
    }
}

impl laurel_app_core::library::Desktop for WinDesktop {
    fn hide(&self, folder: &std::path::Path) {
        set_hidden(folder);
    }

    fn remove(&self, file: &std::path::Path, recycle: bool) -> Result<(), String> {
        delete_file(file, recycle)
    }

    fn log(&self, line: &str) {
        (self.log)(line);
    }

    fn text(&self, text: laurel_app_core::library::Text) -> String {
        (self.text)(text)
    }
}
