//! Native AMD Ryzen (Family 17h / 19h / 1Ah — Zen 1..5 including Ryzen 7 9800X3D)
//! CPU temperature reader using the signed PawnIO `AMDFamily17.bin` module.

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::ptr;

    use windows_sys::Win32::Foundation::HMODULE;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

    const THM_TCON_CUR_TMP: u64 = 0x0005_9800;
    const RANGE_SEL_BIT: u32 = 1 << 19;

    type FnPawnioOpen = unsafe extern "system" fn(*mut *mut c_void) -> i32;
    type FnPawnioLoad = unsafe extern "system" fn(*mut c_void, *const u8, usize) -> i32;
    type FnPawnioExecute = unsafe extern "system" fn(
        *mut c_void,
        *const u8,
        *const u64,
        usize,
        *mut u64,
        usize,
        *mut usize,
    ) -> i32;
    type FnPawnioClose = unsafe extern "system" fn(*mut c_void) -> i32;

    pub struct PawnIoAmdTemp {
        _lib: HMODULE,
        handle: *mut c_void,
        execute: FnPawnioExecute,
        close: FnPawnioClose,
    }

    // SAFETY: PawnIO handle is owned exclusively by the single sensor collector thread.
    unsafe impl Send for PawnIoAmdTemp {}

    impl PawnIoAmdTemp {
        /// Attempts to open `PawnIOLib.dll` and load the signed `AMDFamily17.bin` module.
        /// Returns `None` if PawnIO is not installed or if the process lacks Administrator rights.
        pub fn try_open() -> Option<Self> {
            let module_path = std::env::current_exe()
                .ok()?
                .with_file_name("AMDFamily17.bin");
            let module = std::fs::read(module_path).ok()?;
            // Only use the installed DLL, never a copy from a working directory or PATH.
            let library = std::ffi::CString::new(r"C:\Program Files\PawnIO\PawnIOLib.dll").ok()?;
            // SAFETY: Load the installed library and call its documented C ABI.
            unsafe {
                let lib = LoadLibraryA(library.as_ptr().cast());
                if lib.is_null() {
                    return None;
                }
                let open: FnPawnioOpen =
                    std::mem::transmute(GetProcAddress(lib, c"pawnio_open".as_ptr().cast())?);
                let load: FnPawnioLoad =
                    std::mem::transmute(GetProcAddress(lib, c"pawnio_load".as_ptr().cast())?);
                let execute: FnPawnioExecute =
                    std::mem::transmute(GetProcAddress(lib, c"pawnio_execute".as_ptr().cast())?);
                let close: FnPawnioClose =
                    std::mem::transmute(GetProcAddress(lib, c"pawnio_close".as_ptr().cast())?);

                let mut handle: *mut c_void = ptr::null_mut();
                let hr_open = open(&mut handle);
                if hr_open < 0 || handle.is_null() {
                    tracing::info!("PawnIO open failed (HRESULT 0x{hr_open:08X} — run as admin for direct CPU temp)");
                    return None;
                }

                let hr_load = load(handle, module.as_ptr(), module.len());
                if hr_load < 0 {
                    tracing::warn!("PawnIO AMDFamily17.bin load failed (HRESULT 0x{hr_load:08X})");
                    close(handle);
                    return None;
                }

                tracing::info!("PawnIO AMDFamily17 SMU sensor initialized");
                Some(Self {
                    _lib: lib,
                    handle,
                    execute,
                    close,
                })
            }
        }

        /// Reads AMD Ryzen Tctl/Tdie temperature in °C from SMN register `0x00059800`.
        pub fn read_temp_c(&self) -> Option<f32> {
            let input = [THM_TCON_CUR_TMP];
            let mut output = [0u64; 1];
            let mut returned: usize = 0;

            // SAFETY: Valid handle, valid null-terminated function name, valid stack buffers.
            let hr = unsafe {
                (self.execute)(
                    self.handle,
                    c"ioctl_read_smn".as_ptr().cast(),
                    input.as_ptr(),
                    input.len(),
                    output.as_mut_ptr(),
                    output.len(),
                    &mut returned,
                )
            };

            if hr < 0 || returned == 0 {
                return None;
            }

            let raw = output[0] as u32;
            let mut temp = ((raw >> 21) & 0x7FF) as f32 * 0.125;
            if (raw & RANGE_SEL_BIT) != 0 {
                temp -= 49.0;
            }
            if temp > 1.0 && temp < 130.0 {
                Some(temp)
            } else {
                None
            }
        }
    }

    impl Drop for PawnIoAmdTemp {
        fn drop(&mut self) {
            // SAFETY: Closing a valid PawnIO handle once on drop.
            unsafe {
                (self.close)(self.handle);
            }
        }
    }
}

#[cfg(windows)]
pub use imp::PawnIoAmdTemp;

#[cfg(not(windows))]
pub struct PawnIoAmdTemp;

#[cfg(not(windows))]
impl PawnIoAmdTemp {
    pub fn try_open() -> Option<Self> {
        None
    }
    pub fn read_temp_c(&self) -> Option<f32> {
        None
    }
}
