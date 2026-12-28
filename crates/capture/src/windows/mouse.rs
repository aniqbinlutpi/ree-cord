//! Global mouse logging with a low-level hook on its own thread.

use std::cell::RefCell;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use anyhow::{Context, Result, anyhow};
use ree_cord_core::project::EventKind;
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetCursorPos, GetMessageW, HC_ACTION, MSG, MSLLHOOKSTRUCT, PostThreadMessageW,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP,
};

use super::clock;

#[derive(Clone, Copy)]
pub struct RawEvent {
    pub time: i64,
    pub kind: EventKind,
    pub x: i32,
    pub y: i32,
}

thread_local! {
    // The hook runs on the thread that installed it, so no lock is needed.
    static LOG: RefCell<Vec<RawEvent>> = const { RefCell::new(Vec::new()) };
}

fn push(kind: EventKind, point: POINT) {
    let event = RawEvent { time: clock::now(), kind, x: point.x, y: point.y };
    LOG.with_borrow_mut(|log| log.push(event));
}

pub struct MouseLog {
    thread_id: u32,
    thread: JoinHandle<Vec<RawEvent>>,
}

impl MouseLog {
    pub fn start() -> Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let thread = thread::spawn(move || {
            let hook = match unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0) } {
                Ok(hook) => hook,
                Err(error) => {
                    let _ = sender.send(Err(error));
                    return Vec::new();
                }
            };
            let mut point = POINT::default();
            if unsafe { GetCursorPos(&mut point) }.is_ok() {
                push(EventKind::Move, point);
            }
            let _ = sender.send(Ok(unsafe { GetCurrentThreadId() }));

            // Windows calls the hook while this thread waits for messages.
            let mut message = MSG::default();
            while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {}
            let _ = unsafe { UnhookWindowsHookEx(hook) };
            LOG.take()
        });
        let thread_id = receiver
            .recv()
            .context("mouse thread ended early")?
            .context("installing the mouse hook")?;
        Ok(Self { thread_id, thread })
    }

    pub fn stop(self) -> Result<Vec<RawEvent>> {
        unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) }
            .context("stopping the mouse thread")?;
        self.thread.join().map_err(|_| anyhow!("the mouse thread crashed"))
    }
}

unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let kind = match wparam.0 as u32 {
            WM_MOUSEMOVE => Some(EventKind::Move),
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => Some(EventKind::Down),
            WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => Some(EventKind::Up),
            _ => None,
        };
        if let Some(kind) = kind {
            // For HC_ACTION, Windows guarantees that lparam points to this struct.
            push(kind, unsafe { (*(lparam.0 as *const MSLLHOOKSTRUCT)).pt });
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
