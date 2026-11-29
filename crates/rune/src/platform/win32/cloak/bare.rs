//! Paints a window shown before its first frame with its background. Nothing else paints its
//! surface then (the class has no brush, a custom frame swallows `WM_ERASEBKGND`), so DWM would
//! show it white, including areas a resize exposes. A subclass, installed only while the window
//! is bare, fills erases and paints with the colour; `WM_PAINT` still reaches winit so frames keep
//! being asked for. The first frame removes it, and from then on frames cover the window.
//!
//! The colour lives in this thread's table, not with the subclass: reading a subclass's data back
//! takes `GetWindowSubclass`, which comctl32 exports by name only from version 6, so an app
//! without a Common Controls 6 manifest wouldn't load.

use std::cell::RefCell;
use std::collections::HashMap;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect, GetDC, GetUpdateRect, HDC, ReleaseDC};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, WM_ERASEBKGND, WM_NCDESTROY, WM_PAINT};

const SUBCLASS: usize = 0x5255_4e42;

thread_local! {
    static BARE: RefCell<HashMap<usize, u32>> = RefCell::new(HashMap::new());
}

fn color_of(hwnd: HWND) -> Option<u32> {
    BARE.with_borrow(|bare| bare.get(&(hwnd as usize)).copied())
}

/// Paints the whole window with `rgb` and keeps painting what it exposes with it until `stop`.
pub(super) fn paint(window: &winit::window::Window, rgb: [u8; 3]) {
    let Some(hwnd) = super::super::hwnd(window) else { return };
    let color = colorref(rgb);
    super::super::probe(Some(window), format_args!("bare paint {rgb:?}"));
    let installed = BARE.with_borrow_mut(|bare| bare.insert(hwnd as usize, color).is_some());
    // SAFETY: a window this thread owns; the DC and brush are released before returning.
    unsafe {
        if !installed && SetWindowSubclass(hwnd, Some(subclass), SUBCLASS, 0) == 0 {
            BARE.with_borrow_mut(|bare| bare.remove(&(hwnd as usize)));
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
    super::super::probe(Some(window), format_args!("bare stop"));
    remove(hwnd);
}

/// The `COLORREF` (0x00BBGGRR) for 8-bit sRGB `rgb`.
pub(super) fn colorref([r, g, b]: [u8; 3]) -> u32 {
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)
}

fn remove(hwnd: HWND) {
    if BARE.with_borrow_mut(|bare| bare.remove(&(hwnd as usize))).is_some() {
        // SAFETY: the subclass this module installed on a window this thread owns.
        unsafe { RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS) };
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

unsafe extern "system" fn subclass(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize) -> LRESULT {
    // SAFETY: the window's own DCs, released before returning; DefSubclassProc on the message
    // this subclass received.
    unsafe {
        match (message, color_of(hwnd)) {
            (WM_ERASEBKGND, Some(color)) => {
                let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                if GetClientRect(hwnd, &mut rect) != 0 { fill(wparam as HDC, &rect, color); }
                return 1;
            }
            (WM_PAINT, Some(color)) => {
                let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                if GetUpdateRect(hwnd, &mut rect, 0) != 0 {
                    let dc = GetDC(hwnd);
                    if !dc.is_null() {
                        fill(dc, &rect, color);
                        ReleaseDC(hwnd, dc);
                    }
                }
            }
            (WM_NCDESTROY, _) => remove(hwnd),
            _ => {}
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}
