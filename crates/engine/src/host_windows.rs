// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use url::Url;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    ClientToScreen, CreateRoundRectRgn, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, ScreenToClient, SetWindowRgn,
};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegGetValueW, RegSetKeyValueW};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetLastInputInfo, LASTINPUTINFO, SetFocus, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows_sys::Win32::UI::Shell::{
    DefSubclassProc, FOLDERID_LocalAppData, FOLDERID_Screenshots, ILCreateFromPathW, ILFree, RemoveWindowSubclass, SHCNE_ASSOCCHANGED, SHCNF_IDLIST,
    SHChangeNotify, SHGetKnownFolderPath, SHOpenFolderAndSelectItems, SetWindowSubclass, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWLP_HWNDPARENT, GetClientRect, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, HTTRANSPARENT, HWND_TOP, MA_NOACTIVATE, MB_ICONWARNING,
    MB_OK, MessageBoxW, SPI_GETCLIENTAREAANIMATION, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos,
    SystemParametersInfoW, WM_MOUSEACTIVATE, WM_NCDESTROY, WM_NCHITTEST, WM_SIZE,
};
use windows_sys::core::BOOL;

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// A pop-up Chromium made for an allowed click, with the events it sent before the shell adopted
/// it (`WebView::adopt`); dropping it closes the pop-up.
pub struct Popup {
    pub url: Option<Url>,
    /// Always false on Windows: Chromium reports a link's new window and a script's `window.open`
    /// alike, and routing a pop-up elsewhere would cost it `window.opener`.
    pub link: bool,
    pub(crate) view: crate::chromium::WebView,
    pub(crate) pending: std::rc::Rc<std::cell::RefCell<Vec<crate::Event>>>,
}

impl std::fmt::Debug for Popup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Popup").field("url", &self.url).field("link", &self.link).finish_non_exhaustive()
    }
}

/// The shell window that web views are placed into.
#[derive(Clone)]
pub struct Host {
    pub(crate) hwnd: HWND,
}

impl Host {
    pub fn from_window(window: &impl HasWindowHandle) -> Option<Self> {
        let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        Some(Host { hwnd: handle.hwnd.get() as HWND })
    }

    /// Gives keyboard focus back to the shell window, e.g. when the command bar opens.
    pub fn focus(&self) {
        // SAFETY: a window of this thread; a stale handle only makes the call fail.
        unsafe { SetFocus(self.hwnd) };
    }

    pub fn double_buffer(&self) {}

    /// Chromium's pages are child windows of the shell's on Windows, so the shell's window is the
    /// one with the keyboard whenever GPUI reports it active.
    pub fn holds_key(&self) -> bool {
        false
    }

    /// Windows draws its caption buttons itself, at the toolbar's right.
    pub fn place_window_buttons(&self, _x: f64, _y: f64) {}

    /// GPUI's pop-up windows have no frame on Windows.
    pub fn strip_frame(&self) {}

    /// Clips this pop-up window to its card: `top`, `left`, `right` and `bottom` inset from the
    /// window's edges and `radius` round, in points. GPUI cannot draw a transparent margin on
    /// Windows without DirectComposition, which would cover Chromium's child windows, so the
    /// margin would show black. The clip follows every resize.
    pub fn round_corners(&self, top: f64, left: f64, right: f64, bottom: f64, radius: f64) {
        CARDS.with_borrow_mut(|c| c.insert(self.hwnd as usize, [top, left, right, bottom, radius]));
        // SAFETY: a window of this thread; the subclass is removed when the window is destroyed.
        unsafe { SetWindowSubclass(self.hwnd, Some(card_window), 1, 0) };
        clip(self.hwnd);
    }

    /// Lets the pointer pass through this pop-up window to the shell window below, as a tooltip must.
    pub fn ignore_mouse(&self) {
        // SAFETY: a window of this thread; the subclass is removed when the window is destroyed.
        unsafe { SetWindowSubclass(self.hwnd, Some(see_through_window), 2, 0) };
    }

    /// The caption hit-test of a movable GPUI window drags it on Windows, so nothing more is needed.
    pub fn drag_window(&self) {}

    /// Sizes this window's client area to `width` by `height` points with its top-left corner in place.
    pub fn resize_keeping_top(&self, width: f64, height: f64) {
        let (_, _, width, height) = self.pixels(0.0, 0.0, width, height);
        let (mut client, mut window) = (RECT { left: 0, top: 0, right: 0, bottom: 0 }, RECT { left: 0, top: 0, right: 0, bottom: 0 });
        // SAFETY: a window of this thread; valid out-parameters.
        unsafe {
            if GetClientRect(self.hwnd, &mut client) != 0 && GetWindowRect(self.hwnd, &mut window) != 0 {
                let (frame_w, frame_h) = (window.right - window.left - client.right, window.bottom - window.top - client.bottom);
                SetWindowPos(self.hwnd, HWND_TOP, 0, 0, width + frame_w, height + frame_h, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE);
            }
        }
    }

    /// Keeps this pop-up window from taking focus when clicked, so the window it belongs to keeps
    /// the keyboard and stays active while the pop-up's rows take the click.
    pub fn never_activate(&self) {
        // SAFETY: a window of this thread; the subclass is removed when the window is destroyed.
        unsafe { SetWindowSubclass(self.hwnd, Some(inactive_window), 3, 0) };
    }

    /// A pop-up that `follow`s its browser window goes behind other apps with it, so nothing
    /// more is needed on Windows.
    pub fn hide_on_deactivate(&self) {}

    /// Keeps `popup` above this window and behind other apps with it: its owner becomes this window.
    pub fn follow(&self, popup: &Host) {
        // SAFETY: windows of this thread; GWLP_HWNDPARENT sets a top-level window's owner.
        unsafe { SetWindowLongPtrW(popup.hwnd, GWLP_HWNDPARENT, self.hwnd as isize) };
    }

    /// A screen point in this window's client area, in points from its top-left corner.
    pub(crate) fn points_of(&self, mut at: POINT) -> Option<(f64, f64)> {
        // SAFETY: a valid out-pointer; a destroyed window makes the call fail.
        if unsafe { ScreenToClient(self.hwnd, &mut at) } == 0 {
            return None;
        }
        let scale = self.scale();
        Some((f64::from(at.x) / scale, f64::from(at.y) / scale))
    }

    /// Device pixels per GPUI point.
    pub(crate) fn scale(&self) -> f64 {
        // SAFETY: as in `focus`.
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        if dpi == 0 { 1.0 } else { f64::from(dpi) / 96.0 }
    }

    /// A rectangle in points of this window's client area, in device pixels.
    pub(crate) fn pixels(&self, x: f64, y: f64, width: f64, height: f64) -> (i32, i32, i32, i32) {
        let s = self.scale();
        let px = |v: f64| (v * s).round() as i32;
        (px(x), px(y), px(width.max(0.0)), px(height.max(0.0)))
    }

    /// Frames the window of `popup` at `x, y, width, height` in this window's coordinates
    /// (points, origin top-left), so a popup can follow a shell control.
    pub fn place(&self, popup: &Host, x: f64, y: f64, width: f64, height: f64) {
        let (x, y, width, height) = self.pixels(x, y, width, height);
        let mut origin = POINT { x, y };
        // SAFETY: windows of this thread; `origin` is a valid out-parameter.
        unsafe {
            if ClientToScreen(self.hwnd, &mut origin) != 0 {
                SetWindowPos(popup.hwnd, HWND_TOP, origin.x, origin.y, width, height, SWP_NOACTIVATE | SWP_NOZORDER);
            }
        }
    }
}

thread_local! {
    /// The card insets and radius of each clipped pop-up window, in points.
    static CARDS: std::cell::RefCell<std::collections::HashMap<usize, [f64; 5]>> = Default::default();
}

/// Clips `hwnd` to its card's rounded rectangle at its current size.
fn clip(hwnd: HWND) {
    let Some([top, left, right, bottom, radius]) = CARDS.with_borrow(|c| c.get(&(hwnd as usize)).copied()) else { return };
    let scale = Host { hwnd }.scale();
    let px = |v: f64| (v * scale).round() as i32;
    let (mut client, mut window) = (RECT { left: 0, top: 0, right: 0, bottom: 0 }, RECT { left: 0, top: 0, right: 0, bottom: 0 });
    let mut origin = POINT { x: 0, y: 0 };
    // SAFETY: valid out-parameters; the window owns the region once it is set.
    unsafe {
        if GetClientRect(hwnd, &mut client) == 0 || GetWindowRect(hwnd, &mut window) == 0 || ClientToScreen(hwnd, &mut origin) == 0 {
            return;
        }
        // A region is in window coordinates, which include the frame GPUI keeps around the client area.
        let (x, y) = (origin.x - window.left, origin.y - window.top);
        let (l, t, r, b) = (x + px(left), y + px(top), x + client.right - px(right) + 1, y + client.bottom - px(bottom) + 1);
        // A window not yet sized, or minimized, keeps its region until its next size.
        if r > l && b > t {
            SetWindowRgn(hwnd, CreateRoundRectRgn(l, t, r, b, px(radius * 2.), px(radius * 2.)), 1);
        }
    }
}

unsafe extern "system" fn card_window(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match message {
        WM_SIZE => clip(hwnd),
        WM_NCDESTROY => {
            CARDS.with_borrow_mut(|c| c.remove(&(hwnd as usize)));
            // SAFETY: removes the subclass this module installed.
            unsafe { RemoveWindowSubclass(hwnd, Some(card_window), 1) };
        }
        _ => {}
    }
    // SAFETY: hands the message to the window's own procedure.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

/// Hit-tests as transparent, so the pointer goes to the window of this thread below.
unsafe extern "system" fn see_through_window(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if message == WM_NCHITTEST {
        return HTTRANSPARENT as LRESULT;
    }
    if message == WM_NCDESTROY {
        // SAFETY: removes the subclass this module installed.
        unsafe { RemoveWindowSubclass(hwnd, Some(see_through_window), 2) };
    }
    // SAFETY: hands the message to the window's own procedure.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

unsafe extern "system" fn inactive_window(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        // SAFETY: removes the subclass this module installed.
        WM_NCDESTROY => unsafe {
            RemoveWindowSubclass(hwnd, Some(inactive_window), 3);
        },
        _ => {}
    }
    // SAFETY: hands the message to the window's own procedure.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

pub const MIN_ZOOM: f64 = 0.3;

/// The Screenshots known folder, which follows a redirected Pictures folder.
pub fn screenshot_location() -> Option<PathBuf> {
    known_folder(&FOLDERID_Screenshots)
}

pub fn reveal_in_finder(path: &std::path::Path) {
    let path = wide(&path.to_string_lossy());
    // SAFETY: COM is initialised for this thread first; the item list is freed after use.
    unsafe {
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let item = ILCreateFromPathW(path.as_ptr());
        if !item.is_null() {
            SHOpenFolderAndSelectItems(item, 0, std::ptr::null(), 0);
            ILFree(item);
        }
    }
}

/// The system "Show animations in Windows" setting, off meaning reduce motion.
pub fn reduce_motion() -> bool {
    let mut animate = 1i32;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes a BOOL to `animate`.
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animate).cast(), 0) };
    ok != 0 && animate == 0
}

/// The `[left, top, right, bottom]` fractions of display `display` (GPUI's index into the
/// monitor list) the taskbar covers. GPUI places windows in workspace coordinates, which already
/// start below or beside a top or left taskbar, so those count only as size.
pub fn screen_insets(display: u32) -> [f64; 4] {
    unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `Vec` that `screen_insets` lends EnumDisplayMonitors, which calls
        // back synchronously on this thread while nothing else touches it.
        unsafe { (*(data as *mut Vec<HMONITOR>)).push(monitor) };
        1
    }
    let mut monitors: Vec<HMONITOR> = Vec::new();
    // SAFETY: `collect` only pushes onto `monitors`, which outlives the call.
    unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(collect), (&raw mut monitors) as LPARAM) };
    let Some(&monitor) = monitors.get(display as usize) else { return [0.; 4] };
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `info` is a MONITORINFO with `cbSize` set, as GetMonitorInfoW requires.
    if unsafe { GetMonitorInfoW(monitor, &raw mut info) } == 0 {
        return [0.; 4];
    }
    let [ml, mt, mr, mb] = [info.rcMonitor.left, info.rcMonitor.top, info.rcMonitor.right, info.rcMonitor.bottom].map(f64::from);
    let [wl, wt, wr, wb] = [info.rcWork.left, info.rcWork.top, info.rcWork.right, info.rcWork.bottom].map(f64::from);
    let (fw, fh) = (mr - ml, mb - mt);
    if fw <= 0. || fh <= 0. {
        return [0.; 4];
    }
    [0., 0., ((wl - ml) + (mr - wr)) / fw, ((wt - mt) + (mb - wb)) / fh]
}

/// How long ago the user last pressed a key, clicked or moved the pointer, in any app.
pub fn input_idle() -> std::time::Duration {
    let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: `info` is a valid out-parameter whose size field is set.
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return std::time::Duration::ZERO;
    }
    // SAFETY: reads the system tick count; both counts wrap together after 49.7 days.
    let now = unsafe { GetTickCount() };
    std::time::Duration::from_millis(u64::from(now.wrapping_sub(info.dwTime)))
}

/// Whether a window of this process is the foreground window.
pub fn app_active() -> bool {
    let mut pid = 0;
    // SAFETY: `pid` is a valid out-parameter; a null window yields no process.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    pid == std::process::id()
}

/// The foreground window, if this thread made it.
pub fn own_foreground_window() -> Option<windows::Win32::Foundation::HWND> {
    // SAFETY: reads the foreground window, which may be null.
    let window = unsafe { GetForegroundWindow() };
    // SAFETY: a null process id pointer is allowed; a null window yields thread 0, never this one.
    let own = unsafe { GetWindowThreadProcessId(window, std::ptr::null_mut()) == GetCurrentThreadId() };
    own.then_some(windows::Win32::Foundation::HWND(window as *mut _))
}

/// Whether Alt, which Windows calls the Option key's counterpart, is down now.
pub fn option_held() -> bool {
    // SAFETY: reads the key state; the high bit is set while the key is down.
    unsafe { GetKeyState(i32::from(VK_MENU)) < 0 }
}

/// Whether Shift is down now, also before any window has had a key event.
pub fn shift_held() -> bool {
    // SAFETY: reads the key state; the high bit is set while the key is down.
    unsafe { GetAsyncKeyState(i32::from(VK_SHIFT)) < 0 }
}

/// Whether Ctrl, Alt or a Windows key is down now, also while a web view has the keyboard.
pub fn modifier_held() -> bool {
    [VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(|key| {
        // SAFETY: reads the key state; the high bit is set while the key is down.
        unsafe { GetAsyncKeyState(i32::from(key)) < 0 }
    })
}

/// Only a macOS bundle has an identifier.
pub fn bundle_identifier() -> Option<String> {
    None
}

/// Tarn's URL handler, which the browser registration names for http and https.
const PROG_ID: &str = "TarnURL";
const CLIENT: &str = r"Software\Clients\StartMenuInternet\Tarn";
/// Marks the rest of a launch command line as one URL, as Chrome registers it.
const SINGLE_ARGUMENT: &str = "--single-argument";

fn set_value(key: &str, name: Option<&str>, value: &str) -> bool {
    let (key, name, value) = (wide(key), name.map(wide), wide(value));
    let bytes = u32::try_from(value.len() * 2).unwrap_or(u32::MAX);
    // SAFETY: NUL-terminated strings that outlive the call; the data is `bytes` long.
    let status = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ref().map_or(std::ptr::null(), |n| n.as_ptr()), REG_SZ, value.as_ptr().cast(), bytes)
    };
    status == 0
}

fn value(key: &str, name: &str) -> Option<String> {
    let (key, name) = (wide(key), wide(name));
    let mut buffer = [0u16; 2048];
    let mut size = u32::try_from(size_of_val(&buffer)).unwrap_or(0);
    // SAFETY: NUL-terminated strings; `buffer` holds `size` bytes, and RRF_RT_REG_SZ ends it with NUL.
    let status =
        unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buffer.as_mut_ptr().cast(), &mut size) };
    (status == 0).then(|| String::from_utf16_lossy(&buffer[..(size as usize / 2).saturating_sub(1)]))
}

/// Bundle identifiers are macOS's; Windows shows the letter tile instead.
pub fn app_icon_png(_bundles: &[&str], _pixels: isize) -> Option<Vec<u8>> {
    None
}

/// Whether the user chose Tarn for https links.
pub fn is_default_browser() -> bool {
    value(r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice", "ProgId").as_deref() == Some(PROG_ID)
}

/// Registers this executable as a browser for the current user and opens Windows' default-apps
/// settings at it; Windows lets only the user make the choice, so the result shows later in
/// `is_default_browser`.
pub fn make_default_browser() {
    let Some(exe) = std::env::current_exe().ok().and_then(|p| p.to_str().map(str::to_owned)) else { return };
    if !register_browser(&exe) {
        return;
    }
    let (verb, target) = (wide("open"), wide("ms-settings:defaultapps?registeredAppUser=Tarn"));
    // SAFETY: NUL-terminated strings that outlive the call.
    unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
}

/// Points an earlier Make Default at the installed `tarn.exe` once the install folder moved, as it
/// does when the user profile moves to another drive. Development builds leave it alone.
pub fn refresh_browser_registration() {
    let Some(installed) = local_app_data().map(|d| d.join(r"Programs\Tarn\tarn.exe")) else { return };
    let running = std::env::current_exe().and_then(std::fs::canonicalize).ok();
    let (Some(exe), true) = (installed.to_str(), running.is_some() && running == std::fs::canonicalize(&installed).ok()) else { return };
    let found = [
        value(&format!(r"Software\Classes\{PROG_ID}\shell\open\command"), ""),
        value(&format!(r"{CLIENT}\shell\open\command"), ""),
        value(r"Software\RegisteredApplications", "Tarn"),
    ];
    if registration_stale(exe, &found) {
        register_browser(exe);
    }
}

/// Whether an earlier registration, also one a failed write left unfinished, names another
/// executable than `exe`.
fn registration_stale(exe: &str, found: &[Option<String>; 3]) -> bool {
    let current = [open_command(exe), format!("\"{exe}\""), format!(r"{CLIENT}\Capabilities")];
    found.iter().any(Option::is_some) && found.iter().zip(&current).any(|(found, current)| !found.as_ref().is_some_and(|f| f.eq_ignore_ascii_case(current)))
}

/// Chromium, which parses this command line first, takes everything after the marker as one URL,
/// so a link cannot add switches.
fn open_command(exe: &str) -> String {
    format!("\"{exe}\" {SINGLE_ARGUMENT} %1")
}

fn register_browser(exe: &str) -> bool {
    let command = open_command(exe);
    let classes = format!(r"Software\Classes\{PROG_ID}");
    let registered = set_value(&classes, None, "Tarn URL")
        && set_value(&format!(r"{classes}\DefaultIcon"), None, &format!("{exe},0"))
        && set_value(&format!(r"{classes}\shell\open\command"), None, &command)
        && set_value(CLIENT, None, "Tarn")
        && set_value(&format!(r"{CLIENT}\shell\open\command"), None, &format!("\"{exe}\""))
        && set_value(&format!(r"{CLIENT}\Capabilities"), Some("ApplicationName"), "Tarn")
        && set_value(&format!(r"{CLIENT}\Capabilities"), Some("ApplicationDescription"), "A private web browser.")
        && ["http", "https"].iter().all(|scheme| set_value(&format!(r"{CLIENT}\Capabilities\URLAssociations"), Some(scheme), PROG_ID))
        && set_value(r"Software\RegisteredApplications", Some("Tarn"), &format!(r"{CLIENT}\Capabilities"));
    if registered {
        // SAFETY: tells the shell file associations changed; no item arguments.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
    }
    registered
}

/// Gives `dir`, a portable Tarn's data folder, a protected access list for the current user,
/// SYSTEM and Administrators, as Local AppData has for an install, unless it has a protected one
/// already; everything inside inherits it. Fails on a file system without permissions, such as
/// exFAT, and on a folder whose access list the user may not change.
pub fn restrict_to_user(dir: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{ERROR_INVALID_SECURITY_DESCR, ERROR_SUCCESS, LocalFree};
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1, SE_FILE_OBJECT, SetNamedSecurityInfoW,
    };
    use windows_sys::Win32::Security::{ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};
    std::fs::create_dir_all(dir)?;
    let path: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    if dacl_protected(&path)? {
        return Ok(());
    }
    let sddl = wide(&format!("D:P(A;OICI;FA;;;{})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)", current_user_sid()?));
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: `sddl` is NUL-terminated; on success `descriptor` is a LocalAlloc block freed below.
    if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut descriptor, std::ptr::null_mut()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let (mut present, mut defaulted, mut dacl) = (0, 0, std::ptr::null_mut::<ACL>());
    // SAFETY: `descriptor` is the valid descriptor made above; `dacl` points into it.
    let found = unsafe { GetSecurityDescriptorDacl(descriptor, &mut present, &mut dacl, &mut defaulted) } != 0 && present != 0;
    let status = if found {
        // SAFETY: `path` is NUL-terminated and `dacl` stays valid until `descriptor` is freed below.
        unsafe {
            SetNamedSecurityInfoW(
                path.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                dacl,
                std::ptr::null(),
            )
        }
    } else {
        ERROR_INVALID_SECURITY_DESCR
    };
    // SAFETY: frees the block ConvertStringSecurityDescriptorToSecurityDescriptorW allocated.
    unsafe { LocalFree(descriptor) };
    if status == ERROR_SUCCESS { Ok(()) } else { Err(std::io::Error::from_raw_os_error(status as i32)) }
}

/// Whether the object at `path` (NUL-terminated) has a protected access list, one that inherits nothing.
fn dacl_protected(path: &[u16]) -> std::io::Result<bool> {
    use windows_sys::Win32::Foundation::{ERROR_SUCCESS, LocalFree};
    use windows_sys::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows_sys::Win32::Security::{DACL_SECURITY_INFORMATION, GetSecurityDescriptorControl, PSECURITY_DESCRIPTOR, SE_DACL_PROTECTED};
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: `path` is NUL-terminated; on success `descriptor` is a LocalAlloc block freed below.
    let status = unsafe {
        GetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut descriptor,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(std::io::Error::from_raw_os_error(status as i32));
    }
    let (mut control, mut revision) = (0u16, 0u32);
    // SAFETY: `descriptor` is valid until it is freed below.
    let read = unsafe { GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) } != 0;
    // SAFETY: frees the block GetNamedSecurityInfoW allocated.
    unsafe { LocalFree(descriptor) };
    Ok(read && control & SE_DACL_PROTECTED != 0)
}

/// The SID of the user this process runs as, in SDDL's `S-1-…` form.
pub(crate) fn current_user_sid() -> std::io::Result<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::TOKEN_QUERY;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: the current-process pseudo handle needs no closing; `token` is closed below.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let sid = token_user_sid(token);
    // SAFETY: closes the token opened above.
    unsafe { CloseHandle(token) };
    sid
}

/// The SID of the user `token` belongs to, in SDDL's `S-1-…` form; the caller keeps `token` open.
pub(crate) fn token_user_sid(token: windows_sys::Win32::Foundation::HANDLE) -> std::io::Result<String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_USER, TokenUser};
    let mut buffer = vec![0u64; 128];
    let mut written = 0;
    // SAFETY: `token` is open with query access; `buffer` is writable for the size passed and aligned for TOKEN_USER.
    if unsafe { GetTokenInformation(token, TokenUser, buffer.as_mut_ptr().cast(), (buffer.len() * 8) as u32, &mut written) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let mut text: windows_sys::core::PWSTR = std::ptr::null_mut();
    // SAFETY: `buffer` now holds a TOKEN_USER whose SID points into `buffer`; on success `text` is a
    // LocalAlloc string freed below.
    if unsafe { ConvertSidToStringSidW((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: `text` is a NUL-terminated wide string until it is freed below.
    let sid = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, (0..).take_while(|&i| *text.add(i) != 0).count()) });
    // SAFETY: frees the string ConvertSidToStringSidW allocated.
    unsafe { LocalFree(text.cast()) };
    Ok(sid)
}

/// The user's Local AppData folder as the shell resolves it, the folder the installer uses too;
/// for when `LOCALAPPDATA` is missing from the environment.
pub fn local_app_data() -> Option<PathBuf> {
    known_folder(&FOLDERID_LocalAppData)
}

fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut path: windows_sys::core::PWSTR = std::ptr::null_mut();
    // SAFETY: `path` receives a NUL-terminated string the shell allocates, freed below.
    let status = unsafe { SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut path) };
    let dir = (status >= 0 && !path.is_null()).then(|| {
        // SAFETY: `path` is a valid NUL-terminated wide string until it is freed below.
        let units = unsafe { std::slice::from_raw_parts(path, (0..).take_while(|&i| *path.add(i) != 0).count()) };
        PathBuf::from(std::ffi::OsString::from_wide(units))
    });
    // SAFETY: frees the shell's allocation; null is allowed.
    unsafe { CoTaskMemFree(path.cast()) };
    dir.filter(|d| d.is_absolute())
}

/// A modal alert for when no window can show the message; returns once the user dismisses it.
pub fn alert(message: &str, detail: &str) {
    let (text, caption) = (wide(detail), wide(message));
    // SAFETY: both strings are NUL-terminated and outlive the call.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), MB_OK | MB_ICONWARNING) };
}

/// Hands a URL to the app registered for its scheme. Callers must have asked the user first.
/// Refused: what the Windows shell would treat as a local program or path rather than a URL.
pub fn open_external(url: &Url) -> bool {
    if !external_allowed(url) {
        return false;
    }
    let (verb, target) = (wide("open"), wide(url.as_str()));
    // SAFETY: NUL-terminated strings that outlive the call.
    let result = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    result as isize > 32
}

/// A one-letter scheme is a drive (`C:/Windows/notepad.exe`); the others run programs, open
/// folders, search the disk or hand the URL to handlers with known exploit chains.
fn external_allowed(url: &Url) -> bool {
    const REFUSED: &[&str] = &[
        "file",
        "javascript",
        "data",
        "vbscript",
        "shell",
        "ms-msdt",
        "search",
        "search-ms",
        "ms-settings",
        "ms-officecmd",
        "ms-cxh",
        "ms-cxh-full",
        "ms-appinstaller",
        "hcp",
        "its",
        "mk",
        "ms-its",
        "ldap",
        "microsoft-edge",
        "ms-word",
        "ms-excel",
        "ms-powerpoint",
        "ms-access",
        "ms-visio",
        "ms-project",
        "ms-publisher",
        "ms-infopath",
        "ms-spd",
        "onenote",
    ];
    let scheme = url.scheme();
    scheme.len() > 1 && !REFUSED.contains(&scheme)
}

#[cfg(test)]
mod tests {
    use url::Url;

    #[test]
    fn a_portable_data_folder_admits_only_the_user_system_and_administrators() {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
        use windows_sys::Win32::Security::{ACL, DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("Data");
        let path: Vec<u16> = data.as_os_str().encode_wide().chain(Some(0)).collect();
        super::restrict_to_user(&data).unwrap();
        assert!(super::dacl_protected(&path).unwrap(), "inherited permissions no longer apply");
        super::restrict_to_user(&data).unwrap();
        assert!(super::current_user_sid().unwrap().starts_with("S-1-"));
        let (mut dacl, mut descriptor): (*mut ACL, PSECURITY_DESCRIPTOR) = (std::ptr::null_mut(), std::ptr::null_mut());
        // SAFETY: `path` is NUL-terminated; on success `descriptor` is a LocalAlloc block freed below and `dacl` points into it.
        let status = unsafe {
            GetNamedSecurityInfoW(
                path.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut dacl,
                std::ptr::null_mut(),
                &mut descriptor,
            )
        };
        assert_eq!(status, 0);
        // SAFETY: `dacl` points into `descriptor`, valid until freed below.
        assert_eq!(unsafe { (*dacl).AceCount }, 3, "the user, SYSTEM and Administrators");
        // SAFETY: frees the block GetNamedSecurityInfoW allocated.
        unsafe { LocalFree(descriptor) };
    }

    #[test]
    fn local_programs_and_shell_paths_are_refused() {
        for refused in [
            "C:/Windows/System32/cmd.exe",
            "file:///C:/x.exe",
            "shell:startup",
            "search-ms:query=x",
            "ms-msdt:/id",
            "javascript:alert(1)",
            "ms-officecmd:{}",
            "ms-appinstaller:?source=x",
        ] {
            assert!(!super::external_allowed(&Url::parse(refused).unwrap()), "{refused}");
        }
        for allowed in ["mailto:a@example.com", "zoommtg://join", "tel:+491234"] {
            assert!(super::external_allowed(&Url::parse(allowed).unwrap()), "{allowed}");
        }
    }

    #[test]
    fn a_moved_or_unfinished_registration_is_stale() {
        let exe = r"D:\Users\a\AppData\Local\Programs\Tarn\tarn.exe";
        let old = r"C:\Users\a\AppData\Local\Programs\Tarn\tarn.exe";
        let of = |exe: &str| [Some(super::open_command(exe)), Some(format!("\"{exe}\"")), Some(format!(r"{}\Capabilities", super::CLIENT))];
        assert!(!super::registration_stale(exe, &[None, None, None]), "never registered");
        assert!(!super::registration_stale(exe, &of(exe)));
        assert!(!super::registration_stale(exe, &of(&exe.to_uppercase())), "case differs only");
        assert!(super::registration_stale(exe, &of(old)), "install folder moved");
        let [command, _, listed] = of(exe);
        assert!(super::registration_stale(exe, &[command.clone(), None, listed]), "a write failed after the link command");
        assert!(super::registration_stale(exe, &[command, Some(format!("\"{exe}\"")), None]), "never listed in Default Apps");
    }
}
