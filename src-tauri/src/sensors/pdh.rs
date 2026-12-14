//! Native Windows PDH readers matching Windows 11 Task Manager:
//! - CPU load: `\Processor(_Total)\% Processor Time`
//! - GPU load: `\GPU Engine(*)\Utilization Percentage` (max summed engine per GPU LUID)

#[cfg(windows)]
mod imp {
    use std::collections::HashMap;
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExA, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };

    const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
    const PDH_CSTATUS_VALID_DATA: u32 = 0;
    const PDH_CSTATUS_NEW_DATA: u32 = 1;
    const PDH_MORE_DATA: i32 = 0x8000_07D2_u32 as i32;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct PdhFmtCounterValue {
        status: u32,
        _pad: u32,
        double_value: f64,
    }

    #[repr(C)]
    struct PdhFmtCounterValueItemW {
        sz_name: *const u16,
        fmt_value: PdhFmtCounterValue,
    }

    type FnOpenQueryW = unsafe extern "system" fn(*const u16, usize, *mut *mut c_void) -> i32;
    type FnAddEnglishCounterW =
        unsafe extern "system" fn(*mut c_void, *const u16, usize, *mut *mut c_void) -> i32;
    type FnCollectQueryData = unsafe extern "system" fn(*mut c_void) -> i32;
    type FnGetFormattedCounterValue =
        unsafe extern "system" fn(*mut c_void, u32, *mut u32, *mut PdhFmtCounterValue) -> i32;
    type FnGetFormattedCounterArrayW = unsafe extern "system" fn(
        *mut c_void,
        u32,
        *mut u32,
        *mut u32,
        *mut PdhFmtCounterValueItemW,
    ) -> i32;
    type FnCloseQuery = unsafe extern "system" fn(*mut c_void) -> i32;

    struct PdhLibrary(HMODULE);

    impl Drop for PdhLibrary {
        fn drop(&mut self) {
            unsafe {
                FreeLibrary(self.0);
            }
        }
    }

    pub struct TaskManagerCounters {
        _lib: PdhLibrary,
        query: *mut c_void,
        cpu_counter: *mut c_void,
        gpu_counter: Option<*mut c_void>,
        collect: FnCollectQueryData,
        get_value: FnGetFormattedCounterValue,
        get_array: Option<FnGetFormattedCounterArrayW>,
        close: FnCloseQuery,
    }

    // SAFETY: Owned exclusively by the single sensor collector thread.
    unsafe impl Send for TaskManagerCounters {}

    impl TaskManagerCounters {
        pub fn try_open() -> Option<Self> {
            // SAFETY: Loading Windows system `pdh.dll` and calling documented Win32 PDH C APIs.
            unsafe {
                let lib = LoadLibraryExA(
                    c"pdh.dll".as_ptr().cast(),
                    ptr::null_mut(),
                    LOAD_LIBRARY_SEARCH_SYSTEM32,
                );
                if lib.is_null() {
                    return None;
                }
                let library = PdhLibrary(lib);
                let open: FnOpenQueryW =
                    std::mem::transmute(GetProcAddress(lib, c"PdhOpenQueryW".as_ptr().cast())?);
                let add_counter: FnAddEnglishCounterW = std::mem::transmute(GetProcAddress(
                    lib,
                    c"PdhAddEnglishCounterW".as_ptr().cast(),
                )?);
                let collect: FnCollectQueryData = std::mem::transmute(GetProcAddress(
                    lib,
                    c"PdhCollectQueryData".as_ptr().cast(),
                )?);
                let get_value: FnGetFormattedCounterValue = std::mem::transmute(GetProcAddress(
                    lib,
                    c"PdhGetFormattedCounterValue".as_ptr().cast(),
                )?);
                let get_array: Option<FnGetFormattedCounterArrayW> =
                    GetProcAddress(lib, c"PdhGetFormattedCounterArrayW".as_ptr().cast())
                        .map(|f| std::mem::transmute(f));
                let close: FnCloseQuery =
                    std::mem::transmute(GetProcAddress(lib, c"PdhCloseQuery".as_ptr().cast())?);

                let mut query: *mut c_void = ptr::null_mut();
                if open(ptr::null(), 0, &mut query) != 0 || query.is_null() {
                    return None;
                }

                let cpu_path: Vec<u16> = OsStr::new(r"\Processor(_Total)\% Processor Time")
                    .encode_wide()
                    .chain(Some(0))
                    .collect();
                let mut cpu_counter: *mut c_void = ptr::null_mut();
                if add_counter(query, cpu_path.as_ptr(), 0, &mut cpu_counter) != 0
                    || cpu_counter.is_null()
                {
                    close(query);
                    return None;
                }

                let gpu_path: Vec<u16> = OsStr::new(r"\GPU Engine(*)\Utilization Percentage")
                    .encode_wide()
                    .chain(Some(0))
                    .collect();
                let mut gpu_ptr: *mut c_void = ptr::null_mut();
                let gpu_counter = if add_counter(query, gpu_path.as_ptr(), 0, &mut gpu_ptr) == 0
                    && !gpu_ptr.is_null()
                {
                    Some(gpu_ptr)
                } else {
                    None
                };

                // Prime rate counters so the first real sample has a valid baseline.
                let _ = collect(query);

                Some(Self {
                    _lib: library,
                    query,
                    cpu_counter,
                    gpu_counter,
                    collect,
                    get_value,
                    get_array,
                    close,
                })
            }
        }

        /// Samples both CPU % and GPU % in a single PDH collection pass.
        pub fn sample(&self, include_gpu: bool) -> (Option<f32>, Option<f32>) {
            // SAFETY: Valid PDH query/counter handles and properly aligned buffers.
            unsafe {
                if (self.collect)(self.query) != 0 {
                    return (None, None);
                }

                let mut cpu_out = PdhFmtCounterValue {
                    status: 0,
                    _pad: 0,
                    double_value: 0.0,
                };
                let cpu_pct = if (self.get_value)(
                    self.cpu_counter,
                    PDH_FMT_DOUBLE,
                    ptr::null_mut(),
                    &mut cpu_out,
                ) == 0
                    && matches!(
                        cpu_out.status,
                        PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
                    )
                    && cpu_out.double_value.is_finite()
                {
                    Some((cpu_out.double_value as f32).clamp(0.0, 100.0))
                } else {
                    None
                };

                let gpu_pct = if include_gpu {
                    self.sample_gpu_array()
                } else {
                    None
                };

                (cpu_pct, gpu_pct)
            }
        }

        unsafe fn sample_gpu_array(&self) -> Option<f32> {
            let gpu_counter = self.gpu_counter?;
            let get_array = self.get_array?;

            let mut buf_size: u32 = 0;
            let mut item_count: u32 = 0;
            let status = get_array(
                gpu_counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                ptr::null_mut(),
            );
            if status != PDH_MORE_DATA
                || buf_size == 0
                || item_count == 0
                || buf_size > 16 * 1024 * 1024
            {
                return None;
            }

            // 8-byte aligned buffer large enough to hold the variable-length PDH array + strings.
            let mut raw = vec![0u64; (buf_size as usize).div_ceil(8)];
            let status = get_array(
                gpu_counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                raw.as_mut_ptr().cast(),
            );
            let capacity = raw.len() * size_of::<u64>();
            if status != 0
                || item_count == 0
                || item_count as usize > capacity / size_of::<PdhFmtCounterValueItemW>()
            {
                return None;
            }

            let items = std::slice::from_raw_parts(
                raw.as_ptr().cast::<PdhFmtCounterValueItemW>(),
                item_count as usize,
            );
            let mut engine_totals: HashMap<String, f64> = HashMap::new();
            for item in items {
                if !matches!(
                    item.fmt_value.status,
                    PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
                ) || !item.fmt_value.double_value.is_finite()
                    || item.sz_name.is_null()
                {
                    continue;
                }
                if let Some(name) = read_instance_name(&raw, item.sz_name) {
                    if let Some(engine) = parse_gpu_engine_key(&name) {
                        *engine_totals.entry(engine.into()).or_insert(0.0) +=
                            item.fmt_value.double_value.max(0.0);
                    }
                }
            }

            let max_util = engine_totals.values().copied().fold(0.0_f64, f64::max);
            Some((max_util as f32).clamp(0.0, 100.0))
        }
    }

    fn read_instance_name(buffer: &[u64], name: *const u16) -> Option<String> {
        let offset = (name as usize).checked_sub(buffer.as_ptr() as usize)?;
        let bytes = std::mem::size_of_val(buffer).checked_sub(offset)?;
        if offset % size_of::<u16>() != 0 || bytes < size_of::<u16>() {
            return None;
        }
        // The name returned by PDH points into this buffer. Limit the scan to that buffer.
        let units = unsafe {
            std::slice::from_raw_parts(buffer.as_ptr().cast::<u16>().add(offset / 2), bytes / 2)
        };
        let end = units.iter().take(512).position(|unit| *unit == 0)?;
        Some(String::from_utf16_lossy(&units[..end]))
    }

    fn parse_gpu_engine_key(instance: &str) -> Option<&str> {
        let (_, engine) = instance.split_once("luid_")?;
        engine.contains("_engtype_").then_some(engine)
    }

    impl Drop for TaskManagerCounters {
        fn drop(&mut self) {
            // SAFETY: Closing a valid PDH query handle once on drop.
            unsafe {
                (self.close)(self.query);
            }
        }
    }

    #[cfg(test)]
    #[test]
    fn reads_task_manager_cpu_and_gpu() {
        let counter = TaskManagerCounters::try_open().expect("pdh.dll counters should open");
        for _ in 0..2 {
            std::thread::sleep(std::time::Duration::from_millis(120));
            let (cpu, gpu) = counter.sample(true);
            let cpu = cpu.expect("should read CPU %");
            assert!((0.0..=100.0).contains(&cpu));
            if let Some(gpu) = gpu {
                assert!((0.0..=100.0).contains(&gpu));
            }
        }
    }
}

#[cfg(windows)]
pub use imp::TaskManagerCounters;

#[cfg(not(windows))]
pub struct TaskManagerCounters;

#[cfg(not(windows))]
impl TaskManagerCounters {
    pub fn try_open() -> Option<Self> {
        None
    }
    pub fn sample(&self, _include_gpu: bool) -> (Option<f32>, Option<f32>) {
        (None, None)
    }
}
