//! Paints a window shown before its first frame with its background. Nothing else paints its
//! surface then (the class has no brush, a custom frame swallows `WM_ERASEBKGND`), so DWM would
//! show it white, including areas a resize exposes. A subclass, installed only while the window
//! is bare, fills erases and paints with the colour; `WM_PAINT` still reaches winit so frames keep
//! being asked for. The first frame removes it, and from then on frames cover the window.

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect, GetDC, GetUpdateRect, HDC, ReleaseDC};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, WM_ERASEBKGND, WM_NCDESTROY, WM_PAINT};

const SUBCLASS: usize = 0x5255_4e42;

/// Paints the whole window with `rgb` and keeps painting what it exposes with it until `stop`.
pub(super) fn paint(window: &winit::window::Window, rgb: [u8; 3]) {
    let Some(hwnd) = super::super::hwnd(window) else { return };
    let color = colorref(rgb);
    let mut data = 0usize;
    // SAFETY: a window this thread owns. `data` is the `Box<u32>` this module installed with the
    // subclass, alive until the subclass is removed.
    unsafe {
        if GetWindowSubclass(hwnd, Some(subclass), SUBCLASS, &mut data) != 0 {
            *(data as *mut u32) = color;
        } else {
            let boxed = Box::into_raw(Box::new(color));
            if SetWindowSubclass(hwnd, Some(subclass), SUBCLASS, boxed as usize) == 0 {
                drop(Box::from_raw(boxed));
            }
        }
        let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if GetClientRect(hwnd, &mut rect) == 0 { return; }
        let dc = GetDC(hwnd);
        if dc.is_null() { return; }
        fill(dc, &rect, color);
        ReleaseDC(hwnd, dc);
    }
}

/// Stops painting the background: the window's frames cover it from now on.
pub(super) fn stop(window: &winit::window::Window) {
    let Some(hwnd) = super::super::hwnd(window) else { return };
    // SAFETY: a window this thread owns; the subclass's `Box<u32>` is freed once it is removed.
    unsafe { remove(hwnd) }
}

/// The `COLORREF` (0x00BBGGRR) for 8-bit sRGB `rgb`.
pub(super) fn colorref([r, g, b]: [u8; 3]) -> u32 {
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)
}

unsafe fn remove(hwnd: HWND) {
    let mut data = 0usize;
    // SAFETY: the caller owns `hwnd`'s thread; `data` is this module's `Box<u32>`, freed only
    // after the subclass that reads it is gone.
    unsafe {
        if GetWindowSubclass(hwnd, Some(subclass), SUBCLASS, &mut data) == 0 { return; }
        if RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS) != 0 {
            drop(Box::from_raw(data as *mut u32));
        }
    }
}

unsafe fn fill(dc: HDC, rect: &RECT, color: u32) {
    // SAFETY: `dc` is a live DC of a window this thread owns; the brush is deleted here.
    unsafe {
        let brush = CreateSolidBrush(color);
        if brush.is_null() { return; }
        FillRect(dc, rect, brush);
        DeleteObject(brush);
    }
}

unsafe extern "system" fn subclass(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, data: usize) -> LRESULT {
    // SAFETY: `data` is this module's live `Box<u32>` while the subclass is installed; the DCs
    // are the window's own, released before returning.
    unsafe {
        let color = *(data as *const u32);
        match message {
            WM_ERASEBKGND => {
                let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                if GetClientRect(hwnd, &mut rect) != 0 { fill(wparam as HDC, &rect, color); }
                return 1;
            }
            WM_PAINT => {
                let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                if GetUpdateRect(hwnd, &mut rect, 0) != 0 {
                    let dc = GetDC(hwnd);
                    if !dc.is_null() {
                        fill(dc, &rect, color);
                        ReleaseDC(hwnd, dc);
                    }
                }
            }
            WM_NCDESTROY => {
                let out = DefSubclassProc(hwnd, message, wparam, lparam);
                remove(hwnd);
                return out;
            }
            _ => {}
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}
