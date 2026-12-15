use std::io::{self, Write};
use std::os::windows::{io::AsRawHandle, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

const SCRIPT: &str = include_str!("../../scripts/sync-ai-quota.py");

pub fn spawn(
    path: PathBuf,
    stopping: Arc<AtomicBool>,
    engine: Arc<std::sync::Mutex<crate::engine::EngineSharedState>>,
) {
    std::thread::spawn(move || {
        let Some(python) = find_python() else {
            tracing::warn!("Python 3 executable is unavailable for AI quota sync");
            return;
        };
        let mut worker: Option<(QuotaJob, std::process::Child)> = None;
        let mut previous = Vec::new();
        while !stopping.load(Ordering::Acquire) {
            if crate::session::io_paused() {
                worker = None;
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            let Ok(state) = engine.lock() else { return };
            let has_ai_layer = state.active_theme.layers.iter().any(|layer| match layer {
                crate::theme::Layer::SensorValue { sensor_id, .. }
                | crate::theme::Layer::RingGauge { sensor_id, .. }
                | crate::theme::Layer::BarGauge { sensor_id, .. } => sensor_id.starts_with("ai."),
                _ => false,
            });
            let providers = if has_ai_layer {
                state.latest_sensors.running_providers.clone()
            } else {
                Vec::new()
            };
            drop(state);
            if previous != providers {
                worker = None; // Drop the job immediately, including any outstanding requests.
                previous = providers;
            }
            if let Some((_, child)) = &mut worker {
                if !matches!(child.try_wait(), Ok(None)) {
                    worker = None;
                }
            }
            if worker.is_none() && !previous.is_empty() {
                match start_worker(&python, &path, &previous.join(",")) {
                    Ok(process) => worker = Some(process),
                    Err(err) => {
                        tracing::warn!("AI quota worker failed: {err}");
                        std::thread::sleep(Duration::from_secs(1));
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    });
}

fn find_python() -> Option<PathBuf> {
    for name in ["pythonw.exe", "python.exe"] {
        if let Some(executable) = crate::installed_file(format!("cooler-lcd-runtime/python/{name}")) {
            return Some(executable);
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let root = PathBuf::from(local).join("Programs/Python");
        for name in ["pythonw.exe", "python.exe"] {
            if let Some(executable) = std::fs::read_dir(&root)
                .ok()
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .filter(|entry| entry.file_name().to_string_lossy().starts_with("Python3"))
                .map(|entry| entry.path().join(name))
                .filter(|path| path.is_file())
                .max()
            {
                return Some(executable);
            }
        }
    }
    let path_env = std::env::var_os("PATH")?;
    for name in ["pythonw.exe", "python.exe"] {
        if let Some(executable) = std::env::split_paths(&path_env)
            .filter(|directory| !directory.ends_with("WindowsApps"))
            .map(|directory| directory.join(name))
            .find(|path| path.is_file())
        {
            return Some(executable);
        }
    }
    None
}

fn start_worker(
    python: &Path,
    path: &Path,
    providers: &str,
) -> io::Result<(QuotaJob, std::process::Child)> {
    let job = QuotaJob::new()?;
    // The interpreter waits on stdin until it is attached to the job.
    let mut child = Command::new(python)
        .args(["-", "--watch"])
        .env("THERMALRIGHT_QUOTA_FILE", path)
        .env("THERMALRIGHT_PROVIDERS", providers)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn()?;
    if unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) } == 0 {
        let error = io::Error::last_os_error();
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(SCRIPT.as_bytes())?;
    Ok((job, child))
}

/// Closing the job terminates its provider subprocesses even if the LCD app is killed.
struct QuotaJob(HANDLE);

impl QuotaJob {
    fn new() -> io::Result<Self> {
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = Self(handle);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }
}

impl Drop for QuotaJob {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
