//! Lightweight weather reader using the free Open-Meteo API (no API key required).
//! Polls at most once every 15 minutes, and does nothing when no city is configured.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct WeatherReading {
    pub temp_c: f32,
    pub code: i32,
    pub summary: String,
}

const REFRESH_INTERVAL: Duration = Duration::from_secs(15 * 60);

pub struct WeatherReader {
    city: String,
    last_fetch: Option<Instant>,
    inflight: Arc<std::sync::atomic::AtomicBool>,
    latest: Arc<Mutex<Option<WeatherReading>>>,
}

impl Default for WeatherReader {
    fn default() -> Self {
        Self::new()
    }
}

impl WeatherReader {
    pub fn new() -> Self {
        Self {
            city: String::new(),
            last_fetch: None,
            inflight: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            latest: Arc::new(Mutex::new(None)),
        }
    }

    pub fn sample(&mut self, city: &str) -> Option<WeatherReading> {
        let trimmed = city.trim();
        if trimmed.is_empty() {
            return None;
        }
        let city_changed = !self.city.eq_ignore_ascii_case(trimmed);
        if city_changed {
            self.city = trimmed.to_string();
            self.last_fetch = None;
            // A response for the old city may still arrive on the worker thread.
            self.latest = Arc::new(Mutex::new(None));
        }

        let interval = if self.latest.lock().is_ok_and(|s| s.is_some()) {
            REFRESH_INTERVAL
        } else {
            Duration::from_secs(60)
        };
        let needs_fetch = self.last_fetch.is_none_or(|t| t.elapsed() >= interval);
        if needs_fetch
            && self
                .inflight
                .compare_exchange(
                    false,
                    true,
                    std::sync::atomic::Ordering::SeqCst,
                    std::sync::atomic::Ordering::SeqCst,
                )
                .is_ok()
        {
            self.last_fetch = Some(Instant::now());
            let query = self.city.clone();
            let inflight = Arc::clone(&self.inflight);
            let latest = Arc::clone(&self.latest);
            std::thread::spawn(move || {
                let res = fetch_open_meteo(&query);
                if let Some(reading) = res {
                    if let Ok(mut slot) = latest.lock() {
                        *slot = Some(reading);
                    }
                }
                inflight.store(false, std::sync::atomic::Ordering::SeqCst);
            });
        }

        self.latest.lock().ok().and_then(|slot| slot.clone())
    }
}

#[cfg(windows)]
fn fetch_open_meteo(city: &str) -> Option<WeatherReading> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = r#"
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$city = [Uri]::EscapeDataString($env:WEATHER_CITY)
$geo = Invoke-RestMethod -Uri "https://geocoding-api.open-meteo.com/v1/search?name=$city&count=1&language=ru&format=json" -TimeoutSec 8
if (-not $geo.results -or $geo.results.Count -eq 0) { exit 1 }
$lat = $geo.results[0].latitude
$lon = $geo.results[0].longitude
$w = Invoke-RestMethod -Uri "https://api.open-meteo.com/v1/forecast?latitude=$lat&longitude=$lon&current=temperature_2m,weather_code&timezone=auto" -TimeoutSec 8
$out = [ordered]@{
  temp = [double]$w.current.temperature_2m
  code = [int]$w.current.weather_code
}
$out | ConvertTo-Json -Compress
"#;

    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            script,
        ])
        .env("WEATHER_CITY", city)
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let raw = String::from_utf8_lossy(&output.stdout);
    let val: serde_json::Value =
        serde_json::from_str(raw.trim().trim_start_matches('\u{feff}')).ok()?;
    let temp = val.get("temp")?.as_f64()? as f32;
    let code = val.get("code")?.as_i64().unwrap_or(0) as i32;
    let summary = format!("{}°C", temp.round() as i32);
    Some(WeatherReading {
        temp_c: temp,
        code,
        summary,
    })
}

#[cfg(not(windows))]
fn fetch_open_meteo(_city: &str) -> Option<WeatherReading> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_city_response_cannot_replace_the_new_forecast() {
        let mut reader = WeatherReader::new();
        reader.city = "London".into();
        reader
            .inflight
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let old = Arc::clone(&reader.latest);
        assert!(reader.sample("Paris").is_none());
        *old.lock().unwrap() = Some(WeatherReading {
            temp_c: 5.,
            code: 1,
            summary: "5°C".into(),
        });
        assert!(reader.sample("Paris").is_none());
        assert!(reader.sample("").is_none());
    }
}
