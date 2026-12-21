//! Real desktop integration through supported Shell APIs:
//! IShellWindows::FindWindowSW(SWC_DESKTOP) → IShellBrowser → IFolderView2.
//! No Explorer injection, no undocumented ListView messages, no elevation.

use super::{DesktopPaths, DesktopView, ViewFactory};
use crate::error::{Error, Result};
use crate::types::{Monitor, Point, Rect, Size, ViewInfo, ViewItem};
use std::path::PathBuf;
use windows::core::{Interface, PWSTR, VARIANT};
use windows::Win32::Foundation::{BOOL, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IServiceProvider, CLSCTX_ALL};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::Common::{ITEMIDLIST, STRRET};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_PublicDesktop, IEnumIDList, IFolderView2, IShellBrowser, IShellFolder, IShellWindows, SHGetKnownFolderPath, ShellWindows,
    StrRetToStrW, FWF_AUTOARRANGE, FWF_NOICONS, FWF_SNAPTOGRID, KF_FLAG_DEFAULT, SHGDN_FORPARSING, SHGDN_NORMAL, SID_STopLevelBrowser, SVGIO_ALLVIEW,
    SVSI_POSITIONITEM, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN};

pub fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let p: PWSTR = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

/// User desktop (follows OneDrive / folder redirection) and the public desktop.
pub fn desktop_paths() -> Result<DesktopPaths> {
    let user = known_folder(&FOLDERID_Desktop).ok_or_else(|| Error::new("could not locate the Desktop folder"))?;
    let public = known_folder(&FOLDERID_PublicDesktop);
    Ok(DesktopPaths { user, public })
}

pub fn local_app_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("FOMD")
}

pub fn roaming_app_dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("FOMD")
}

struct Pidl(*mut ITEMIDLIST);
impl Drop for Pidl {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0 as *const _)) }
    }
}

pub struct ShellDesktopView {
    view: IFolderView2,
    folder: IShellFolder,
}

pub struct ShellViewFactory;

impl ViewFactory for ShellViewFactory {
    fn open(&self) -> Result<Box<dyn DesktopView>> {
        // Explorer may be restarting: retry briefly.
        let mut last = None;
        for _ in 0..20 {
            match ShellDesktopView::open() {
                Ok(v) => return Ok(Box::new(v)),
                Err(e) => {
                    last = Some(e);
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
            }
        }
        Err(last.unwrap_or_else(|| Error::new("desktop view unavailable")).context("could not reach the Explorer desktop (is Explorer running?)"))
    }
}

impl ShellDesktopView {
    /// Must be called on a thread with COM initialized (STA).
    pub fn open() -> Result<ShellDesktopView> {
        unsafe {
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
            let loc = VARIANT::from(0i32); // CSIDL_DESKTOP
            let empty = VARIANT::default();
            let mut hwnd = 0i32;
            let disp = windows.FindWindowSW(&loc, &empty, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
            let sp: IServiceProvider = disp.cast()?;
            let browser: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser)?;
            let shell_view = browser.QueryActiveShellView()?;
            let view: IFolderView2 = shell_view.cast()?;
            let folder: IShellFolder = view.GetFolder()?;
            Ok(ShellDesktopView { view, folder })
        }
    }

    fn enum_pidls(&self) -> Result<Vec<Pidl>> {
        unsafe {
            let e: IEnumIDList = self.view.Items(SVGIO_ALLVIEW)?;
            let mut out = Vec::new();
            loop {
                let mut arr = [std::ptr::null_mut::<ITEMIDLIST>(); 1];
                let mut fetched = 0u32;
                let hr = e.Next(&mut arr, Some(&mut fetched));
                if hr.is_err() || fetched == 0 {
                    break;
                }
                out.push(Pidl(arr[0]));
            }
            Ok(out)
        }
    }

    fn name_of(&self, pidl: &Pidl, flags: windows::Win32::UI::Shell::SHGDNF) -> Option<String> {
        unsafe {
            let mut sr = STRRET::default();
            self.folder.GetDisplayNameOf(pidl.0, flags, &mut sr).ok()?;
            let mut out = PWSTR::null();
            StrRetToStrW(&mut sr, Some(pidl.0), &mut out).ok()?;
            let s = out.to_string().ok();
            CoTaskMemFree(Some(out.0 as *const _));
            s
        }
    }
}

unsafe extern "system" fn monitor_cb(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    let v = &mut *(data.0 as *mut Vec<Monitor>);
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if GetMonitorInfoW(h, &mut mi).as_bool() {
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let r = |r: RECT| Rect::new(r.left, r.top, r.right, r.bottom);
        v.push(Monitor { full: r(mi.rcMonitor), work: r(mi.rcWork), primary: mi.dwFlags & 1 != 0, dpi: dx });
    }
    BOOL(1)
}

/// Monitors in desktop-view coordinates (the desktop list view spans the virtual
/// screen, so its origin is the virtual screen's top-left).
pub fn monitors() -> Vec<Monitor> {
    let mut v: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(monitor_cb), LPARAM(&mut v as *mut _ as isize));
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        for m in v.iter_mut() {
            m.full = Rect::new(m.full.left - vx, m.full.top - vy, m.full.right - vx, m.full.bottom - vy);
            m.work = Rect::new(m.work.left - vx, m.work.top - vy, m.work.right - vx, m.work.bottom - vy);
        }
    }
    v
}

impl DesktopView for ShellDesktopView {
    fn info(&mut self) -> Result<ViewInfo> {
        unsafe {
            let mut sp = POINT::default();
            self.view.GetSpacing(&mut sp)?;
            let mut mode = windows::Win32::UI::Shell::FOLDERVIEWMODE::default();
            let mut icon = 48i32;
            let _ = self.view.GetViewModeAndIconSize(&mut mode, &mut icon);
            let flags = self.view.GetCurrentFolderFlags()?;
            Ok(ViewInfo {
                spacing: Size { w: sp.x, h: sp.y },
                icon_px: icon,
                auto_arrange: flags & FWF_AUTOARRANGE.0 as u32 != 0,
                snap_to_grid: flags & FWF_SNAPTOGRID.0 as u32 != 0,
                icons_hidden: flags & FWF_NOICONS.0 as u32 != 0,
                monitors: monitors(),
            })
        }
    }

    fn items(&mut self) -> Result<Vec<ViewItem>> {
        let mut out = Vec::new();
        for p in self.enum_pidls()? {
            let Some(parsing) = self.name_of(&p, SHGDN_FORPARSING) else { continue };
            let display = self.name_of(&p, SHGDN_NORMAL).unwrap_or_else(|| parsing.clone());
            let pos = unsafe { self.view.GetItemPosition(p.0) }.map(|pt| Point::new(pt.x, pt.y)).unwrap_or_default();
            out.push(ViewItem { parsing_name: parsing, display_name: display, position: pos });
        }
        Ok(out)
    }

    fn set_positions(&mut self, positions: &[(String, Point)]) -> Result<usize> {
        let pidls = self.enum_pidls()?;
        let mut by_name = std::collections::HashMap::new();
        for p in &pidls {
            if let Some(n) = self.name_of(p, SHGDN_FORPARSING) {
                by_name.insert(n.to_lowercase(), p.0 as *const ITEMIDLIST);
            }
        }
        let mut ids: Vec<*const ITEMIDLIST> = Vec::new();
        let mut pts: Vec<POINT> = Vec::new();
        for (k, p) in positions {
            if let Some(id) = by_name.get(&k.to_lowercase()) {
                ids.push(*id);
                pts.push(POINT { x: p.x, y: p.y });
            }
        }
        // Batches keep Explorer responsive on huge desktops.
        for (ci, chunk) in ids.chunks(64).enumerate() {
            let pc = &pts[ci * 64..ci * 64 + chunk.len()];
            unsafe { self.view.SelectAndPositionItems(chunk.len() as u32, chunk.as_ptr(), Some(pc.as_ptr()), SVSI_POSITIONITEM.0 as u32)? };
        }
        Ok(ids.len())
    }

    fn set_auto_arrange(&mut self, enabled: bool) -> Result<()> {
        unsafe {
            let mask = FWF_AUTOARRANGE.0 as u32;
            self.view.SetCurrentFolderFlags(mask, if enabled { mask } else { 0 })?;
        }
        Ok(())
    }
}
