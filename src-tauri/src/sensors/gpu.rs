//! Universal GPU telemetry reader for Windows:
//! - NVIDIA via native `nvml.dll` (zero child processes, zero TDR flicker)
//! - AMD Radeon via native `atiadlxx.dll` (ADL2 OverdriveN / Overdrive5 / PMLog)
//! - Intel Arc & iGPU via native `ControlLib.dll` (Intel GPU Control Library / IGCL)
//! - Universal fallback for GPU load via Windows Task Manager PDH counters

#[derive(Debug, Clone, Default)]
pub struct GpuSample {
    pub backend: &'static str,
    pub name: Option<String>,
    pub temp_c: Option<f32>,
    pub load_pct: Option<f32>,
    pub vram_pct: Option<f32>,
    pub power_w: Option<f32>,
}

#[cfg(windows)]
mod imp {
    use super::GpuSample;
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::ptr;

    use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

    // -------------------------------------------------------------------------
    // 1. NVIDIA NVML (`nvml.dll`)
    // -------------------------------------------------------------------------
    const NVML_SUCCESS: c_int = 0;
    const NVML_TEMPERATURE_GPU: u32 = 0;

    #[repr(C)]
    struct NvmlUtilization {
        gpu: u32,
        memory: u32,
    }

    #[repr(C)]
    struct NvmlMemory {
        total: u64,
        free: u64,
        used: u64,
    }

    type FnNvmlInit = unsafe extern "C" fn() -> c_int;
    type FnNvmlShutdown = unsafe extern "C" fn() -> c_int;
    type FnNvmlDeviceGetCount = unsafe extern "C" fn(*mut u32) -> c_int;
    type FnNvmlDeviceGetHandle = unsafe extern "C" fn(u32, *mut *mut c_void) -> c_int;
    type FnNvmlDeviceGetName = unsafe extern "C" fn(*mut c_void, *mut c_char, u32) -> c_int;
    type FnNvmlDeviceGetTemp = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> c_int;
    type FnNvmlDeviceGetUtil = unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> c_int;
    type FnNvmlDeviceGetMemory = unsafe extern "C" fn(*mut c_void, *mut NvmlMemory) -> c_int;
    type FnNvmlDeviceGetPower = unsafe extern "C" fn(*mut c_void, *mut u32) -> c_int;

    struct NvmlReader {
        lib: HMODULE,
        device: *mut c_void,
        name: Option<String>,
        shutdown: FnNvmlShutdown,
        get_temp: FnNvmlDeviceGetTemp,
        get_util: Option<FnNvmlDeviceGetUtil>,
        get_memory: Option<FnNvmlDeviceGetMemory>,
        get_power: Option<FnNvmlDeviceGetPower>,
    }

    unsafe impl Send for NvmlReader {}

    impl NvmlReader {
        fn try_open() -> Option<Self> {
            let candidates = [
                r"C:\Windows\System32\nvml.dll",
                r"C:\Program Files\NVIDIA Corporation\NVSMI\nvml.dll",
            ];
            let mut lib: HMODULE = ptr::null_mut();
            for path in candidates {
                let Ok(cpath) = CString::new(path) else {
                    continue;
                };
                lib = unsafe { LoadLibraryA(cpath.as_ptr().cast()) };
                if !lib.is_null() {
                    break;
                }
            }
            if lib.is_null() {
                return None;
            }

            unsafe {
                let init: FnNvmlInit = match GetProcAddress(lib, c"nvmlInit_v2".as_ptr().cast())
                    .or_else(|| GetProcAddress(lib, c"nvmlInit".as_ptr().cast()))
                {
                    Some(f) => {
                        std::mem::transmute::<unsafe extern "system" fn() -> isize, FnNvmlInit>(f)
                    }
                    None => {
                        FreeLibrary(lib);
                        return None;
                    }
                };
                let shutdown: FnNvmlShutdown =
                    match GetProcAddress(lib, c"nvmlShutdown".as_ptr().cast()) {
                        Some(f) => std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnNvmlShutdown,
                        >(f),
                        None => {
                            FreeLibrary(lib);
                            return None;
                        }
                    };
                let get_count: FnNvmlDeviceGetCount =
                    match GetProcAddress(lib, c"nvmlDeviceGetCount_v2".as_ptr().cast())
                        .or_else(|| GetProcAddress(lib, c"nvmlDeviceGetCount".as_ptr().cast()))
                    {
                        Some(f) => std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnNvmlDeviceGetCount,
                        >(f),
                        None => {
                            FreeLibrary(lib);
                            return None;
                        }
                    };
                let get_handle: FnNvmlDeviceGetHandle =
                    match GetProcAddress(lib, c"nvmlDeviceGetHandleByIndex_v2".as_ptr().cast())
                        .or_else(|| {
                            GetProcAddress(lib, c"nvmlDeviceGetHandleByIndex".as_ptr().cast())
                        }) {
                        Some(f) => std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnNvmlDeviceGetHandle,
                        >(f),
                        None => {
                            FreeLibrary(lib);
                            return None;
                        }
                    };
                let get_temp: FnNvmlDeviceGetTemp =
                    match GetProcAddress(lib, c"nvmlDeviceGetTemperature".as_ptr().cast()) {
                        Some(f) => std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnNvmlDeviceGetTemp,
                        >(f),
                        None => {
                            FreeLibrary(lib);
                            return None;
                        }
                    };
                let get_name: Option<FnNvmlDeviceGetName> =
                    GetProcAddress(lib, c"nvmlDeviceGetName".as_ptr().cast()).map(|f| {
                        std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnNvmlDeviceGetName,
                        >(f)
                    });
                let get_util: Option<FnNvmlDeviceGetUtil> =
                    GetProcAddress(lib, c"nvmlDeviceGetUtilizationRates".as_ptr().cast()).map(
                        |f| {
                            std::mem::transmute::<
                                unsafe extern "system" fn() -> isize,
                                FnNvmlDeviceGetUtil,
                            >(f)
                        },
                    );
                let get_memory: Option<FnNvmlDeviceGetMemory> =
                    GetProcAddress(lib, c"nvmlDeviceGetMemoryInfo".as_ptr().cast()).map(|f| {
                        std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnNvmlDeviceGetMemory,
                        >(f)
                    });
                let get_power: Option<FnNvmlDeviceGetPower> =
                    GetProcAddress(lib, c"nvmlDeviceGetPowerUsage".as_ptr().cast()).map(|f| {
                        std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnNvmlDeviceGetPower,
                        >(f)
                    });

                if init() != NVML_SUCCESS {
                    FreeLibrary(lib);
                    return None;
                }

                let mut count = 0u32;
                if get_count(&mut count) != NVML_SUCCESS || count == 0 {
                    shutdown();
                    FreeLibrary(lib);
                    return None;
                }

                // Prefer GPU with largest VRAM (discrete GPU over secondary/iGPU).
                let mut best_dev: *mut c_void = ptr::null_mut();
                let mut best_vram: u64 = 0;
                for idx in 0..count {
                    let mut dev: *mut c_void = ptr::null_mut();
                    if get_handle(idx, &mut dev) != NVML_SUCCESS || dev.is_null() {
                        continue;
                    }
                    let mut vram = 0u64;
                    if let Some(mem_fn) = get_memory {
                        let mut mem = NvmlMemory {
                            total: 0,
                            free: 0,
                            used: 0,
                        };
                        if mem_fn(dev, &mut mem) == NVML_SUCCESS {
                            vram = mem.total;
                        }
                    }
                    if best_dev.is_null() || vram > best_vram {
                        best_dev = dev;
                        best_vram = vram;
                    }
                }

                if best_dev.is_null() {
                    shutdown();
                    FreeLibrary(lib);
                    return None;
                }

                let name = get_name.and_then(|f| {
                    let mut buf = [0i8; 96];
                    if f(best_dev, buf.as_mut_ptr(), buf.len() as u32) == NVML_SUCCESS {
                        CStr::from_ptr(buf.as_ptr())
                            .to_str()
                            .ok()
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                    } else {
                        None
                    }
                });

                tracing::info!("GPU telemetry initialized via NVIDIA NVML ({:?})", name);
                Some(Self {
                    lib,
                    device: best_dev,
                    name,
                    shutdown,
                    get_temp,
                    get_util,
                    get_memory,
                    get_power,
                })
            }
        }

        fn sample(&self) -> GpuSample {
            let mut out = GpuSample {
                backend: "NVIDIA NVML",
                name: self.name.clone(),
                ..Default::default()
            };
            unsafe {
                let mut temp = 0u32;
                if (self.get_temp)(self.device, NVML_TEMPERATURE_GPU, &mut temp) == NVML_SUCCESS
                    && temp > 0
                    && temp < 140
                {
                    out.temp_c = Some(temp as f32);
                }
                if let Some(util_fn) = self.get_util {
                    let mut util = NvmlUtilization { gpu: 0, memory: 0 };
                    if util_fn(self.device, &mut util) == NVML_SUCCESS {
                        out.load_pct = Some((util.gpu as f32).clamp(0.0, 100.0));
                    }
                }
                if let Some(mem_fn) = self.get_memory {
                    let mut mem = NvmlMemory {
                        total: 0,
                        free: 0,
                        used: 0,
                    };
                    if mem_fn(self.device, &mut mem) == NVML_SUCCESS && mem.total > 0 {
                        out.vram_pct = Some(
                            ((mem.used as f64 / mem.total as f64) * 100.0).clamp(0.0, 100.0) as f32,
                        );
                    }
                }
                if let Some(pow_fn) = self.get_power {
                    let mut mw = 0u32;
                    if pow_fn(self.device, &mut mw) == NVML_SUCCESS && mw > 0 {
                        out.power_w = Some(mw as f32 / 1000.0);
                    }
                }
            }
            out
        }
    }

    impl Drop for NvmlReader {
        fn drop(&mut self) {
            unsafe {
                (self.shutdown)();
                FreeLibrary(self.lib);
            }
        }
    }

    // -------------------------------------------------------------------------
    // 2. AMD Radeon ADL2 (`atiadlxx.dll`)
    // -------------------------------------------------------------------------
    const ADL_OK: c_int = 0;
    const ADL_MAX_PATH: usize = 256;
    const ADL_PMLOG_MAX_SENSORS: usize = 256;
    const ADL_PMLOG_TEMPERATURE_EDGE: usize = 10;
    const ADL_PMLOG_TEMPERATURE_HOTSPOT: usize = 11;
    const ADL_PMLOG_INFO_ACTIVITY_GFX: usize = 19;
    const ADL_PMLOG_BOARD_POWER: usize = 29;
    const ADL_PMLOG_ASIC_POWER: usize = 23;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct AdlAdapterInfo {
        size: c_int,
        adapter_index: c_int,
        udid: [c_char; ADL_MAX_PATH],
        bus_number: c_int,
        device_number: c_int,
        function_number: c_int,
        vendor_id: c_int,
        adapter_name: [c_char; ADL_MAX_PATH],
        display_name: [c_char; ADL_MAX_PATH],
        present: c_int,
        exist: c_int,
        driver_path: [c_char; ADL_MAX_PATH],
        driver_path_ext: [c_char; ADL_MAX_PATH],
        pnp_string: [c_char; ADL_MAX_PATH],
        os_display_index: c_int,
    }

    #[repr(C)]
    struct AdlTemperature {
        size: c_int,
        temperature: c_int, // millidegrees C
    }

    #[repr(C)]
    struct AdlPmActivity {
        size: c_int,
        engine_clock: c_int,
        memory_clock: c_int,
        vddc: c_int,
        activity_percent: c_int,
        current_performance_level: c_int,
        current_bus_speed: c_int,
        current_bus_lanes: c_int,
        maximum_bus_lanes: c_int,
        reserved: c_int,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct AdlSingleSensorData {
        supported: c_int,
        value: c_int,
    }

    #[repr(C)]
    struct AdlPmLogDataOutput {
        size: c_int,
        sensors: [AdlSingleSensorData; ADL_PMLOG_MAX_SENSORS],
    }

    type FnAdlMalloc = unsafe extern "C" fn(c_int) -> *mut c_void;
    type FnAdl2MainCreate = unsafe extern "C" fn(FnAdlMalloc, c_int, *mut *mut c_void) -> c_int;
    type FnAdl2MainDestroy = unsafe extern "C" fn(*mut c_void) -> c_int;
    type FnAdl2AdapterCount = unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int;
    type FnAdl2AdapterInfoGet =
        unsafe extern "C" fn(*mut c_void, *mut AdlAdapterInfo, c_int) -> c_int;
    type FnAdl2OdnTempGet = unsafe extern "C" fn(*mut c_void, c_int, c_int, *mut c_int) -> c_int;
    type FnAdl2Od5TempGet =
        unsafe extern "C" fn(*mut c_void, c_int, c_int, *mut AdlTemperature) -> c_int;
    type FnAdl2Od5ActivityGet =
        unsafe extern "C" fn(*mut c_void, c_int, *mut AdlPmActivity) -> c_int;
    type FnAdl2PmLogGet =
        unsafe extern "C" fn(*mut c_void, c_int, *mut AdlPmLogDataOutput) -> c_int;

    unsafe extern "C" fn adl_malloc(size: c_int) -> *mut c_void {
        if size <= 0 {
            return ptr::null_mut();
        }
        let layout = std::alloc::Layout::from_size_align_unchecked(size as usize, 16);
        std::alloc::alloc_zeroed(layout).cast()
    }

    struct AmdAdlReader {
        lib: HMODULE,
        ctx: *mut c_void,
        adapter_index: c_int,
        name: Option<String>,
        destroy: FnAdl2MainDestroy,
        pmlog_get: Option<FnAdl2PmLogGet>,
        odn_temp_get: Option<FnAdl2OdnTempGet>,
        od5_temp_get: Option<FnAdl2Od5TempGet>,
        od5_activity_get: Option<FnAdl2Od5ActivityGet>,
    }

    unsafe impl Send for AmdAdlReader {}

    impl AmdAdlReader {
        fn try_open() -> Option<Self> {
            let candidates = [
                r"C:\Windows\System32\atiadlxx.dll",
                r"C:\Windows\System32\atiadlxy.dll",
            ];
            let mut lib: HMODULE = ptr::null_mut();
            for path in candidates {
                let Ok(cpath) = CString::new(path) else {
                    continue;
                };
                lib = unsafe { LoadLibraryA(cpath.as_ptr().cast()) };
                if !lib.is_null() {
                    break;
                }
            }
            if lib.is_null() {
                return None;
            }

            unsafe {
                let create: FnAdl2MainCreate =
                    match GetProcAddress(lib, c"ADL2_Main_Control_Create".as_ptr().cast()) {
                        Some(f) => std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnAdl2MainCreate,
                        >(f),
                        None => {
                            FreeLibrary(lib);
                            return None;
                        }
                    };
                let destroy: FnAdl2MainDestroy =
                    match GetProcAddress(lib, c"ADL2_Main_Control_Destroy".as_ptr().cast()) {
                        Some(f) => std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnAdl2MainDestroy,
                        >(f),
                        None => {
                            FreeLibrary(lib);
                            return None;
                        }
                    };
                let get_count: FnAdl2AdapterCount =
                    match GetProcAddress(lib, c"ADL2_Adapter_NumberOfAdapters_Get".as_ptr().cast())
                    {
                        Some(f) => std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnAdl2AdapterCount,
                        >(f),
                        None => {
                            FreeLibrary(lib);
                            return None;
                        }
                    };
                let get_info: FnAdl2AdapterInfoGet =
                    match GetProcAddress(lib, c"ADL2_Adapter_AdapterInfo_Get".as_ptr().cast()) {
                        Some(f) => std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnAdl2AdapterInfoGet,
                        >(f),
                        None => {
                            FreeLibrary(lib);
                            return None;
                        }
                    };

                let pmlog_get: Option<FnAdl2PmLogGet> =
                    GetProcAddress(lib, c"ADL2_New_QueryPMLogData_Get".as_ptr().cast()).map(|f| {
                        std::mem::transmute::<unsafe extern "system" fn() -> isize, FnAdl2PmLogGet>(
                            f,
                        )
                    });
                let odn_temp_get: Option<FnAdl2OdnTempGet> = GetProcAddress(
                    lib,
                    c"ADL2_OverdriveN_Temperature_Get".as_ptr().cast(),
                )
                .map(|f| {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, FnAdl2OdnTempGet>(f)
                });
                let od5_temp_get: Option<FnAdl2Od5TempGet> = GetProcAddress(
                    lib,
                    c"ADL2_Overdrive5_Temperature_Get".as_ptr().cast(),
                )
                .map(|f| {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, FnAdl2Od5TempGet>(f)
                });
                let od5_activity_get: Option<FnAdl2Od5ActivityGet> =
                    GetProcAddress(lib, c"ADL2_Overdrive5_CurrentActivity_Get".as_ptr().cast())
                        .map(|f| {
                            std::mem::transmute::<
                                unsafe extern "system" fn() -> isize,
                                FnAdl2Od5ActivityGet,
                            >(f)
                        });

                let mut ctx: *mut c_void = ptr::null_mut();
                if create(adl_malloc, 1, &mut ctx) != ADL_OK || ctx.is_null() {
                    FreeLibrary(lib);
                    return None;
                }

                let mut num_adapters = 0;
                if get_count(ctx, &mut num_adapters) != ADL_OK || num_adapters <= 0 {
                    destroy(ctx);
                    FreeLibrary(lib);
                    return None;
                }

                let mut infos: Vec<AdlAdapterInfo> =
                    vec![std::mem::zeroed(); num_adapters as usize];
                let byte_size = (infos.len() * std::mem::size_of::<AdlAdapterInfo>()) as c_int;
                if get_info(ctx, infos.as_mut_ptr(), byte_size) != ADL_OK {
                    destroy(ctx);
                    FreeLibrary(lib);
                    return None;
                }

                // Prefer active AMD adapter (VendorID 0x1002 = 4098) with discrete Radeon name.
                let selected = infos
                    .iter()
                    .find(|a| a.vendor_id == 0x1002 && a.present != 0)
                    .or_else(|| infos.iter().find(|a| a.vendor_id == 0x1002))
                    .or_else(|| infos.first())?;

                let adapter_index = selected.adapter_index;
                let name = CStr::from_ptr(selected.adapter_name.as_ptr())
                    .to_str()
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());

                tracing::info!(
                    "GPU telemetry initialized via AMD ADL2 (adapter {adapter_index}, {:?})",
                    name
                );

                Some(Self {
                    lib,
                    ctx,
                    adapter_index,
                    name,
                    destroy,
                    pmlog_get,
                    odn_temp_get,
                    od5_temp_get,
                    od5_activity_get,
                })
            }
        }

        fn sample(&self) -> GpuSample {
            let mut out = GpuSample {
                backend: "AMD ADL2",
                name: self.name.clone(),
                ..Default::default()
            };
            unsafe {
                if let Some(pmlog) = self.pmlog_get {
                    let mut data: AdlPmLogDataOutput = std::mem::zeroed();
                    data.size = std::mem::size_of::<AdlPmLogDataOutput>() as c_int;
                    if pmlog(self.ctx, self.adapter_index, &mut data) == ADL_OK {
                        let edge = data.sensors[ADL_PMLOG_TEMPERATURE_EDGE];
                        let hotspot = data.sensors[ADL_PMLOG_TEMPERATURE_HOTSPOT];
                        if edge.supported != 0 && edge.value > 0 && edge.value < 140 {
                            out.temp_c = Some(edge.value as f32);
                        } else if hotspot.supported != 0 && hotspot.value > 0 && hotspot.value < 140
                        {
                            out.temp_c = Some(hotspot.value as f32);
                        }
                        let gfx = data.sensors[ADL_PMLOG_INFO_ACTIVITY_GFX];
                        if gfx.supported != 0 && (0..=100).contains(&gfx.value) {
                            out.load_pct = Some(gfx.value as f32);
                        }
                        let board_w = data.sensors[ADL_PMLOG_BOARD_POWER];
                        let asic_w = data.sensors[ADL_PMLOG_ASIC_POWER];
                        if board_w.supported != 0 && board_w.value > 0 {
                            out.power_w = Some(board_w.value as f32);
                        } else if asic_w.supported != 0 && asic_w.value > 0 {
                            out.power_w = Some(asic_w.value as f32);
                        }
                    }
                }

                if out.temp_c.is_none() {
                    if let Some(odn) = self.odn_temp_get {
                        let mut milli = 0;
                        if odn(self.ctx, self.adapter_index, 1, &mut milli) == ADL_OK {
                            let c = milli as f32 / 1000.0;
                            if c > 1.0 && c < 140.0 {
                                out.temp_c = Some(c);
                            }
                        }
                    }
                }

                if out.temp_c.is_none() {
                    if let Some(od5) = self.od5_temp_get {
                        let mut t = AdlTemperature {
                            size: std::mem::size_of::<AdlTemperature>() as c_int,
                            temperature: 0,
                        };
                        if od5(self.ctx, self.adapter_index, 0, &mut t) == ADL_OK {
                            let c = t.temperature as f32 / 1000.0;
                            if c > 1.0 && c < 140.0 {
                                out.temp_c = Some(c);
                            }
                        }
                    }
                }

                if out.load_pct.is_none() {
                    if let Some(act) = self.od5_activity_get {
                        let mut pm: AdlPmActivity = std::mem::zeroed();
                        pm.size = std::mem::size_of::<AdlPmActivity>() as c_int;
                        if act(self.ctx, self.adapter_index, &mut pm) == ADL_OK
                            && (0..=100).contains(&pm.activity_percent)
                        {
                            out.load_pct = Some(pm.activity_percent as f32);
                        }
                    }
                }
            }
            out
        }
    }

    impl Drop for AmdAdlReader {
        fn drop(&mut self) {
            unsafe {
                (self.destroy)(self.ctx);
                FreeLibrary(self.lib);
            }
        }
    }

    // -------------------------------------------------------------------------
    // 3. Intel Arc / iGPU IGCL (`ControlLib.dll`)
    // -------------------------------------------------------------------------
    const CTL_RESULT_SUCCESS: u32 = 0;

    #[repr(C)]
    struct CtlInitArgs {
        size: u32,
        version: u8,
        app_version: u32,
        flags: u32,
        supported_version: u32,
        application_uid: [u8; 16],
    }

    #[repr(C)]
    struct CtlMemState {
        size: u32,
        version: u8,
        free: u64,
        total: u64,
    }

    type FnCtlInit = unsafe extern "C" fn(*mut CtlInitArgs, *mut *mut c_void) -> u32;
    type FnCtlClose = unsafe extern "C" fn(*mut c_void) -> u32;
    type FnCtlEnumDevices = unsafe extern "C" fn(*mut c_void, *mut u32, *mut *mut c_void) -> u32;
    type FnCtlEnumTempSensors =
        unsafe extern "C" fn(*mut c_void, *mut u32, *mut *mut c_void) -> u32;
    type FnCtlTempGetState = unsafe extern "C" fn(*mut c_void, *mut f64) -> u32;
    type FnCtlEnumMemModules = unsafe extern "C" fn(*mut c_void, *mut u32, *mut *mut c_void) -> u32;
    type FnCtlMemGetState = unsafe extern "C" fn(*mut c_void, *mut CtlMemState) -> u32;

    struct IntelIgclReader {
        lib: HMODULE,
        api_handle: *mut c_void,
        temp_sensor: *mut c_void,
        mem_module: *mut c_void,
        close: FnCtlClose,
        temp_get: FnCtlTempGetState,
        mem_get: Option<FnCtlMemGetState>,
    }

    unsafe impl Send for IntelIgclReader {}

    impl IntelIgclReader {
        fn try_open() -> Option<Self> {
            let cpath = CString::new(r"C:\Windows\System32\ControlLib.dll").ok()?;
            let lib = unsafe { LoadLibraryA(cpath.as_ptr().cast()) };
            if lib.is_null() {
                return None;
            }

            unsafe {
                let init: FnCtlInit = match GetProcAddress(lib, c"ctlInit".as_ptr().cast()) {
                    Some(f) => {
                        std::mem::transmute::<unsafe extern "system" fn() -> isize, FnCtlInit>(f)
                    }
                    None => {
                        FreeLibrary(lib);
                        return None;
                    }
                };
                let close: FnCtlClose = match GetProcAddress(lib, c"ctlClose".as_ptr().cast()) {
                    Some(f) => {
                        std::mem::transmute::<unsafe extern "system" fn() -> isize, FnCtlClose>(f)
                    }
                    None => {
                        FreeLibrary(lib);
                        return None;
                    }
                };
                let enum_devices: FnCtlEnumDevices =
                    match GetProcAddress(lib, c"ctlEnumerateDevices".as_ptr().cast()) {
                        Some(f) => std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnCtlEnumDevices,
                        >(f),
                        None => {
                            FreeLibrary(lib);
                            return None;
                        }
                    };
                let enum_temps: FnCtlEnumTempSensors =
                    match GetProcAddress(lib, c"ctlEnumTemperatureSensors".as_ptr().cast()) {
                        Some(f) => std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnCtlEnumTempSensors,
                        >(f),
                        None => {
                            FreeLibrary(lib);
                            return None;
                        }
                    };
                let temp_get: FnCtlTempGetState =
                    match GetProcAddress(lib, c"ctlTemperatureGetState".as_ptr().cast()) {
                        Some(f) => std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnCtlTempGetState,
                        >(f),
                        None => {
                            FreeLibrary(lib);
                            return None;
                        }
                    };
                let enum_mem: Option<FnCtlEnumMemModules> =
                    GetProcAddress(lib, c"ctlEnumMemoryModules".as_ptr().cast()).map(|f| {
                        std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnCtlEnumMemModules,
                        >(f)
                    });
                let mem_get: Option<FnCtlMemGetState> = GetProcAddress(
                    lib,
                    c"ctlMemoryGetState".as_ptr().cast(),
                )
                .map(|f| {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, FnCtlMemGetState>(f)
                });

                let mut args = CtlInitArgs {
                    size: std::mem::size_of::<CtlInitArgs>() as u32,
                    version: 0,
                    app_version: 0x0001_0000,
                    flags: 0,
                    supported_version: 0,
                    application_uid: *b"CoolerLCDStudio!",
                };
                let mut api_handle: *mut c_void = ptr::null_mut();
                if init(&mut args, &mut api_handle) != CTL_RESULT_SUCCESS || api_handle.is_null() {
                    FreeLibrary(lib);
                    return None;
                }

                let mut dev_count = 0u32;
                if enum_devices(api_handle, &mut dev_count, ptr::null_mut()) != CTL_RESULT_SUCCESS
                    || dev_count == 0
                {
                    close(api_handle);
                    FreeLibrary(lib);
                    return None;
                }
                let mut devices = vec![ptr::null_mut(); dev_count as usize];
                if enum_devices(api_handle, &mut dev_count, devices.as_mut_ptr())
                    != CTL_RESULT_SUCCESS
                {
                    close(api_handle);
                    FreeLibrary(lib);
                    return None;
                }

                let mut temp_sensor: *mut c_void = ptr::null_mut();
                let mut mem_module: *mut c_void = ptr::null_mut();
                for dev in devices {
                    if dev.is_null() {
                        continue;
                    }
                    let mut tc = 0u32;
                    if enum_temps(dev, &mut tc, ptr::null_mut()) == CTL_RESULT_SUCCESS && tc > 0 {
                        let mut sensors = vec![ptr::null_mut(); tc as usize];
                        if enum_temps(dev, &mut tc, sensors.as_mut_ptr()) == CTL_RESULT_SUCCESS
                            && !sensors[0].is_null()
                        {
                            temp_sensor = sensors[0];
                            if let Some(em) = enum_mem {
                                let mut mc = 0u32;
                                if em(dev, &mut mc, ptr::null_mut()) == CTL_RESULT_SUCCESS && mc > 0
                                {
                                    let mut mods = vec![ptr::null_mut(); mc as usize];
                                    if em(dev, &mut mc, mods.as_mut_ptr()) == CTL_RESULT_SUCCESS {
                                        mem_module = mods[0];
                                    }
                                }
                            }
                            break;
                        }
                    }
                }

                if temp_sensor.is_null() {
                    close(api_handle);
                    FreeLibrary(lib);
                    return None;
                }

                tracing::info!("GPU telemetry initialized via Intel IGCL");
                Some(Self {
                    lib,
                    api_handle,
                    temp_sensor,
                    mem_module,
                    close,
                    temp_get,
                    mem_get,
                })
            }
        }

        fn sample(&self) -> GpuSample {
            let mut out = GpuSample {
                backend: "Intel IGCL",
                name: Some("Intel GPU".into()),
                ..Default::default()
            };
            unsafe {
                let mut temp = 0.0f64;
                if (self.temp_get)(self.temp_sensor, &mut temp) == CTL_RESULT_SUCCESS
                    && temp > 1.0
                    && temp < 140.0
                {
                    out.temp_c = Some(temp as f32);
                }
                if !self.mem_module.is_null() {
                    if let Some(mf) = self.mem_get {
                        let mut state = CtlMemState {
                            size: std::mem::size_of::<CtlMemState>() as u32,
                            version: 0,
                            free: 0,
                            total: 0,
                        };
                        if mf(self.mem_module, &mut state) == CTL_RESULT_SUCCESS && state.total > 0
                        {
                            let used = state.total.saturating_sub(state.free);
                            out.vram_pct =
                                Some(((used as f64 / state.total as f64) * 100.0) as f32);
                        }
                    }
                }
            }
            out
        }
    }

    impl Drop for IntelIgclReader {
        fn drop(&mut self) {
            unsafe {
                (self.close)(self.api_handle);
                FreeLibrary(self.lib);
            }
        }
    }

    // -------------------------------------------------------------------------
    // Unified GPU Telemetry Manager (NVIDIA -> AMD -> Intel)
    // -------------------------------------------------------------------------
    enum VendorBackend {
        Nvml(NvmlReader),
        AmdAdl(AmdAdlReader),
        IntelIgcl(IntelIgclReader),
        None,
    }

    pub struct UniversalGpuReader {
        backend: VendorBackend,
    }

    impl UniversalGpuReader {
        pub fn open() -> Self {
            if let Some(nvml) = NvmlReader::try_open() {
                return Self {
                    backend: VendorBackend::Nvml(nvml),
                };
            }
            if let Some(adl) = AmdAdlReader::try_open() {
                return Self {
                    backend: VendorBackend::AmdAdl(adl),
                };
            }
            if let Some(igcl) = IntelIgclReader::try_open() {
                return Self {
                    backend: VendorBackend::IntelIgcl(igcl),
                };
            }
            Self {
                backend: VendorBackend::None,
            }
        }

        pub fn backend_name(&self) -> &'static str {
            match &self.backend {
                VendorBackend::Nvml(_) => "NVIDIA NVML",
                VendorBackend::AmdAdl(_) => "AMD ADL2",
                VendorBackend::IntelIgcl(_) => "Intel IGCL",
                VendorBackend::None => "PDH / Fallback",
            }
        }

        pub fn gpu_name(&self) -> Option<String> {
            match &self.backend {
                VendorBackend::Nvml(r) => r.name.clone(),
                VendorBackend::AmdAdl(r) => r.name.clone(),
                VendorBackend::IntelIgcl(_) => Some("Intel GPU".into()),
                VendorBackend::None => None,
            }
        }

        pub fn sample(&self) -> GpuSample {
            match &self.backend {
                VendorBackend::Nvml(r) => r.sample(),
                VendorBackend::AmdAdl(r) => r.sample(),
                VendorBackend::IntelIgcl(r) => r.sample(),
                VendorBackend::None => GpuSample {
                    backend: "PDH / Fallback",
                    ..Default::default()
                },
            }
        }
    }
}

#[cfg(windows)]
pub use imp::UniversalGpuReader;

#[cfg(not(windows))]
pub struct UniversalGpuReader;

#[cfg(not(windows))]
impl UniversalGpuReader {
    pub fn open() -> Self {
        Self
    }
    pub fn backend_name(&self) -> &'static str {
        "Unsupported"
    }
    pub fn gpu_name(&self) -> Option<String> {
        None
    }
    pub fn sample(&self) -> GpuSample {
        GpuSample::default()
    }
}
