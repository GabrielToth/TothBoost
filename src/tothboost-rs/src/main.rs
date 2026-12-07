#![windows_subsystem = "windows"]

mod blocklist;
mod elevation;
mod engine;
mod models;
mod power;
mod profile;
mod restore;
mod scanner;
mod service;
mod snapshot;
mod startup;
mod tasks;
mod tweaks;
mod ui;
mod util;
mod utilities;

#[cfg(test)]
mod tests;

use std::ffi::c_void;
use std::io::Write;
use std::time::{Duration, Instant};

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::*;

fn app_ptr(hwnd: HWND) -> Option<&'static mut ui::App> {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut ui::App;
    if ptr.is_null() {
        None
    } else {
        unsafe { Some(&mut *ptr) }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            if let Some(app) = app_ptr(hwnd) {
                app.paint(hwnd);
            } else {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let _ = hdc;
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            if let Some(app) = app_ptr(hwnd) {
                app.on_size();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if let Some(app) = app_ptr(hwnd) {
                let x = (lp.0 & 0xFFFF) as i16 as i32;
                let y = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
                app.on_click(x, y);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            if let Some(app) = app_ptr(hwnd) {
                let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as i32;
                app.on_wheel(delta);
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(app) = app_ptr(hwnd) {
                app.on_char(wp.0 as u32);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if let Some(app) = app_ptr(hwnd) {
                app.on_key(wp.0 as u32);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if let Some(app) = app_ptr(hwnd) {
                app.on_timer(wp.0);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some(app) = app_ptr(hwnd) {
                let dpi = (wp.0 & 0xFFFF) as u32;
                app.on_dpi_changed(dpi);
            }
            let rect = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(lp.0 as *mut MINMAXINFO);
            let dpi = GetDpiForWindow(hwnd).max(96) as i32;
            info.ptMinTrackSize.x = 1120 * dpi / 96;
            info.ptMinTrackSize.y = 700 * dpi / 96;
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ui::App;
            if !ptr.is_null() {
                let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Renders the whole UI into an off-screen 32-bit DIB and writes it as a BMP.
/// Used for automated visual verification (`--screenshot <file> [--tab N]`).
fn save_screenshot(
    app: &mut ui::App,
    path: &str,
    logical_w: i32,
    logical_h: i32,
    dpi: u32,
) -> Result<()> {
    let pw = logical_w * dpi as i32 / 96;
    let ph = logical_h * dpi as i32 / 96;
    unsafe {
        let screen = GetDC(HWND::default());
        let mem = CreateCompatibleDC(screen);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: pw,
                biHeight: ph,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: (pw * ph * 4) as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, HANDLE::default(), 0)?;
        let old = SelectObject(mem, dib);
        app.render_to(mem, logical_w, logical_h);

        let pixel_bytes = (pw * ph * 4) as usize;
        let pixels = std::slice::from_raw_parts(bits as *const u8, pixel_bytes);
        let mut file = std::fs::File::create(path)?;
        let mut header: Vec<u8> = Vec::with_capacity(54);
        header.extend_from_slice(b"BM");
        header.extend_from_slice(&(54 + pixel_bytes as u32).to_le_bytes());
        header.extend_from_slice(&0u32.to_le_bytes());
        header.extend_from_slice(&54u32.to_le_bytes());
        header.extend_from_slice(&40u32.to_le_bytes());
        header.extend_from_slice(&pw.to_le_bytes());
        header.extend_from_slice(&ph.to_le_bytes());
        header.extend_from_slice(&1u16.to_le_bytes());
        header.extend_from_slice(&32u16.to_le_bytes());
        header.extend_from_slice(&0u32.to_le_bytes());
        header.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
        header.extend_from_slice(&2835i32.to_le_bytes());
        header.extend_from_slice(&2835i32.to_le_bytes());
        header.extend_from_slice(&0u32.to_le_bytes());
        header.extend_from_slice(&0u32.to_le_bytes());
        file.write_all(&header)?;
        file.write_all(pixels)?;
        file.flush()?;

        SelectObject(mem, old);
        let _ = DeleteObject(dib);
        let _ = DeleteDC(mem);
        let _ = ReleaseDC(HWND::default(), screen);
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let shot = args
        .windows(2)
        .find(|w| w[0] == "--screenshot")
        .map(|w| w[1].clone());
    let shot_tab = args
        .windows(2)
        .find(|w| w[0] == "--tab")
        .and_then(|w| w[1].parse::<usize>().ok());
    let headless = shot.is_some();

    if let Some(path) = &shot {
        let panic_path = format!("{}.panic.txt", path);
        std::panic::set_hook(Box::new(move |info| {
            let _ = std::fs::write(&panic_path, format!("{}", info));
        }));
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // The embedded manifest requests elevation (MSVC builds); this is a safety
    // net for GNU builds and for launchers that ignore the manifest.
    if !headless {
        elevation::ElevationManager::enforce_administrator();
    }

    let instance = unsafe { GetModuleHandleW(None)? };
    let class_name = w!("TothBoostNativeWindow");
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW)? };

    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wndproc),
        hInstance: HINSTANCE(instance.0),
        hCursor: cursor,
        hbrBackground: HBRUSH::default(),
        lpszClassName: class_name,
        ..Default::default()
    };

    if unsafe { RegisterClassW(&wc) } == 0 {
        return Err(Error::from_win32());
    }

    let dpi = unsafe { GetDpiForSystem() }.max(96);
    let width = 1340 * dpi as i32 / 96;
    let height = 840 * dpi as i32 / 96;

    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("TothBoost - Windows Performance Optimizer"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            width,
            height,
            HWND::default(),
            HMENU::default(),
            HINSTANCE(instance.0),
            None,
        )?
    };

    // Native dark title bar on Windows 10 1809+ and Windows 11.
    unsafe {
        let enabled: BOOL = BOOL(1);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &enabled as *const _ as *const c_void,
            std::mem::size_of::<BOOL>() as u32,
        );
    }

    let app_box = Box::new(ui::App::new(hwnd, !headless));
    let app_raw = Box::into_raw(app_box);
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, app_raw as isize);
    }
    let app = unsafe { &mut *app_raw };

    if headless {
        app.set_headless(true);
        app.load_async();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(60) {
            app.poll_jobs();
            if app.has_data() && app.busy_count() == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if let Some(index) = shot_tab {
            if let Some(tab) = ui::Tab::ALL.get(index) {
                app.set_tab(*tab);
            }
        }
        let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
        if let Some(path) = shot {
            save_screenshot(app, &path, 1340, 840, dpi)?;
        }
        unsafe {
            let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        }
        drop(unsafe { Box::from_raw(app_raw) });
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return Ok(());
    }

    unsafe {
        let _ = SetTimer(hwnd, ui::TIMER_PROCESSES, 2000, None);
        let _ = SetTimer(hwnd, ui::TIMER_JOBS, 100, None);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
    }

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, HWND::default(), 0, 0) }.0 > 0 {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
