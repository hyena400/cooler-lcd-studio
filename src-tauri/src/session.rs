#[cfg(windows)]
mod windows_session {
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    use tokio::sync::Notify;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, PostQuitMessage,
        RegisterClassW, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, WM_ENDSESSION, WM_POWERBROADCAST,
        WM_QUERYENDSESSION, WNDCLASSW,
    };

    static ENDING: AtomicBool = AtomicBool::new(false);
    static SUSPENDED: AtomicBool = AtomicBool::new(false);
    static PAUSE_NOTIFICATION: Notify = Notify::const_new();

    pub fn is_ending() -> bool {
        ENDING.load(Ordering::Acquire)
    }

    pub fn io_paused() -> bool {
        is_ending() || SUSPENDED.load(Ordering::Acquire)
    }

    pub async fn wait_until_io_paused() {
        let notification = PAUSE_NOTIFICATION.notified();
        tokio::pin!(notification);
        notification.as_mut().enable();
        if !io_paused() {
            notification.await;
        }
    }

    pub fn watch(app: tauri::AppHandle, stopping: Arc<AtomicBool>) {
        std::thread::spawn(move || {
            // A hidden top-level window receives power and session events with the editor closed.
            unsafe {
                let class_name: Vec<u16> = "CoolerLCDStudioSession"
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                let instance = GetModuleHandleW(null());
                let mut class: WNDCLASSW = std::mem::zeroed();
                class.lpfnWndProc = Some(window_proc);
                class.hInstance = instance;
                class.lpszClassName = class_name.as_ptr();
                if RegisterClassW(&class) == 0
                    || CreateWindowExW(
                        0,
                        class_name.as_ptr(),
                        null(),
                        0,
                        0,
                        0,
                        0,
                        0,
                        null_mut(),
                        null_mut(),
                        instance,
                        null(),
                    )
                    .is_null()
                {
                    tracing::warn!(
                        "Could not watch Windows power and session events: {}",
                        std::io::Error::last_os_error()
                    );
                    return;
                }
                let mut message = std::mem::zeroed();
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                    DispatchMessageW(&message);
                }
            }
            if is_ending() {
                stopping.store(true, Ordering::Release);
                app.exit(0);
            }
        });
    }

    unsafe extern "system" fn window_proc(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            WM_QUERYENDSESSION => {
                ENDING.store(true, Ordering::Release);
                PAUSE_NOTIFICATION.notify_waiters();
                1
            }
            WM_ENDSESSION => {
                let confirmed = wparam != 0;
                ENDING.store(confirmed, Ordering::Release);
                if confirmed {
                    PAUSE_NOTIFICATION.notify_waiters();
                    unsafe { PostQuitMessage(0) };
                }
                0
            }
            WM_POWERBROADCAST if wparam == PBT_APMSUSPEND as WPARAM => {
                SUSPENDED.store(true, Ordering::Release);
                PAUSE_NOTIFICATION.notify_waiters();
                1
            }
            WM_POWERBROADCAST if wparam == PBT_APMRESUMEAUTOMATIC as WPARAM => {
                SUSPENDED.store(false, Ordering::Release);
                1
            }
            _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
        }
    }
}

#[cfg(windows)]
pub use windows_session::{io_paused, is_ending, wait_until_io_paused, watch};

#[cfg(not(windows))]
pub fn is_ending() -> bool {
    false
}

#[cfg(not(windows))]
pub fn io_paused() -> bool {
    false
}

#[cfg(not(windows))]
pub async fn wait_until_io_paused() {
    std::future::pending::<()>().await;
}
