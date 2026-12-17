//! Native Intel & AMD CPU temperature reader using the signed PawnIO driver:
//! - AMD Ryzen (Family 17h / 19h / 1Ah — Zen 1..5) via `AMDFamily17.bin` (`ioctl_read_smn`)
//! - Intel Core / Core Ultra via `IntelMSR.bin` (`ioctl_read_msr`, `MSR_TEMPERATURE_TARGET` + `IA32_PACKAGE_THERM_STATUS`)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CpuVendor {
    Amd,
    Intel,
    Unknown,
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub fn detect_cpu_vendor() -> CpuVendor {
    #[cfg(target_arch = "x86_64")]
    let cpuid = std::arch::x86_64::__cpuid(0);
    #[cfg(target_arch = "x86")]
    let cpuid = std::arch::x86::__cpuid(0);

    let mut vendor = [0u8; 12];
    vendor[0..4].copy_from_slice(&cpuid.ebx.to_le_bytes());
    vendor[4..8].copy_from_slice(&cpuid.edx.to_le_bytes());
    vendor[8..12].copy_from_slice(&cpuid.ecx.to_le_bytes());

    match &vendor {
        b"AuthenticAMD" => CpuVendor::Amd,
        b"GenuineIntel" => CpuVendor::Intel,
        _ => CpuVendor::Unknown,
    }
}

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
pub fn detect_cpu_vendor() -> CpuVendor {
    CpuVendor::Unknown
}

#[cfg(windows)]
mod imp {
    use super::{detect_cpu_vendor, CpuVendor};
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::ptr;

    use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

    // AMD SMN register for Tctl/Tdie
    const THM_TCON_CUR_TMP: u64 = 0x0005_9800;
    const RANGE_SEL_BIT: u32 = 1 << 19;

    // Intel MSRs for Package / Core digital thermal sensor
    const MSR_TEMPERATURE_TARGET: u64 = 0x01A2;
    const IA32_PACKAGE_THERM_STATUS: u64 = 0x01B1;
    const IA32_THERM_STATUS: u64 = 0x019C;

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

    enum Mode {
        AmdSmn,
        IntelMsr { tj_max: f32 },
    }

    pub struct PawnIoCpuTemp {
        lib: HMODULE,
        handle: *mut c_void,
        execute: FnPawnioExecute,
        close: FnPawnioClose,
        mode: Mode,
    }

    // SAFETY: PawnIO handle is owned exclusively by the single sensor collector thread.
    unsafe impl Send for PawnIoCpuTemp {}

    fn find_module_file(filename: &str) -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let dir = exe.parent()?;
        let candidates = [
            dir.join(filename),
            dir.join("cooler-lcd-runtime").join("pawnio").join(filename),
            PathBuf::from(r"C:\Program Files\PawnIO\modules").join(filename),
        ];
        candidates.into_iter().find(|p| p.is_file())
    }

    impl PawnIoCpuTemp {
        /// Attempts to open `PawnIOLib.dll` and load the matching signed CPU module
        /// (`AMDFamily17.bin` on AMD, `IntelMSR.bin` on Intel).
        pub fn try_open() -> Option<Self> {
            let vendor = detect_cpu_vendor();
            let module_name = match vendor {
                CpuVendor::Amd => "AMDFamily17.bin",
                CpuVendor::Intel => "IntelMSR.bin",
                CpuVendor::Unknown => return None,
            };
            let module_path = find_module_file(module_name)?;
            let module = std::fs::read(module_path).ok()?;

            // Only use the installed PawnIO DLL, never a copy from a working directory or PATH.
            let library = std::ffi::CString::new(r"C:\Program Files\PawnIO\PawnIOLib.dll").ok()?;
            // SAFETY: Load the installed library and call its documented C ABI.
            unsafe {
                let lib = LoadLibraryA(library.as_ptr().cast());
                if lib.is_null() {
                    return None;
                }
                let open: FnPawnioOpen = match GetProcAddress(lib, c"pawnio_open".as_ptr().cast()) {
                    Some(f) => {
                        std::mem::transmute::<unsafe extern "system" fn() -> isize, FnPawnioOpen>(f)
                    }
                    None => {
                        FreeLibrary(lib);
                        return None;
                    }
                };
                let load: FnPawnioLoad = match GetProcAddress(lib, c"pawnio_load".as_ptr().cast()) {
                    Some(f) => {
                        std::mem::transmute::<unsafe extern "system" fn() -> isize, FnPawnioLoad>(f)
                    }
                    None => {
                        FreeLibrary(lib);
                        return None;
                    }
                };
                let execute: FnPawnioExecute =
                    match GetProcAddress(lib, c"pawnio_execute".as_ptr().cast()) {
                        Some(f) => std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnPawnioExecute,
                        >(f),
                        None => {
                            FreeLibrary(lib);
                            return None;
                        }
                    };
                let close: FnPawnioClose =
                    match GetProcAddress(lib, c"pawnio_close".as_ptr().cast()) {
                        Some(f) => std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnPawnioClose,
                        >(f),
                        None => {
                            FreeLibrary(lib);
                            return None;
                        }
                    };

                let mut handle: *mut c_void = ptr::null_mut();
                let hr_open = open(&mut handle);
                if hr_open < 0 || handle.is_null() {
                    tracing::info!(
                        "PawnIO open failed (HRESULT 0x{hr_open:08X} — run as admin for direct CPU temp)"
                    );
                    FreeLibrary(lib);
                    return None;
                }

                let hr_load = load(handle, module.as_ptr(), module.len());
                if hr_load < 0 {
                    tracing::warn!("PawnIO {module_name} load failed (HRESULT 0x{hr_load:08X})");
                    close(handle);
                    FreeLibrary(lib);
                    return None;
                }

                let mode = match vendor {
                    CpuVendor::Amd => {
                        tracing::info!("PawnIO AMDFamily17 SMU sensor initialized");
                        Mode::AmdSmn
                    }
                    CpuVendor::Intel => {
                        let tj_max = Self::read_msr_raw(handle, execute, MSR_TEMPERATURE_TARGET)
                            .map(|val| ((val >> 16) & 0xFF) as f32)
                            .filter(|&t| (60.0..=125.0).contains(&t))
                            .unwrap_or(100.0);
                        tracing::info!(
                            "PawnIO IntelMSR sensor initialized (TjMax = {tj_max:.0}°C)"
                        );
                        Mode::IntelMsr { tj_max }
                    }
                    CpuVendor::Unknown => unreachable!(),
                };

                Some(Self {
                    lib,
                    handle,
                    execute,
                    close,
                    mode,
                })
            }
        }

        pub fn label(&self) -> &'static str {
            match self.mode {
                Mode::AmdSmn => "PawnIO AMDFamily17",
                Mode::IntelMsr { .. } => "PawnIO IntelMSR",
            }
        }

        unsafe fn read_msr_raw(
            handle: *mut c_void,
            execute: FnPawnioExecute,
            msr: u64,
        ) -> Option<u64> {
            let input = [msr];
            let mut output = [0u64; 2];
            let mut returned: usize = 0;
            let hr = (execute)(
                handle,
                c"ioctl_read_msr".as_ptr().cast(),
                input.as_ptr(),
                input.len(),
                output.as_mut_ptr(),
                output.len(),
                &mut returned,
            );
            if hr < 0 || returned == 0 {
                return None;
            }
            if returned >= 2 {
                // Some PawnIO IntelMSR builds return [eax, edx]
                Some((output[0] & 0xFFFF_FFFF) | ((output[1] & 0xFFFF_FFFF) << 32))
            } else {
                Some(output[0])
            }
        }

        /// Reads CPU temperature in °C (AMD Tctl/Tdie or Intel Package/Core DTS).
        pub fn read_temp_c(&self) -> Option<f32> {
            match self.mode {
                Mode::AmdSmn => {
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
                Mode::IntelMsr { tj_max } => unsafe {
                    // Prefer IA32_PACKAGE_THERM_STATUS (0x1B1); fallback to IA32_THERM_STATUS (0x19C).
                    let val =
                        Self::read_msr_raw(self.handle, self.execute, IA32_PACKAGE_THERM_STATUS)
                            .or_else(|| {
                                Self::read_msr_raw(self.handle, self.execute, IA32_THERM_STATUS)
                            })?;
                    let readout = ((val >> 16) & 0x7F) as f32;
                    let temp = tj_max - readout;
                    if temp > 1.0 && temp < 130.0 {
                        Some(temp)
                    } else {
                        None
                    }
                },
            }
        }
    }

    impl Drop for PawnIoCpuTemp {
        fn drop(&mut self) {
            // SAFETY: Closing a valid PawnIO handle once on drop.
            unsafe {
                (self.close)(self.handle);
                FreeLibrary(self.lib);
            }
        }
    }
}

#[cfg(windows)]
pub use imp::PawnIoCpuTemp;

#[cfg(not(windows))]
pub struct PawnIoCpuTemp;

#[cfg(not(windows))]
impl PawnIoCpuTemp {
    pub fn try_open() -> Option<Self> {
        None
    }
    pub fn label(&self) -> &'static str {
        "None"
    }
    pub fn read_temp_c(&self) -> Option<f32> {
        None
    }
}
