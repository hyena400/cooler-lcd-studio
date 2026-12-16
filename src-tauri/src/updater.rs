//! GitHub Releases auto-updater for `hyena400/cooler-lcd-studio`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

pub const GITHUB_OWNER: &str = "hyena400";
pub const GITHUB_REPO: &str = "cooler-lcd-studio";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub notes: Option<String>,
}

/// Parses a semver tag like `v0.1.5` or `0.1.5` into `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

fn is_allowed_download_url(url: &str) -> bool {
    let Ok(url) = tauri::Url::parse(url) else {
        return false;
    };
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return false;
    }
    let parts: Vec<_> = url.path_segments().into_iter().flatten().collect();
    match url.host_str() {
        Some("github.com") => matches!(
            parts.as_slice(),
            [GITHUB_OWNER, GITHUB_REPO, "releases", "download", tag, asset]
                if !tag.is_empty()
                    && (asset.to_ascii_lowercase().ends_with(".exe")
                        || asset.to_ascii_lowercase().ends_with(".msi"))
        ),
        Some("api.github.com") => matches!(
            parts.as_slice(),
            ["repos", GITHUB_OWNER, GITHUB_REPO, "releases", "assets", id]
                if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit())
        ),
        _ => false,
    }
}

#[derive(Deserialize)]
struct RawCheckResult {
    latest_version: Option<String>,
    release_url: Option<String>,
    download_url: Option<String>,
    asset_name: Option<String>,
    notes: Option<String>,
}

/// Checks GitHub Releases (falling back to tags if no formal Release exists yet).
#[cfg(windows)]
pub fn check_for_updates() -> AppResult<UpdateInfo> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$headers = @{{ 'User-Agent' = 'Cooler-LCD-Studio/{CURRENT_VERSION}'; 'Accept' = 'application/vnd.github+json' }}
$repoUrl = 'https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}'
$usedAuth = $false

function Get-GitHubToken {{
    try {{
        if (-not (Get-Command git -ErrorAction SilentlyContinue)) {{ return $null }}
        $out = ("protocol=https`nhost=github.com`n`n" | git credential fill 2>$null)
        foreach ($line in $out) {{
            if ($line -match '^password=(.+)$') {{ return $Matches[1] }}
        }}
    }} catch {{}}
    return $null
}}

function Invoke-GitHubApi([string]$Uri) {{
    try {{
        return Invoke-RestMethod -Uri $Uri -Headers $headers -TimeoutSec 10
    }} catch {{
        if (-not $script:usedAuth) {{
            $tok = Get-GitHubToken
            if ($tok) {{
                $headers['Authorization'] = "Bearer $tok"
                $script:usedAuth = $true
                return Invoke-RestMethod -Uri $Uri -Headers $headers -TimeoutSec 10
            }}
        }}
        throw
    }}
}}

try {{
    $rel = Invoke-GitHubApi 'https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/releases/latest'
    $asset = $rel.assets | Where-Object {{ $_.name -match '\.exe$' -and $_.name -notmatch 'setup|installer' }} | Select-Object -First 1
    if (-not $asset) {{
        $asset = $rel.assets | Where-Object {{ $_.name -match '\.(exe|msi)$' }} | Select-Object -First 1
    }}
    $dlUrl = $null
    if ($asset) {{
        $dlUrl = if ($usedAuth -and $asset.url) {{ [string]$asset.url }} else {{ [string]$asset.browser_download_url }}
    }}
    $out = [ordered]@{{
        latest_version = [string]$rel.tag_name
        release_url    = [string]$rel.html_url
        download_url   = $dlUrl
        asset_name     = if ($asset) {{ [string]$asset.name }} else {{ $null }}
        notes          = if ($rel.body) {{ ([string]$rel.body).Substring(0, [Math]::Min(600, ([string]$rel.body).Length)) }} else {{ $null }}
    }}
    $out | ConvertTo-Json -Compress
    exit 0
}} catch {{
    try {{
        $tags = Invoke-GitHubApi 'https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/tags?per_page=10'
        $latest = ($tags | Select-Object -First 1).name
        $out = [ordered]@{{
            latest_version = if ($latest) {{ [string]$latest }} else {{ 'v{CURRENT_VERSION}' }}
            release_url    = "$repoUrl/releases"
            download_url   = $null
            asset_name     = $null
            notes          = $null
        }}
        $out | ConvertTo-Json -Compress
        exit 0
    }} catch {{
        [Console]::Error.WriteLine($_.Exception.Message)
        exit 1
    }}
}}
"#
    );

    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .stdin(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(AppError::Io)?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AppError::Theme(format!(
            "Не удалось проверить обновления на GitHub: {}",
            stderr.trim()
        )));
    }

    let raw_text = String::from_utf8_lossy(&output.stdout);
    let parsed: RawCheckResult =
        serde_json::from_str(raw_text.trim().trim_start_matches('\u{feff}'))
            .map_err(|err| AppError::Theme(format!("Ошибка разбора ответа GitHub: {err}")))?;

    let latest_version = parsed
        .latest_version
        .unwrap_or_else(|| format!("v{CURRENT_VERSION}"));
    let update_available = is_newer_version(&latest_version, CURRENT_VERSION);
    let download_url = parsed
        .download_url
        .filter(|url| is_allowed_download_url(url));

    Ok(UpdateInfo {
        current_version: format!("v{CURRENT_VERSION}"),
        latest_version,
        update_available,
        release_url: parsed
            .release_url
            .unwrap_or_else(|| format!("https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases")),
        download_url,
        asset_name: parsed.asset_name,
        notes: parsed.notes,
    })
}

#[cfg(not(windows))]
pub fn check_for_updates() -> AppResult<UpdateInfo> {
    Ok(UpdateInfo {
        current_version: format!("v{CURRENT_VERSION}"),
        latest_version: format!("v{CURRENT_VERSION}"),
        update_available: false,
        release_url: format!("https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases"),
        download_url: None,
        asset_name: None,
        notes: None,
    })
}

/// Downloads the release asset and schedules atomic self-replacement + relaunch.
#[cfg(windows)]
pub fn download_and_schedule_install(
    download_url: &str,
    asset_name: Option<&str>,
) -> AppResult<()> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    if !is_allowed_download_url(download_url) {
        return Err(AppError::Theme(
            "Загрузка обновлений разрешена только из официального репозитория GitHub".into(),
        ));
    }

    let is_msi = asset_name.is_some_and(|n| n.to_ascii_lowercase().ends_with(".msi"))
        || download_url.to_ascii_lowercase().ends_with(".msi");
    let is_installer = is_msi
        || asset_name.is_some_and(|n| {
            let low = n.to_ascii_lowercase();
            low.contains("setup") || low.contains("installer")
        });

    let ext = if is_msi { "msi" } else { "exe" };
    let staged_path: PathBuf = std::env::temp_dir().join(format!(
        "cooler-lcd-studio-update-{}.{ext}",
        std::process::id()
    ));

    let dl_script = r#"
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$headers = @{ 'User-Agent' = 'Cooler-LCD-Studio-Updater' }
if ($env:UPD_URL -like 'https://api.github.com/*') {
    $headers['Accept'] = 'application/octet-stream'
    if (Get-Command git -ErrorAction SilentlyContinue) {
        $out = ("protocol=https`nhost=github.com`n`n" | git credential fill 2>$null)
        foreach ($line in $out) {
            if ($line -match '^password=(.+)$') { $headers['Authorization'] = "Bearer $($Matches[1])"; break }
        }
    }
}
Invoke-WebRequest -Uri $env:UPD_URL -OutFile $env:UPD_OUT -Headers $headers -UseBasicParsing -TimeoutSec 120
"#;
    let dl = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            dl_script,
        ])
        .stdin(std::process::Stdio::null())
        .env("UPD_URL", download_url)
        .env("UPD_OUT", &staged_path)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(AppError::Io)?;

    if !dl.status.success() {
        let _ = std::fs::remove_file(&staged_path);
        return Err(AppError::Theme(format!(
            "Не удалось скачать обновление: {}",
            String::from_utf8_lossy(&dl.stderr).trim()
        )));
    }

    let mut magic = [0; 8];
    let valid = std::fs::File::open(&staged_path).is_ok_and(|mut file| {
        file.metadata()
            .is_ok_and(|metadata| metadata.len() >= 100_000)
            && file.read_exact(&mut magic).is_ok()
            && if is_msi {
                magic == [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]
            } else {
                magic.starts_with(b"MZ")
            }
    });
    if !valid {
        let _ = std::fs::remove_file(&staged_path);
        return Err(AppError::Theme(
            "Скачанный файл обновления повреждён или не является исполняемым файлом Windows".into(),
        ));
    }

    if is_installer {
        if is_msi {
            Command::new("msiexec.exe")
                .args(["/i", &staged_path.to_string_lossy()])
                .spawn()
                .map_err(AppError::Io)?;
        } else {
            Command::new(&staged_path).spawn().map_err(AppError::Io)?;
        }
        return Ok(());
    }

    let current_exe = std::env::current_exe()?;
    let pid = std::process::id();
    let apply_script = r#"
$ErrorActionPreference = 'Stop'
$pidToWait = [int]$env:UPD_PID
$src = $env:UPD_SRC
$dst = $env:UPD_DST
$bak = "$dst.bak"
for ($i = 0; $i -lt 50; $i++) {
    if (-not (Get-Process -Id $pidToWait -ErrorAction SilentlyContinue)) { break }
    Start-Sleep -Milliseconds 200
}
if (Get-Process -Id $pidToWait -ErrorAction SilentlyContinue) { exit 1 }
try {
    Move-Item -LiteralPath $dst -Destination $bak -Force
    Move-Item -LiteralPath $src -Destination $dst -Force
    Remove-Item -LiteralPath $bak -Force -ErrorAction SilentlyContinue
} catch {
    if ((Test-Path -LiteralPath $bak) -and -not (Test-Path -LiteralPath $dst)) {
        Move-Item -LiteralPath $bak -Destination $dst -Force -ErrorAction SilentlyContinue
    }
}
if (Test-Path -LiteralPath $dst) {
    try {
        foreach ($dir in @([Environment]::GetFolderPath('Desktop'), (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'))) {
            if ($dir -and (Test-Path -LiteralPath $dir)) {
                Get-ChildItem -LiteralPath $dir -Filter '*Cooler LCD Studio*.lnk' -Recurse -ErrorAction SilentlyContinue | ForEach-Object {
                    $_.LastWriteTime = Get-Date
                }
            }
        }
        Add-Type -MemberDefinition '[DllImport("shell32.dll")] public static extern void SHChangeNotify(int wEventId, uint uFlags, IntPtr dwItem1, IntPtr dwItem2);' -Name ShellRefresh -Namespace CoolerLcd -ErrorAction SilentlyContinue
        [CoolerLcd.ShellRefresh]::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)
    } catch {}
    Start-Process -FilePath $dst
}
"#;

    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            apply_script,
        ])
        .stdin(std::process::Stdio::null())
        .env("UPD_PID", pid.to_string())
        .env("UPD_SRC", &staged_path)
        .env("UPD_DST", &current_exe)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(AppError::Io)?;

    Ok(())
}

#[cfg(not(windows))]
pub fn download_and_schedule_install(
    _download_url: &str,
    _asset_name: Option<&str>,
) -> AppResult<()> {
    Err(AppError::Theme(
        "Автообновление поддерживается только на Windows".into(),
    ))
}

/// Shows a native Windows tray notification banner (`Shell_NotifyIconW` / `NIF_INFO`).
/// When `on_click` is provided and the user clicks the notification, `on_click` is invoked once.
#[cfg(windows)]
pub fn show_tray_notification<F>(title: &str, body: &str, is_error: bool, on_click: Option<F>)
where
    F: FnOnce() + Send + 'static,
{
    let title = title.to_string();
    let body = body.to_string();
    let _ = std::thread::Builder::new()
        .name("tray-update-notify".into())
        .spawn(move || {
            show_tray_notification_blocking(&title, &body, is_error, on_click);
        });
}

#[cfg(not(windows))]
pub fn show_tray_notification<F>(_title: &str, _body: &str, _is_error: bool, _on_click: Option<F>)
where
    F: FnOnce() + Send + 'static,
{
}

#[cfg(windows)]
fn encode_utf16_fixed<const N: usize>(text: &str) -> [u16; N] {
    let mut buf = [0u16; N];
    for (dst, src) in buf.iter_mut().take(N.saturating_sub(1)).zip(text.encode_utf16()) {
        *dst = src;
    }
    buf
}

#[cfg(windows)]
fn show_tray_notification_blocking<F>(title: &str, body: &str, is_error: bool, on_click: Option<F>)
where
    F: FnOnce() + Send + 'static,
{
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicU32, Ordering};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_ERROR, NIIF_INFO,
        NIM_ADD, NIM_DELETE, NIN_BALLOONHIDE, NIN_BALLOONTIMEOUT, NIN_BALLOONUSERCLICK,
        NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        GetWindowLongPtrW, KillTimer, LoadIconW, PostQuitMessage, RegisterClassW, SetTimer,
        SetWindowLongPtrW, TranslateMessage, UnregisterClassW, GWLP_USERDATA, IDI_APPLICATION,
        MSG, WM_APP, WM_LBUTTONUP, WM_TIMER, WNDCLASSW,
    };

    const WM_TRAY_CALLBACK: u32 = WM_APP + 42;
    const TIMER_AUTO_CLOSE: usize = 1;
    static NEXT_CLASS_ID: AtomicU32 = AtomicU32::new(1);

    struct NotifyContext {
        nid: NOTIFYICONDATAW,
        deleted: bool,
        on_click: Option<Box<dyn FnOnce() + Send>>,
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_TRAY_CALLBACK {
            let code = (lparam as u32) & 0xFFFF;
            if code == NIN_BALLOONUSERCLICK || code == WM_LBUTTONUP {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut NotifyContext;
                if !ptr.is_null() {
                    if !(*ptr).deleted {
                        (*ptr).deleted = true;
                        Shell_NotifyIconW(NIM_DELETE, &(*ptr).nid);
                    }
                    if let Some(cb) = (*ptr).on_click.take() {
                        cb();
                    }
                }
                PostQuitMessage(0);
                return 0;
            }
            if code == NIN_BALLOONTIMEOUT || code == NIN_BALLOONHIDE {
                PostQuitMessage(0);
                return 0;
            }
        } else if msg == WM_TIMER && wparam == TIMER_AUTO_CLOSE {
            PostQuitMessage(0);
            return 0;
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    let id = NEXT_CLASS_ID.fetch_add(1, Ordering::Relaxed);
    let class_name: Vec<u16> = format!("CoolerLcdUpdateNotify_{id}\0")
        .encode_utf16()
        .collect();

    unsafe {
        let hinstance = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        if RegisterClassW(&wc) == 0 {
            return;
        }

        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            UnregisterClassW(class_name.as_ptr(), hinstance);
            return;
        }

        // Try loading the embedded app icon (resource ID 32512 is Tauri's default), fallback to IDI_APPLICATION.
        let icon = {
            let app_icon = LoadIconW(hinstance, 32512usize as *const u16);
            if !app_icon.is_null() {
                app_icon
            } else {
                LoadIconW(std::ptr::null_mut(), IDI_APPLICATION)
            }
        };

        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 0x5452_0000 + (id & 0xFFFF);
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_INFO;
        nid.uCallbackMessage = WM_TRAY_CALLBACK;
        nid.hIcon = icon;
        nid.szTip = encode_utf16_fixed::<128>("Cooler LCD Studio");
        nid.szInfoTitle = encode_utf16_fixed::<64>(title);
        nid.szInfo = encode_utf16_fixed::<256>(body);
        nid.dwInfoFlags = if is_error { NIIF_ERROR } else { NIIF_INFO };
        nid.Anonymous.uTimeout = 15_000;

        let ctx = Box::new(NotifyContext {
            nid,
            deleted: false,
            on_click: on_click.map(|f| Box::new(f) as Box<dyn FnOnce() + Send>),
        });
        let ctx_ptr = Box::into_raw(ctx);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctx_ptr as isize);

        if Shell_NotifyIconW(NIM_ADD, &(*ctx_ptr).nid) != 0 {
            // Fallback timeout (25s) in case Windows suppresses balloon timeout events.
            SetTimer(hwnd, TIMER_AUTO_CLOSE, 25_000, None);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            KillTimer(hwnd, TIMER_AUTO_CLOSE);
            if !(*ctx_ptr).deleted {
                (*ctx_ptr).deleted = true;
                Shell_NotifyIconW(NIM_DELETE, &(*ctx_ptr).nid);
            }
        }

        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = Box::from_raw(ctx_ptr as *mut c_void as *mut NotifyContext);
        DestroyWindow(hwnd);
        UnregisterClassW(class_name.as_ptr(), hinstance);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_tags_correctly() {
        assert_eq!(parse_semver("v0.1.5"), Some((0, 1, 5)));
        assert_eq!(parse_semver("0.2.0-beta.1"), Some((0, 2, 0)));
        assert!(is_newer_version("v0.1.5", "0.1.4"));
        assert!(is_newer_version("v1.0.0", "0.9.9"));
        assert!(!is_newer_version("v0.1.4", "0.1.4"));
        assert!(!is_newer_version("v0.1.3", "0.1.4"));
    }

    #[test]
    fn restricts_download_urls_to_official_repo() {
        assert!(is_allowed_download_url(
            "https://github.com/hyena400/cooler-lcd-studio/releases/download/v0.1.5/Cooler.LCD.Studio.exe"
        ));
        assert!(!is_allowed_download_url("https://evil.example.com/app.exe"));
        assert!(!is_allowed_download_url(
            "https://objects.githubusercontent.com/other.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/hyena400/cooler-lcd-studio/releases/download/v0.1.5/readme.txt"
        ));
    }
}
