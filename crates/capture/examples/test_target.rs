//! Full-screen window for testing recordings. It clicks its own buttons.
//!
//! `test_target <seconds> [demo]`: Esc closes it early.
//!
//! The strip at the top holds 24 squares showing milliseconds in binary
//! (first square = highest bit, white = 1), then one square that flips colour
//! on every click. `check_sync.py` reads them back from the video. The time of
//! each click, in the same milliseconds, is printed.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    target::run()
}

#[cfg(windows)]
mod target {
    use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::Relaxed};
    use std::thread;
    use std::time::{Duration, Instant};

    use anyhow::Result;
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::DwmFlush;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    static CLICKS: AtomicU32 = AtomicU32::new(0);
    /// Button that was clicked last.
    static ACTIVE: AtomicIsize = AtomicIsize::new(-1);

    const COLUMNS: i32 = 5;
    const ROWS: i32 = 4;

    fn button(index: i32, (width, height): (i32, i32)) -> RECT {
        let (w, h) = (width / COLUMNS, (height - 60) / ROWS);
        let (x, y) = (index % COLUMNS * w, 60 + index / COLUMNS * h);
        RECT { left: x + 30, top: y + 30, right: x + w - 30, bottom: y + h - 30 }
    }

    fn center(r: RECT) -> (i32, i32) {
        ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
    }

    unsafe extern "system" fn proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match message {
            WM_LBUTTONDOWN => {
                let size =
                    unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
                let (x, y) = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
                for i in 0..COLUMNS * ROWS {
                    let r = button(i, size);
                    if (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y) {
                        ACTIVE.store(i as isize, Relaxed);
                    }
                }
                CLICKS.fetch_add(1, Relaxed);
            }
            WM_KEYDOWN if w.0 as u16 == VK_ESCAPE.0 => unsafe { PostQuitMessage(0) },
            WM_DESTROY => unsafe { PostQuitMessage(0) },
            _ => return unsafe { DefWindowProcW(hwnd, message, w, l) },
        }
        LRESULT(0)
    }

    pub fn run() -> Result<()> {
        ree_cord_capture::enable_dpi_awareness();
        let seconds: f64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(5.0);
        let demo = std::env::args().nth(2).is_some_and(|mode| mode == "demo");
        unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let class = w!("ree-cord-test");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance,
                lpszClassName: class,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            });
            let size = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let style = WS_POPUP | WS_VISIBLE;
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST,
                class,
                w!("ree-cord test"),
                style,
                0,
                0,
                size.0,
                size.1,
                None,
                None,
                Some(instance),
                None,
            )?;
            let _ = SetForegroundWindow(hwnd);

            let started = Instant::now();
            let address = hwnd.0 as isize;
            thread::spawn(move || click_script(address, size, demo, started));

            let screen = GetDC(Some(hwnd));
            let memory = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, size.0, size.1);
            SelectObject(memory, bitmap.into());
            let mut message = MSG::default();
            let (mut last, mut frames, mut skipped) = (Instant::now(), 0, 0);
            while started.elapsed().as_secs_f64() < seconds {
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    if message.message == WM_QUIT {
                        return Ok(());
                    }
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                draw(memory, size, started.elapsed().as_millis() as u32);
                BitBlt(screen, 0, 0, size.0, size.1, Some(memory), 0, 0, SRCCOPY)?;
                DwmFlush()?;
                frames += 1;
                skipped += u32::from(last.elapsed().as_millis() >= 20);
                last = Instant::now();
            }
            eprintln!("test window: drew {frames} frames, was late {skipped} times");
        }
        Ok(())
    }

    unsafe fn fill(dc: HDC, rect: RECT, color: u32) {
        unsafe {
            SetDCBrushColor(dc, COLORREF(color));
            FillRect(dc, &rect, HBRUSH(GetStockObject(DC_BRUSH).0));
        }
    }

    unsafe fn draw(dc: HDC, size: (i32, i32), milliseconds: u32) {
        unsafe {
            fill(dc, RECT { left: 0, top: 0, right: size.0, bottom: size.1 }, 0xF5F2F0);
            for bit in 0..24 {
                let on = milliseconds >> (23 - bit) & 1 == 1;
                let left = bit * 40;
                let rect = RECT { left, top: 0, right: left + 40, bottom: 40 };
                fill(dc, rect, if on { 0xFFFFFF } else { 0 });
            }
            let odd = CLICKS.load(Relaxed) % 2 == 1;
            let rect = RECT { left: 960, top: 0, right: 1000, bottom: 40 };
            fill(dc, rect, if odd { 0xFFFFFF } else { 0 });

            SetBkMode(dc, TRANSPARENT);
            for i in 0..COLUMNS * ROWS {
                let mut rect = button(i, size);
                let active = ACTIVE.load(Relaxed) == i as isize;
                fill(dc, rect, if active { 0x3C78F0 } else { 0xFFFFFF });
                let (x, y) = center(rect);
                // The scripted clicks land exactly on this cross.
                fill(dc, RECT { left: x - 20, top: y, right: x + 21, bottom: y + 1 }, 0x0000FF);
                fill(dc, RECT { left: x, top: y - 20, right: x + 1, bottom: y + 21 }, 0x0000FF);
                let mut text: Vec<u16> = format!("Button {}", i + 1).encode_utf16().collect();
                rect.top += 12;
                DrawTextW(dc, &mut text, &mut rect, DT_CENTER | DT_TOP | DT_SINGLELINE);
            }
        }
    }

    fn send(mouse: MOUSEINPUT) {
        let input = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: mouse } };
        unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
    }

    /// Moves like a real mouse. `SetCursorPos` would not reach mouse hooks.
    fn move_to((x, y): (i32, i32), (width, height): (i32, i32)) {
        let scale = |v: i32, size: i32| (v * 65536 + size / 2) / size;
        send(MOUSEINPUT {
            dx: scale(x, width),
            dy: scale(y, height),
            dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE,
            ..Default::default()
        });
    }

    fn click_script(window: isize, size: (i32, i32), demo: bool, epoch: Instant) {
        // Seconds before each click, and the button to click.
        let script: &[(f64, i32)] = if demo {
            &[(2.5, 6), (0.7, 7), (1.2, 12), (4.0, 19), (1.5, 0), (4.0, 14), (0.3, 14), (4.0, 2)]
        } else {
            &[(1.0, 6), (1.0, 13), (1.0, 8), (1.0, 11)]
        };
        for step in 0.. {
            if demo && step >= script.len() {
                return;
            }
            let (wait, index) = script[step % script.len()];
            let to = center(button(index, size));
            let mut from = POINT::default();
            let _ = unsafe { GetCursorPos(&mut from) };
            let travel = (wait * 0.6).min(0.6);
            thread::sleep(Duration::from_secs_f64(wait - travel - 0.1));
            let started = Instant::now();
            loop {
                let s = (started.elapsed().as_secs_f64() / travel).min(1.0);
                let eased = s * s * (3.0 - 2.0 * s);
                let at = |a: i32, b: i32| a + (f64::from(b - a) * eased).round() as i32;
                move_to((at(from.x, to.0), at(from.y, to.1)), size);
                if s >= 1.0 {
                    break;
                }
                thread::sleep(Duration::from_millis(4));
            }
            // Scaling to 65536 steps can land one pixel off.
            let _ = unsafe { SetCursorPos(to.0, to.1) };
            thread::sleep(Duration::from_millis(100));

            // Never click anything except this test window.
            let under = unsafe { WindowFromPoint(POINT { x: to.0, y: to.1 }) };
            let mut now = POINT::default();
            let _ = unsafe { GetCursorPos(&mut now) };
            if under.0 as isize != window || (now.x, now.y) != to {
                eprintln!("skipped a click: the pointer or window was moved");
                continue;
            }
            println!("{:.3}", epoch.elapsed().as_secs_f64() * 1000.0);
            send(MOUSEINPUT { dwFlags: MOUSEEVENTF_LEFTDOWN, ..Default::default() });
            thread::sleep(Duration::from_millis(60));
            send(MOUSEINPUT { dwFlags: MOUSEEVENTF_LEFTUP, ..Default::default() });
        }
    }
}
