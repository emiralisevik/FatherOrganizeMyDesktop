//! Native Win32 interface. A small fixed-size window in the Windows 7 idiom:
//! pale-blue gradient header, white body, grey footer with classic buttons,
//! Segoe UI, native controls, and a TaskDialog with command links for the
//! three post-organization choices.

mod cli;
mod sprite;

use sprite::{Anim, Sprites};

use crate::engine::{AutoArrangeChoice, Engine, Outcome, PreviewSummary, Request};
use crate::error::Result as FResult;
use crate::metadata::win::WinMetadata;
use crate::settings::Settings;
use crate::shell::wallpaper::ShellWallpaper;
use crate::shell::win::{local_app_dir, roaming_app_dir, ShellViewFactory};
use crate::shell::DesktopPaths;
use crate::txn::{JournalStore, RealFs, RollbackReport};
use crate::types::{Grouping, Mode};
use std::cell::RefCell;
use std::sync::Arc;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_APP_PROGRESS: u32 = WM_APP + 1;
const WM_APP_DONE: u32 = WM_APP + 2;
const TIMER_ANIM: usize = 7;

const ID_MODE: [i32; 3] = [1001, 1002, 1003];
const ID_GROUP: i32 = 1010;
const ID_ORGANIZE: i32 = 1020;
const ID_RESTORE: i32 = 1021;
const ID_STATUS: i32 = 1030;
const ID_PROGRESS: i32 = 1031;

const BTN_ACCEPT: i32 = 101;
const BTN_AGAIN: i32 = 102;
const BTN_FUKOFF: i32 = 103;

const BASE_W: i32 = 384;
const BASE_H: i32 = 336;
const HEADER_H: i32 = 64;
const FOOTER_H: i32 = 46;

fn wstr(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

enum Job {
    Organize(Request),
    Retry,
    Accept,
    Cancel,
    Undo,
}

enum JobResult {
    Organized(FResult<Outcome>),
    Accepted(FResult<String>),
    Cancelled(FResult<RollbackReport>),
    Undone(FResult<Option<RollbackReport>>),
}

struct Controls {
    modes: [HWND; 3],
    descs: [HWND; 3],
    group_box_mode: HWND,
    group_box_group: HWND,
    combo: HWND,
    organize: HWND,
    restore: HWND,
    status: HWND,
    progress: HWND,
}

struct App {
    hwnd: HWND,
    c: Option<Controls>,
    font: HFONT,
    font_title: HFONT,
    font_small: HFONT,
    white: HBRUSH,
    engine: Option<Engine>,
    busy: bool,
    close_requested: bool,
    settings: Settings,
    settings_dir: std::path::PathBuf,
    dpi: i32,
    last_request: Option<Request>,
    sprites: Option<Sprites>,
    anim: Anim,
    frame: i32,
    /// frames left before a one-shot animation returns to idle
    anim_left: i32,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut b| b.as_mut().map(f)))
}

fn scale(v: i32, dpi: i32) -> i32 {
    v * dpi / 96
}

pub fn build_engine() -> FResult<Engine> {
    let paths = DesktopPaths::detect()?;
    let store = JournalStore::new(local_app_dir())?;
    Ok(Engine::new(Arc::new(RealFs), Arc::new(ShellViewFactory), Arc::new(WinMetadata::default()), Arc::new(ShellWallpaper), paths, store))
}

pub fn app_main(args: Vec<String>) -> i32 {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    }
    crate::diagnostics::init(local_app_dir().join("logs"));
    if args.len() > 1 {
        return cli::run(&args[1..]);
    }
    let mut engine = match build_engine() {
        Ok(e) => e,
        Err(e) => {
            message(HWND::default(), &format!("FOMD could not start:\n\n{e}"), MB_ICONERROR);
            return 1;
        }
    };
    // Crash recovery before anything else.
    match engine.recover() {
        Ok(Some(msg)) => message(HWND::default(), &msg, MB_ICONINFORMATION),
        Ok(None) => {}
        Err(e) => message(HWND::default(), &format!("Recovery could not complete: {e}\n\nThe journal was kept in {}.", local_app_dir().display()), MB_ICONWARNING),
    }
    unsafe {
        let icc = INITCOMMONCONTROLSEX { dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_STANDARD_CLASSES | ICC_PROGRESS_CLASS | ICC_WIN95_CLASSES };
        let _ = InitCommonControlsEx(&icc);
        let hinst: HINSTANCE = GetModuleHandleW(None).map(|h| h.into()).unwrap_or_default();
        let class = w!("FOMDMainWindow");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            hIcon: LoadImageW(hinst, PCWSTR(1 as _), IMAGE_ICON, 0, 0, LR_DEFAULTSIZE | LR_SHARED)
                .map(|h| HICON(h.0))
                .unwrap_or_else(|_| LoadIconW(None, IDI_APPLICATION).unwrap_or_default()),
            hIconSm: LoadImageW(hinst, PCWSTR(1 as _), IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_SHARED).map(|h| HICON(h.0)).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH::default(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let settings_dir = roaming_app_dir();
        let settings = Settings::load(&settings_dir);
        APP.with(|a| {
            *a.borrow_mut() = Some(App {
                hwnd: HWND::default(),
                c: None,
                font: HFONT::default(),
                font_title: HFONT::default(),
                font_small: HFONT::default(),
                white: CreateSolidBrush(rgb(255, 255, 255)),
                engine: Some(engine),
                busy: false,
                close_requested: false,
                settings,
                settings_dir,
                dpi: 96,
                last_request: None,
                sprites: Sprites::load(),
                anim: Anim::Idle,
                frame: 0,
                anim_left: 0,
            })
        });
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let hwnd = match CreateWindowExW(WINDOW_EX_STYLE::default(), class, w!("FatherOrganizeMyDesktop"), style, CW_USEDEFAULT, CW_USEDEFAULT, 400, 380, None, None, hinst, None) {
            Ok(h) => h,
            Err(_) => return 1,
        };
        let dpi = GetDpiForWindow(hwnd).max(96) as i32;
        with_app(|a| {
            a.hwnd = hwnd;
            a.dpi = dpi;
        });
        create_controls(hwnd, dpi);
        resize_for_dpi(hwnd, dpi);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if !IsDialogMessageW(hwnd, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    0
}

fn message(hwnd: HWND, text: &str, icon: MESSAGEBOX_STYLE) {
    let t = wstr(text);
    unsafe {
        MessageBoxW(hwnd, PCWSTR(t.as_ptr()), w!("FatherOrganizeMyDesktop"), icon | MB_OK);
    }
}

fn ask(hwnd: HWND, text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let t = wstr(text);
    unsafe { MessageBoxW(hwnd, PCWSTR(t.as_ptr()), w!("FatherOrganizeMyDesktop"), style) }
}

unsafe fn make_font(dpi: i32, pt: i32, weight: i32) -> HFONT {
    CreateFontW(
        -(pt * dpi / 72),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        0,
        w!("Segoe UI"),
    )
}

unsafe fn child(parent: HWND, class: PCWSTR, text: &str, style: WINDOW_STYLE, id: i32) -> HWND {
    let t = wstr(text);
    CreateWindowExW(
        WINDOW_EX_STYLE::default(),
        class,
        PCWSTR(t.as_ptr()),
        WS_CHILD | WS_VISIBLE | style,
        0,
        0,
        10,
        10,
        parent,
        HMENU(id as isize as *mut _),
        GetModuleHandleW(None).map(|h| h.into()).unwrap_or(HINSTANCE::default()),
        None,
    )
    .unwrap_or_default()
}

unsafe fn create_controls(hwnd: HWND, dpi: i32) {
    let bs = |s: i32| WINDOW_STYLE(s as u32);
    let gm = child(hwnd, w!("BUTTON"), "Organization mode", bs(BS_GROUPBOX), 0);
    let labels = ["Shortcuts", "Folders", "F.E.A.O."];
    let descs = ["Group shortcuts into tidy sections. Files stay put.", "Sort loose files into sensible folders.", "Everything. All of it. Right now."];
    let mut modes = [HWND::default(); 3];
    let mut dh = [HWND::default(); 3];
    for i in 0..3 {
        let extra = if i == 0 { WS_GROUP | WS_TABSTOP } else { WINDOW_STYLE(0) };
        modes[i] = child(hwnd, w!("BUTTON"), labels[i], bs(BS_AUTORADIOBUTTON) | extra, ID_MODE[i]);
        dh[i] = child(hwnd, w!("STATIC"), descs[i], WINDOW_STYLE(0), 0);
    }
    let gg = child(hwnd, w!("BUTTON"), "Group by", bs(BS_GROUPBOX), 0);
    let combo = child(hwnd, w!("COMBOBOX"), "", bs(CBS_DROPDOWNLIST) | WS_TABSTOP | WS_VSCROLL | WS_GROUP, ID_GROUP);
    for s in ["By purpose", "By usage", "By color", "Automatic"] {
        let t = wstr(s);
        SendMessageW(combo, CB_ADDSTRING, WPARAM(0), LPARAM(t.as_ptr() as isize));
    }
    let status = child(hwnd, w!("STATIC"), "Ready when you are.", WINDOW_STYLE(0x000C | 0x4000), ID_STATUS);
    let progress = child(hwnd, PROGRESS_CLASSW, "", WINDOW_STYLE(PBS_MARQUEE), ID_PROGRESS);
    let _ = ShowWindow(progress, SW_HIDE);
    let restore = child(hwnd, w!("BUTTON"), "Restore...", bs(BS_PUSHBUTTON) | WS_TABSTOP | WS_GROUP, ID_RESTORE);
    let organize = child(hwnd, w!("BUTTON"), "Organize", bs(BS_DEFPUSHBUTTON) | WS_TABSTOP, ID_ORGANIZE);
    with_app(|a| {
        a.c = Some(Controls { modes, descs: dh, group_box_mode: gm, group_box_group: gg, combo, organize, restore, status, progress });
        let mi = match a.settings.mode {
            Mode::Shortcuts => 0,
            Mode::Folders => 1,
            Mode::Feao => 2,
        };
        SendMessageW(modes[mi], BM_SETCHECK, WPARAM(BST_CHECKED.0 as usize), LPARAM(0));
        let gi = match a.settings.grouping {
            Grouping::Purpose => 0,
            Grouping::Usage => 1,
            Grouping::Color => 2,
            Grouping::Automatic => 3,
        };
        SendMessageW(combo, CB_SETCURSEL, WPARAM(gi), LPARAM(0));
        let can_undo = a.engine.as_ref().map(|e| e.can_undo()).unwrap_or(false);
        let _ = EnableWindow(restore, BOOL(can_undo as i32));
    });
    apply_fonts_and_layout(hwnd, dpi);
    update_group_enabled();
}

unsafe fn apply_fonts_and_layout(hwnd: HWND, dpi: i32) {
    let (font, small) = with_app(|a| {
        for f in [a.font, a.font_title, a.font_small] {
            if !f.is_invalid() {
                let _ = DeleteObject(f);
            }
        }
        a.font = make_font(dpi, 9, 400);
        a.font_title = make_font(dpi, 12, 600);
        a.font_small = make_font(dpi, 8, 400);
        a.dpi = dpi;
        (a.font, a.font_small)
    })
    .unwrap();
    let s = |v: i32| scale(v, dpi);
    let place = |h: HWND, x: i32, y: i32, w: i32, hh: i32| {
        let _ = SetWindowPos(h, None, s(x), s(y), s(w), s(hh), SWP_NOZORDER | SWP_NOACTIVATE);
    };
    with_app(|a| {
        let c = a.c.as_ref().unwrap();
        place(c.group_box_mode, 12, HEADER_H + 10, BASE_W - 24, 110);
        for i in 0..3 {
            let y = HEADER_H + 32 + i as i32 * 28;
            place(c.modes[i], 26, y, 92, 20);
            place(c.descs[i], 122, y + 3, BASE_W - 146, 18);
        }
        place(c.group_box_group, 12, HEADER_H + 126, BASE_W - 24, 54);
        place(c.combo, 26, HEADER_H + 148, 180, 200);
        place(c.status, 14, HEADER_H + 190, BASE_W - 28, 18);
        place(c.progress, 14, HEADER_H + 210, BASE_W - 28, 12);
        let fy = BASE_H - FOOTER_H + 10;
        place(c.restore, 12, fy, 88, 26);
        place(c.organize, BASE_W - 12 - 88, fy, 88, 26);
        let all = [c.group_box_mode, c.group_box_group, c.combo, c.status, c.restore, c.organize, c.modes[0], c.modes[1], c.modes[2]];
        for h in all {
            SendMessageW(h, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
        }
        for h in c.descs {
            SendMessageW(h, WM_SETFONT, WPARAM(small.0 as usize), LPARAM(1));
        }
    });
    let _ = InvalidateRect(hwnd, None, true);
}

unsafe fn resize_for_dpi(hwnd: HWND, dpi: i32) {
    let mut rc = RECT { left: 0, top: 0, right: scale(BASE_W, dpi), bottom: scale(BASE_H, dpi) };
    let style = WINDOW_STYLE(GetWindowLongW(hwnd, GWL_STYLE) as u32);
    let _ = windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi(&mut rc, style, false, WINDOW_EX_STYLE::default(), dpi as u32);
    let _ = SetWindowPos(hwnd, None, 0, 0, rc.right - rc.left, rc.bottom - rc.top, SWP_NOMOVE | SWP_NOZORDER);
}

fn update_group_enabled() {
    with_app(|a| unsafe {
        let c = a.c.as_ref().unwrap();
        let folders = SendMessageW(c.modes[1], BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == BST_CHECKED.0 as isize;
        let en = !folders && !a.busy;
        let _ = EnableWindow(c.combo, BOOL(en as i32));
        let _ = EnableWindow(c.group_box_group, BOOL(en as i32));
    });
}

fn current_request() -> Request {
    with_app(|a| unsafe {
        let c = a.c.as_ref().unwrap();
        let mut mode = Mode::Shortcuts;
        for (i, m) in [Mode::Shortcuts, Mode::Folders, Mode::Feao].iter().enumerate() {
            if SendMessageW(c.modes[i], BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == BST_CHECKED.0 as isize {
                mode = *m;
            }
        }
        let gi = SendMessageW(c.combo, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
        let grouping = match gi {
            0 => Grouping::Purpose,
            1 => Grouping::Usage,
            2 => Grouping::Color,
            _ => Grouping::Automatic,
        };
        a.settings.mode = mode;
        a.settings.grouping = grouping;
        a.settings.save(&a.settings_dir);
        Request { mode, grouping, auto_arrange: AutoArrangeChoice::Ask }
    })
    .unwrap()
}

fn set_status(text: &str) {
    with_app(|a| unsafe {
        if let Some(c) = &a.c {
            let t = wstr(text);
            let _ = SetWindowTextW(c.status, PCWSTR(t.as_ptr()));
        }
    });
}

fn set_busy(busy: bool) {
    with_app(|a| unsafe {
        a.busy = busy;
        let c = a.c.as_ref().unwrap();
        for h in [c.organize, c.restore, c.modes[0], c.modes[1], c.modes[2]] {
            let _ = EnableWindow(h, BOOL(!busy as i32));
        }
        if !busy {
            let can_undo = a.engine.as_ref().map(|e| e.can_undo()).unwrap_or(false);
            let _ = EnableWindow(c.restore, BOOL(can_undo as i32));
        }
        let _ = ShowWindow(c.progress, if busy { SW_SHOW } else { SW_HIDE });
        SendMessageW(c.progress, PBM_SETMARQUEE, WPARAM(busy as usize), LPARAM(30));
    });
    update_group_enabled();
}

/// Lends the engine to a worker thread (COM STA of its own) and posts the result back.
fn start_job(job: Job) {
    let taken = with_app(|a| (a.engine.take(), a.hwnd.0 as isize)).unwrap();
    let (Some(mut engine), hwnd) = taken else { return };
    set_busy(true);
    set_anim(Anim::Busy);
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        }
        let post = |s: &str| {
            let b = Box::new(s.to_string());
            unsafe {
                if PostMessageW(HWND(hwnd as *mut _), WM_APP_PROGRESS, WPARAM(0), LPARAM(Box::into_raw(b) as isize)).is_err() {
                    // window gone; nothing to do
                }
            }
        };
        let mut progress = |s: &str| post(s);
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match job {
            Job::Organize(r) => JobResult::Organized(engine.organize(r, &mut progress)),
            Job::Retry => JobResult::Organized(engine.retry(&mut progress)),
            Job::Accept => JobResult::Accepted(engine.accept()),
            Job::Cancel => JobResult::Cancelled(engine.cancel()),
            Job::Undo => JobResult::Undone(engine.undo_last()),
        }));
        let res = match res {
            Ok(r) => r,
            Err(_) => {
                // Something panicked mid-flight: the journal on disk still describes
                // everything, so recover from it right here.
                let msg = match engine.recover() {
                    Ok(_) => "Internal error; the original desktop was restored from the journal.".to_string(),
                    Err(e) => format!("Internal error; recovery reported: {e}"),
                };
                JobResult::Organized(Err(crate::error::Error::new(msg)))
            }
        };
        let payload = Box::new((engine, res));
        unsafe {
            let _ = PostMessageW(HWND(hwnd as *mut _), WM_APP_DONE, WPARAM(0), LPARAM(Box::into_raw(payload) as isize));
        }
    });
}

type TaskDialogIndirectFn = unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut BOOL) -> windows::core::HRESULT;

/// Shows the Win7-style command-link dialog. Returns BTN_* id.
fn preview_dialog(hwnd: HWND, s: &PreviewSummary) -> i32 {
    let instruction = s.remark.clone().unwrap_or_else(|| "Hm. Acceptable.".to_string());
    let mut content = s.lines.join("\n");
    if content.is_empty() {
        content = "Arrangement applied.".into();
    }
    content.push_str("\n\nThis is a live preview on your real desktop. Nothing is final until you accept.");
    let mut expanded = String::new();
    for (i, a) in s.attempts.iter().enumerate() {
        match a {
            Some(v) => expanded.push_str(&format!("Attempt {}: Inspector score {:.0}/100\n", i + 1, v * 100.0)),
            None => expanded.push_str(&format!("Attempt {}: no valid layout\n", i + 1)),
        }
    }
    for wmsg in &s.warnings {
        expanded.push_str(&format!("\u{2022} {wmsg}\n"));
    }
    let title = wstr("FatherOrganizeMyDesktop");
    let instr = wstr(&instruction);
    let cont = wstr(&content);
    let exp = wstr(expanded.trim_end());
    let b1 = wstr("Looks good enough.\nAccept the current arrangement.");
    let b2 = wstr("Nope. Do it again.\nRestore the original and try a different arrangement.");
    let b3 = wstr("Nope. Fuk off.\nRestore the original desktop exactly.");
    let buttons = [
        TASKDIALOG_BUTTON { nButtonID: BTN_ACCEPT, pszButtonText: PCWSTR(b1.as_ptr()) },
        TASKDIALOG_BUTTON { nButtonID: BTN_AGAIN, pszButtonText: PCWSTR(b2.as_ptr()) },
        TASKDIALOG_BUTTON { nButtonID: BTN_FUKOFF, pszButtonText: PCWSTR(b3.as_ptr()) },
    ];
    let more = wstr("Inspector's notes");
    let cfg = TASKDIALOGCONFIG {
        cbSize: std::mem::size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: hwnd,
        dwFlags: TDF_USE_COMMAND_LINKS | TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW,
        pszWindowTitle: PCWSTR(title.as_ptr()),
        pszMainInstruction: PCWSTR(instr.as_ptr()),
        pszContent: PCWSTR(cont.as_ptr()),
        cButtons: 3,
        pButtons: buttons.as_ptr(),
        nDefaultButton: BTN_ACCEPT,
        pszExpandedInformation: if expanded.is_empty() { PCWSTR::null() } else { PCWSTR(exp.as_ptr()) },
        pszCollapsedControlText: PCWSTR(more.as_ptr()),
        ..Default::default()
    };
    unsafe {
        if let Ok(lib) = LoadLibraryW(w!("comctl32.dll")) {
            if let Some(p) = GetProcAddress(lib, windows::core::s!("TaskDialogIndirect")) {
                let f: TaskDialogIndirectFn = std::mem::transmute(p);
                let mut pressed = 0i32;
                if f(&cfg, &mut pressed, std::ptr::null_mut(), std::ptr::null_mut()).is_ok() {
                    return if pressed == BTN_ACCEPT || pressed == BTN_AGAIN { pressed } else { BTN_FUKOFF };
                }
            }
        }
    }
    // Fallback for systems without comctl32 v6.
    let r = ask(hwnd, &format!("{instruction}\n\n{content}\n\nYes = Looks good enough.\nNo = Nope. Do it again.\nCancel = Nope. Fuk off."), MB_YESNOCANCEL | MB_ICONQUESTION);
    match r {
        IDYES => BTN_ACCEPT,
        IDNO => BTN_AGAIN,
        _ => BTN_FUKOFF,
    }
}

fn handle_done(hwnd: HWND, engine: Engine, res: JobResult) {
    with_app(|a| a.engine = Some(engine));
    set_busy(false);
    set_anim(match &res {
        JobResult::Organized(Ok(Outcome::Preview(s))) => match s.verdict {
            crate::review::Verdict::Approved(0) => Anim::Approve,
            _ => Anim::Scream,
        },
        JobResult::Organized(Ok(Outcome::Cancelled(_))) | JobResult::Organized(Err(_)) => Anim::Scream,
        JobResult::Accepted(Ok(_)) => Anim::Approve,
        _ => Anim::Idle,
    });
    let closing = with_app(|a| a.close_requested).unwrap_or(false);
    match res {
        JobResult::Organized(Ok(Outcome::Preview(s))) => {
            if closing {
                // Closing without accepting cancels the preview.
                cancel_sync();
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return;
            }
            set_status(s.remark.as_deref().unwrap_or("Preview applied. Your move."));
            match preview_dialog(hwnd, &s) {
                BTN_ACCEPT => {
                    set_status("Committing...");
                    start_job(Job::Accept);
                }
                BTN_AGAIN => start_job(Job::Retry),
                _ => {
                    set_status("Restoring the original desktop...");
                    start_job(Job::Cancel);
                }
            }
        }
        JobResult::Organized(Ok(Outcome::NeedsAutoArrangeDecision)) => {
            let r = ask(
                hwnd,
                "\"Auto arrange icons\" is on, so Windows decides where icons go.\n\nTurn it off for this preview? It is switched back on if you cancel.\n\nYes: turn it off temporarily\nNo: leave it on (files are organized, icons are not moved)",
                MB_YESNOCANCEL | MB_ICONQUESTION,
            );
            let choice = match r {
                IDYES => Some(AutoArrangeChoice::TurnOffTemporarily),
                IDNO => Some(AutoArrangeChoice::LeaveOn),
                _ => None,
            };
            match (choice, with_app(|a| a.last_request.clone()).flatten()) {
                (Some(c), Some(mut req)) => {
                    req.auto_arrange = c;
                    with_app(|a| a.last_request = Some(req.clone()));
                    start_job(Job::Organize(req));
                }
                _ => set_status("Fine. Nothing was changed."),
            }
        }
        JobResult::Organized(Ok(Outcome::NothingToDo(m))) => {
            set_status("Nothing to do.");
            message(hwnd, &m, MB_ICONINFORMATION);
        }
        JobResult::Organized(Ok(Outcome::Cancelled(m))) => {
            set_status("Cancelled. Desktop untouched.");
            message(hwnd, &m, MB_ICONWARNING);
        }
        JobResult::Organized(Err(e)) => {
            set_status("Stopped.");
            message(hwnd, &format!("FOMD stopped safely.\n\n{e}"), MB_ICONERROR);
        }
        JobResult::Accepted(Ok(m)) => set_status(&m),
        JobResult::Accepted(Err(e)) => message(hwnd, &format!("Could not commit: {e}"), MB_ICONERROR),
        JobResult::Cancelled(Ok(rep)) => {
            set_status("Original desktop restored.");
            if !rep.conflicts.is_empty() || !rep.kept_dirs.is_empty() {
                report_rollback(hwnd, &rep);
            }
        }
        JobResult::Cancelled(Err(e)) => message(hwnd, &format!("Restore problem: {e}\n\nFOMD will retry recovery on next launch."), MB_ICONERROR),
        JobResult::Undone(Ok(Some(rep))) => {
            set_status("Previous arrangement undone.");
            report_rollback(hwnd, &rep);
        }
        JobResult::Undone(Ok(None)) => set_status("Nothing to undo."),
        JobResult::Undone(Err(e)) => message(hwnd, &format!("Undo failed: {e}"), MB_ICONERROR),
    }
    if closing && !with_app(|a| a.busy).unwrap_or(false) {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

fn report_rollback(hwnd: HWND, rep: &RollbackReport) {
    let mut s = format!("Restored {} item(s).", rep.restored);
    for c in &rep.conflicts {
        s.push_str(&format!("\n\n{}: {}", c.original.display(), c.detail));
        if let Some(p) = &c.preserved_as {
            s.push_str(&format!(" (kept at {})", p.display()));
        }
    }
    for n in &rep.notes {
        s.push_str(&format!("\n\n{n}"));
    }
    message(hwnd, &s, if rep.conflicts.is_empty() { MB_ICONINFORMATION } else { MB_ICONWARNING });
}

/// Synchronous cancel on the UI thread (window closing / session ending).
fn cancel_sync() {
    let engine = with_app(|a| a.engine.take()).flatten();
    if let Some(mut e) = engine {
        if e.has_preview() {
            let _ = e.cancel();
        }
        with_app(|a| a.engine = Some(e));
    }
}

/// Starts an animation. Busy loops; Scream and Approve play twice, then idle.
fn set_anim(a: Anim) {
    let hwnd = with_app(|app| {
        app.anim = a;
        app.frame = 0;
        app.anim_left = match (a, app.sprites.as_ref()) {
            (Anim::Scream | Anim::Approve, Some(s)) => s.get(a).frames * 2,
            _ => 0,
        };
        let ms = app.sprites.as_ref().map(|s| s.get(a).ms).unwrap_or(100).max(40);
        unsafe {
            if a == Anim::Idle {
                let _ = KillTimer(app.hwnd, TIMER_ANIM);
            } else {
                SetTimer(app.hwnd, TIMER_ANIM, ms, None);
            }
        }
        app.hwnd
    });
    if let Some(h) = hwnd {
        invalidate_header(h);
    }
}

fn invalidate_header(hwnd: HWND) {
    let dpi = with_app(|a| a.dpi).unwrap_or(96);
    unsafe {
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let r = RECT { left: rc.right - scale(150, dpi), top: 0, right: rc.right, bottom: scale(HEADER_H, dpi) };
        let _ = InvalidateRect(hwnd, Some(&r), false);
    }
}

fn tick_anim() {
    let hwnd = with_app(|a| {
        a.frame += 1;
        if a.anim_left > 0 {
            a.anim_left -= 1;
            if a.anim_left == 0 {
                return (a.hwnd, true);
            }
        }
        (a.hwnd, false)
    });
    if let Some((h, done)) = hwnd {
        if done {
            set_anim(Anim::Idle);
        } else {
            invalidate_header(h);
        }
    }
}

unsafe fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let wdc = BeginPaint(hwnd, &mut ps);
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    // draw into a back buffer so the animated header does not flicker
    let hdc = CreateCompatibleDC(wdc);
    let back = CreateCompatibleBitmap(wdc, rc.right.max(1), rc.bottom.max(1));
    let old_back = SelectObject(hdc, back);
    let (dpi, ft, fs) = with_app(|a| (a.dpi, a.font_title, a.font)).unwrap();
    let hh = scale(HEADER_H, dpi);
    let fh = scale(FOOTER_H, dpi);
    // body
    let white = CreateSolidBrush(rgb(255, 255, 255));
    FillRect(hdc, &rc, white);
    let _ = DeleteObject(white);
    // Aero-ish header gradient: pale sky to muted blue
    let (top, bot) = ((246u8, 250u8, 255u8), (214u8, 229u8, 245u8));
    for y in 0..hh {
        let t = y as f32 / hh.max(1) as f32;
        let lerp = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
        let br = CreateSolidBrush(rgb(lerp(top.0, bot.0), lerp(top.1, bot.1), lerp(top.2, bot.2)));
        FillRect(hdc, &RECT { left: 0, top: y, right: rc.right, bottom: y + 1 }, br);
        let _ = DeleteObject(br);
    }
    let line = CreateSolidBrush(rgb(170, 192, 220));
    FillRect(hdc, &RECT { left: 0, top: hh, right: rc.right, bottom: hh + 1 }, line);
    let _ = DeleteObject(line);
    // footer
    let gray = CreateSolidBrush(rgb(240, 240, 240));
    FillRect(hdc, &RECT { left: 0, top: rc.bottom - fh, right: rc.right, bottom: rc.bottom }, gray);
    let _ = DeleteObject(gray);
    let sep = CreateSolidBrush(rgb(223, 223, 223));
    FillRect(hdc, &RECT { left: 0, top: rc.bottom - fh, right: rc.right, bottom: rc.bottom - fh + 1 }, sep);
    let _ = DeleteObject(sep);
    // Maestro Grumbleton, standing on the header line
    with_app(|a| {
        if let Some(s) = &a.sprites {
            let strip = s.get(a.anim);
            let zoom = (dpi / 96).max(1);
            let frame = if a.anim == Anim::Idle { 0 } else { a.frame };
            strip.draw(hdc, frame, rc.right - strip.w * zoom - scale(10, dpi), hh, zoom);
        }
    });
    // text
    SetBkMode(hdc, TRANSPARENT);
    let old = SelectObject(hdc, ft);
    SetTextColor(hdc, rgb(30, 57, 91));
    let mut title = wstr("FatherOrganizeMyDesktop");
    title.pop();
    let mut r = RECT { left: scale(16, dpi), top: scale(10, dpi), right: rc.right - scale(70, dpi), bottom: scale(34, dpi) };
    DrawTextW(hdc, &mut title, &mut r, DT_SINGLELINE | DT_LEFT | DT_NOPREFIX);
    SelectObject(hdc, fs);
    SetTextColor(hdc, rgb(70, 82, 98));
    let mut sub = wstr("Your desktop has been neglected long enough.");
    sub.pop();
    let mut r = RECT { left: scale(16, dpi), top: scale(36, dpi), right: rc.right - scale(70, dpi), bottom: scale(56, dpi) };
    DrawTextW(hdc, &mut sub, &mut r, DT_SINGLELINE | DT_LEFT | DT_NOPREFIX | DT_END_ELLIPSIS);
    SelectObject(hdc, old);
    let _ = BitBlt(wdc, 0, 0, rc.right, rc.bottom, hdc, 0, 0, SRCCOPY);
    SelectObject(hdc, old_back);
    let _ = DeleteObject(back);
    let _ = DeleteDC(hdc);
    let _ = EndPaint(hwnd, &ps);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_TIMER if wparam.0 == TIMER_ANIM => {
            tick_anim();
            LRESULT(0)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = HDC(wparam.0 as *mut _);
            let ctl = HWND(lparam.0 as *mut _);
            SetBkMode(hdc, TRANSPARENT);
            let (white, status, descs) = with_app(|a| {
                let c = a.c.as_ref();
                (a.white, c.map(|c| c.status).unwrap_or_default(), c.map(|c| c.descs).unwrap_or_default())
            })
            .unwrap_or_default();
            if ctl == status {
                SetTextColor(hdc, rgb(30, 80, 140));
            } else if descs.contains(&ctl) {
                SetTextColor(hdc, rgb(100, 100, 100));
            }
            LRESULT(white.0 as isize)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if ID_MODE.contains(&id) && code == BN_CLICKED {
                update_group_enabled();
            } else if id == ID_ORGANIZE && code == BN_CLICKED {
                let req = current_request();
                with_app(|a| a.last_request = Some(req.clone()));
                set_status("Here we go.");
                start_job(Job::Organize(req));
            } else if id == ID_RESTORE
                && code == BN_CLICKED
                && ask(hwnd, "Undo the last accepted arrangement?\n\nFiles go back to where they were and icon positions are restored. Broken shortcuts that were sent to the Recycle Bin can be restored from there.", MB_YESNO | MB_ICONQUESTION) == IDYES
            {
                start_job(Job::Undo);
            }
            LRESULT(0)
        }
        WM_APP_PROGRESS => {
            let s = Box::from_raw(lparam.0 as *mut String);
            set_status(&s);
            LRESULT(0)
        }
        WM_APP_DONE => {
            let b = Box::from_raw(lparam.0 as *mut (Engine, JobResult));
            let (engine, res) = *b;
            handle_done(hwnd, engine, res);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let dpi = (wparam.0 & 0xFFFF) as i32;
            let r = &*(lparam.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            apply_fonts_and_layout(hwnd, dpi);
            LRESULT(0)
        }
        WM_CLOSE => {
            let busy = with_app(|a| a.busy).unwrap_or(false);
            if busy {
                with_app(|a| a.close_requested = true);
                set_status("Finishing up, then restoring the original desktop...");
            } else {
                cancel_sync();
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                // Logging off / shutting down without accepting: restore now.
                cancel_sync();
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
