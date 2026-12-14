//! Native Keyless Weather Provider via WinHTTP + Open-Meteo.
//! When `weather_location` is `"auto"` or empty (default for fresh installs), automatically
//! detects the user's city via keyless IP geolocation so shared builds never leak any developer city.

use crate::http_client::{http_get_string, url_encode};
use celestia_protocol::ipc::{WeatherHourItem, WeatherInfo};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tracing::{info, warn};

enum WeatherCmd {
    Refresh(String),
}

pub struct WeatherManager {
    tx: Sender<WeatherCmd>,
    latest: Arc<Mutex<WeatherInfo>>,
}

impl WeatherManager {
    pub fn start(initial_location: String, notify_tx: Sender<()>) -> Self {
        let (tx, rx) = mpsc::channel::<WeatherCmd>();
        let latest = Arc::new(Mutex::new(WeatherInfo {
            location: if initial_location.trim().is_empty()
                || initial_location.eq_ignore_ascii_case("auto")
            {
                "Auto".to_string()
            } else {
                initial_location.clone()
            },
            ..Default::default()
        }));

        let latest_bg = Arc::clone(&latest);
        std::thread::spawn(move || {
            let mut city = initial_location;
            loop {
                if let Some(info_val) = fetch_open_meteo(&city) {
                    info!(
                        "Weather updated for {}: {}°C ({})",
                        info_val.location, info_val.temp_c, info_val.condition
                    );
                    *latest_bg.lock().unwrap() = info_val;
                    let _ = notify_tx.send(());
                } else {
                    warn!("Weather fetch failed for '{city}'");
                }

                // Refresh every 15 minutes or immediately on user request
                match rx.recv_timeout(Duration::from_secs(900)) {
                    Ok(WeatherCmd::Refresh(new_city)) => {
                        if !new_city.trim().is_empty() {
                            city = new_city.trim().to_string();
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        Self { tx, latest }
    }

    pub fn latest(&self) -> WeatherInfo {
        self.latest.lock().unwrap().clone()
    }

    pub fn refresh(&self, location: String) {
        let _ = self.tx.send(WeatherCmd::Refresh(location));
    }
}

fn detect_ip_location() -> Option<(f64, f64, String)> {
    // Provider 1: GeoJS (fast, HTTPS, keyless)
    if let Some(raw) = http_get_string("https://get.geojs.io/v1/ip/geo.json", 6000) {
        if let Ok(j) = serde_json::from_str::<serde_json::Value>(&raw) {
            let lat = j.get("latitude").and_then(|v| {
                v.as_f64()
                    .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            });
            let lon = j.get("longitude").and_then(|v| {
                v.as_f64()
                    .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            });
            let city = j
                .get("city")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .or_else(|| j.get("region").and_then(|v| v.as_str()))
                .or_else(|| j.get("country").and_then(|v| v.as_str()))
                .unwrap_or("Local");
            if let (Some(la), Some(lo)) = (lat, lon) {
                return Some((la, lo, city.to_string()));
            }
        }
    }
    // Provider 2: ipwho.is fallback (HTTPS, keyless)
    if let Some(raw) = http_get_string("https://ipwho.is/", 6000) {
        if let Ok(j) = serde_json::from_str::<serde_json::Value>(&raw) {
            let lat = j.get("latitude").and_then(|v| v.as_f64());
            let lon = j.get("longitude").and_then(|v| v.as_f64());
            let city = j
                .get("city")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .or_else(|| j.get("region").and_then(|v| v.as_str()))
                .unwrap_or("Local");
            if let (Some(la), Some(lo)) = (lat, lon) {
                return Some((la, lo, city.to_string()));
            }
        }
    }
    None
}

fn fetch_open_meteo(city: &str) -> Option<WeatherInfo> {
    // 1. Resolve (lat, lon, resolved_name) — auto IP geolocation when "auto"/empty, else city geocode
    let (lat, lon, resolved_name) = if city.trim().is_empty() || city.eq_ignore_ascii_case("auto") {
        detect_ip_location()?
    } else {
        let geo_url = format!(
            "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=en&format=json",
            url_encode(city)
        );
        let geo_raw = http_get_string(&geo_url, 7000)?;
        let geo_json: serde_json::Value = serde_json::from_str(&geo_raw).ok()?;
        let first = geo_json.get("results")?.as_array()?.first()?;
        let lat = first.get("latitude")?.as_f64()?;
        let lon = first.get("longitude")?.as_f64()?;
        let resolved_name = first
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(city)
            .to_string();
        (lat, lon, resolved_name)
    };

    // 2. Fetch current + hourly (2 days so late-night 23:xx still has full 6 upcoming hours!) + daily min/max forecast
    let fc_url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,relative_humidity_2m,apparent_temperature,is_day,weather_code,wind_speed_10m&hourly=temperature_2m,weather_code&daily=temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=2"
    );
    let fc_raw = http_get_string(&fc_url, 7000)?;
    let fc: serde_json::Value = serde_json::from_str(&fc_raw).ok()?;

    let cur = fc.get("current")?;
    let temp_c = cur.get("temperature_2m")?.as_f64()?.round() as i32;
    let feels_like_c = cur
        .get("apparent_temperature")
        .and_then(|v| v.as_f64())
        .unwrap_or(temp_c as f64)
        .round() as i32;
    let humidity = cur
        .get("relative_humidity_2m")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;
    let wind_kmh = cur
        .get("wind_speed_10m")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
        .round() as i32;
    let is_day = cur.get("is_day").and_then(|v| v.as_i64()).unwrap_or(1) != 0;
    let code = cur
        .get("weather_code")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let (condition, icon_kind) = wmo_code_to_meta(code, is_day);

    let min_c = fc
        .pointer("/daily/temperature_2m_min/0")
        .and_then(|v| v.as_f64())
        .unwrap_or(temp_c as f64)
        .round() as i32;
    let max_c = fc
        .pointer("/daily/temperature_2m_max/0")
        .and_then(|v| v.as_f64())
        .unwrap_or(temp_c as f64)
        .round() as i32;

    // Next 6 hours slice starting from current local hour
    let cur_hour = chrono::Local::now()
        .format("%H")
        .to_string()
        .parse::<usize>()
        .unwrap_or(0);
    let mut hourly = Vec::new();
    if let (Some(times), Some(temps), Some(codes)) = (
        fc.pointer("/hourly/time").and_then(|v| v.as_array()),
        fc.pointer("/hourly/temperature_2m")
            .and_then(|v| v.as_array()),
        fc.pointer("/hourly/weather_code")
            .and_then(|v| v.as_array()),
    ) {
        let start = cur_hour.min(times.len().saturating_sub(1));
        for i in start..(start + 6).min(times.len()) {
            let t_str = times[i]
                .as_str()
                .and_then(|s| s.split('T').nth(1))
                .unwrap_or("--:--")
                .to_string();
            let tc = temps.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0).round() as i32;
            let wc = codes.get(i).and_then(|v| v.as_i64()).unwrap_or(0);
            let hr_num = t_str
                .get(0..2)
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(12);
            let (_, hk) = wmo_code_to_meta(wc, (6..18).contains(&hr_num));
            hourly.push(WeatherHourItem {
                time_hm: t_str,
                temp_c: tc,
                icon_kind: hk.to_string(),
            });
        }
    }

    Some(WeatherInfo {
        available: true,
        location: resolved_name,
        temp_c,
        feels_like_c,
        min_c,
        max_c,
        humidity,
        wind_kmh,
        condition: condition.to_string(),
        icon_kind: icon_kind.to_string(),
        hourly,
    })
}

fn wmo_code_to_meta(code: i64, is_day: bool) -> (&'static str, &'static str) {
    match code {
        0 => (
            if is_day { "Clear Sky" } else { "Clear Night" },
            if is_day { "sunny" } else { "night" },
        ),
        1 | 2 => (
            "Partly Cloudy",
            if is_day { "partly_cloudy" } else { "night" },
        ),
        3 => ("Overcast", "cloudy"),
        45 | 48 => ("Foggy", "fog"),
        51 | 53 | 55 | 61 | 63 | 65 | 80 | 81 | 82 => ("Rain", "rain"),
        95 | 96 | 99 => ("Thunderstorm", "storm"),
        _ => ("Cloudy", "cloudy"),
    }
}
