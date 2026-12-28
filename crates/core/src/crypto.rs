//! Personalized Crypto Price & Chart Tracker (ported natively from user's YASB CryptoWidget).
//!
//! - Single batched CoinGecko request for all coins in both IDR & USD + 24h change
//! - Supports adding/removing ANY coin live by name, symbol, or CoinGecko ID (persisted in config.toml)
//! - On-demand CoinGecko market_chart (1D / 7D / 30D / 1Y) with in-memory caching

use crate::http_client::{http_get_string, url_encode};
use celestia_protocol::ipc::{CryptoCoinItem, CryptoInfo};
use std::collections::HashMap;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tracing::{info, warn};

fn coin_meta(id: &str) -> (&'static str, &'static str) {
    match id {
        "bitcoin" => ("BTC", "Bitcoin"),
        "litecoin" => ("LTC", "Litecoin"),
        "binancecoin" => ("BNB", "BNB"),
        "ripple" => ("XRP", "XRP"),
        "tether" => ("USDT", "Tether"),
        "ethereum" => ("ETH", "Ethereum"),
        "solana" => ("SOL", "Solana"),
        "dogecoin" => ("DOGE", "Dogecoin"),
        "cardano" => ("ADA", "Cardano"),
        "the-open-network" => ("TON", "Toncoin"),
        "tron" => ("TRX", "TRON"),
        "avalanche-2" => ("AVAX", "Avalanche"),
        "chainlink" => ("LINK", "Chainlink"),
        "polkadot" => ("DOT", "Polkadot"),
        "shiba-inu" => ("SHIB", "Shiba Inu"),
        "pepe" => ("PEPE", "Pepe"),
        "sui" => ("SUI", "Sui"),
        "usd-coin" => ("USDC", "USD Coin"),
        "polygon-ecosystem-token" => ("POL", "Polygon"),
        _ => ("COIN", "Crypto"),
    }
}

/// Resolves user-typed name/symbol (e.g. "SOL", "solana", "Ethereum", "pepe") into a valid CoinGecko ID.
pub fn resolve_coin_id(raw_input: &str) -> Option<String> {
    let clean = raw_input.trim().to_ascii_lowercase();
    if clean.is_empty() {
        return None;
    }
    let known = match clean.as_str() {
        "btc" | "bitcoin" => Some("bitcoin"),
        "eth" | "ethereum" => Some("ethereum"),
        "ltc" | "litecoin" => Some("litecoin"),
        "bnb" | "binance" | "binancecoin" => Some("binancecoin"),
        "xrp" | "ripple" => Some("ripple"),
        "usdt" | "tether" => Some("tether"),
        "usdc" | "usd-coin" => Some("usd-coin"),
        "sol" | "solana" => Some("solana"),
        "doge" | "dogecoin" => Some("dogecoin"),
        "ada" | "cardano" => Some("cardano"),
        "ton" | "toncoin" | "the-open-network" => Some("the-open-network"),
        "trx" | "tron" => Some("tron"),
        "avax" | "avalanche" | "avalanche-2" => Some("avalanche-2"),
        "link" | "chainlink" => Some("chainlink"),
        "dot" | "polkadot" => Some("polkadot"),
        "shib" | "shiba" | "shiba-inu" => Some("shiba-inu"),
        "pepe" => Some("pepe"),
        "sui" => Some("sui"),
        "matic" | "pol" | "polygon" => Some("polygon-ecosystem-token"),
        _ => None,
    };
    if let Some(id) = known {
        return Some(id.to_string());
    }

    // Fallback: live CoinGecko search by name or ticker
    let url = format!(
        "https://api.coingecko.com/api/v3/search?query={}",
        url_encode(&clean)
    );
    if let Some(raw) = http_get_string(&url, 6000) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(arr) = val.get("coins").and_then(|v| v.as_array()) {
                if let Some(first_id) = arr
                    .first()
                    .and_then(|c| c.get("id"))
                    .and_then(|v| v.as_str())
                {
                    return Some(first_id.to_string());
                }
            }
        }
    }

    // Last resort: use slugified input directly
    Some(clean.replace(' ', "-"))
}

enum CryptoCmd {
    RefreshPrices,
    UpdateCoins(Vec<String>),
    FetchChart {
        coin_id: String,
        currency: String,
        days: u32,
    },
}

pub struct CryptoManager {
    tx: Sender<CryptoCmd>,
    state: Arc<Mutex<CryptoInfo>>,
}

impl CryptoManager {
    pub fn start(coins: Vec<String>, initial_currency: String, notify_tx: Sender<()>) -> Self {
        let (tx, rx) = mpsc::channel::<CryptoCmd>();
        let mut coin_list = if coins.is_empty() {
            vec![
                "bitcoin".into(),
                "litecoin".into(),
                "binancecoin".into(),
                "ripple".into(),
                "tether".into(),
            ]
        } else {
            coins
        };
        let currency = if initial_currency.eq_ignore_ascii_case("usd") {
            "usd".to_string()
        } else {
            "idr".to_string()
        };

        let state = Arc::new(Mutex::new(CryptoInfo {
            available: false,
            currency: currency.clone(),
            selected_index: 0,
            updated_hm: String::new(),
            coins: Vec::new(),
            chart_coin_id: coin_list[0].clone(),
            chart_days: 1,
            chart_points: Vec::new(),
            chart_timestamps: Vec::new(),
            chart_volumes: Vec::new(),
        }));

        let st_bg = Arc::clone(&state);
        std::thread::spawn(move || {
            let mut chart_cache: HashMap<(String, String, u32), (Vec<f64>, Vec<i64>, Vec<f64>)> =
                HashMap::new();

            if let Some(fetched) = fetch_coingecko_prices(&coin_list) {
                info!("Crypto prices loaded for {} coins", fetched.len());
                let mut g = st_bg.lock().unwrap();
                g.available = true;
                g.coins = fetched;
                g.updated_hm = chrono::Local::now().format("%H:%M").to_string();
                let _ = notify_tx.send(());
            }

            loop {
                match rx.recv_timeout(Duration::from_secs(60)) {
                    Ok(CryptoCmd::RefreshPrices) | Err(mpsc::RecvTimeoutError::Timeout) => {
                        if let Some(fetched) = fetch_coingecko_prices(&coin_list) {
                            let mut g = st_bg.lock().unwrap();
                            g.available = true;
                            g.coins = fetched;
                            if g.selected_index >= g.coins.len() && !g.coins.is_empty() {
                                g.selected_index = 0;
                            }
                            g.updated_hm = chrono::Local::now().format("%H:%M").to_string();
                            let _ = notify_tx.send(());
                        }
                    }
                    Ok(CryptoCmd::UpdateCoins(new_coins)) => {
                        if !new_coins.is_empty() {
                            coin_list = new_coins;
                            if let Some(fetched) = fetch_coingecko_prices(&coin_list) {
                                let mut g = st_bg.lock().unwrap();
                                g.available = true;
                                g.coins = fetched;
                                if g.selected_index >= g.coins.len() {
                                    g.selected_index = 0;
                                }
                                g.updated_hm = chrono::Local::now().format("%H:%M").to_string();
                                let _ = notify_tx.send(());
                            }
                        }
                    }
                    Ok(CryptoCmd::FetchChart {
                        coin_id,
                        currency,
                        days,
                    }) => {
                        let key = (coin_id.clone(), currency.clone(), days);
                        let pts = if let Some(cached) = chart_cache.get(&key) {
                            Some(cached.clone())
                        } else {
                            let fetched = fetch_coingecko_chart(&coin_id, &currency, days);
                            if let Some(ref p) = fetched {
                                chart_cache.insert(key, p.clone());
                            }
                            fetched
                        };
                        if let Some((points, timestamps, volumes)) = pts {
                            let mut g = st_bg.lock().unwrap();
                            g.chart_coin_id = coin_id;
                            g.chart_days = days;
                            g.chart_points = points;
                            g.chart_timestamps = timestamps;
                            g.chart_volumes = volumes;
                            let _ = notify_tx.send(());
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        Self { tx, state }
    }

    pub fn latest(&self) -> CryptoInfo {
        self.state.lock().unwrap().clone()
    }

    pub fn set_coins(&self, coins: Vec<String>) {
        let _ = self.tx.send(CryptoCmd::UpdateCoins(coins));
    }

    pub fn cycle_coin(&self, delta: i32) {
        let mut g = self.state.lock().unwrap();
        let len = g.coins.len();
        if len == 0 {
            return;
        }
        let next = ((g.selected_index as i32) + delta).rem_euclid(len as i32) as usize;
        g.selected_index = next;
        let cid = g.coins[next].id.clone();
        let cur = g.currency.clone();
        let days = g.chart_days;
        drop(g);
        let _ = self.tx.send(CryptoCmd::FetchChart {
            coin_id: cid,
            currency: cur,
            days,
        });
    }

    pub fn select_coin(&self, index: usize) {
        let mut g = self.state.lock().unwrap();
        if index < g.coins.len() {
            g.selected_index = index;
            let cid = g.coins[index].id.clone();
            let cur = g.currency.clone();
            let days = g.chart_days;
            drop(g);
            let _ = self.tx.send(CryptoCmd::FetchChart {
                coin_id: cid,
                currency: cur,
                days,
            });
        }
    }

    pub fn toggle_currency(&self) -> String {
        let mut g = self.state.lock().unwrap();
        g.currency = if g.currency == "idr" {
            "usd".into()
        } else {
            "idr".into()
        };
        let cur = g.currency.clone();
        let cid = g
            .coins
            .get(g.selected_index)
            .map(|c| c.id.clone())
            .unwrap_or_else(|| g.chart_coin_id.clone());
        let days = g.chart_days;
        drop(g);
        let _ = self.tx.send(CryptoCmd::FetchChart {
            coin_id: cid,
            currency: cur.clone(),
            days,
        });
        cur
    }

    pub fn request_chart(&self, coin_id: String, days: u32) {
        let cur = self.state.lock().unwrap().currency.clone();
        let _ = self.tx.send(CryptoCmd::FetchChart {
            coin_id,
            currency: cur,
            days,
        });
    }

    pub fn refresh(&self) {
        let _ = self.tx.send(CryptoCmd::RefreshPrices);
    }
}

fn fetch_coingecko_prices(coins: &[String]) -> Option<Vec<CryptoCoinItem>> {
    let ids = coins.join(",");
    let url = format!(
        "https://api.coingecko.com/api/v3/simple/price?ids={ids}&vs_currencies=idr,usd&include_24hr_change=true"
    );
    let raw = http_get_string(&url, 8000)?;
    let map: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let obj = map.as_object()?;

    let mut out = Vec::new();
    for id in coins {
        let Some(entry) = obj.get(id) else {
            continue;
        };
        let price_idr = entry.get("idr").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let price_usd = entry.get("usd").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let change_24h = entry
            .get("usd_24h_change")
            .or_else(|| entry.get("idr_24h_change"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);

        let (sym_def, name_def) = coin_meta(id);
        let symbol = if sym_def == "COIN" {
            id.split('-')
                .next()
                .unwrap_or(id)
                .chars()
                .take(5)
                .collect::<String>()
                .to_ascii_uppercase()
        } else {
            sym_def.to_string()
        };
        let name = if sym_def == "COIN" {
            let mut c = id.chars();
            match c.next() {
                Some(f) => format!("{}{}", f.to_uppercase(), c.as_str()),
                None => id.clone(),
            }
        } else {
            name_def.to_string()
        };

        out.push(CryptoCoinItem {
            id: id.clone(),
            symbol,
            name,
            price_idr,
            price_usd,
            change_24h,
        });
    }

    if out.is_empty() {
        warn!("CoinGecko returned empty coin prices");
        None
    } else {
        Some(out)
    }
}

fn fetch_coingecko_chart(
    coin_id: &str,
    currency: &str,
    days: u32,
) -> Option<(Vec<f64>, Vec<i64>, Vec<f64>)> {
    let url = format!(
        "https://api.coingecko.com/api/v3/coins/{coin_id}/market_chart?vs_currency={currency}&days={days}"
    );
    let raw = http_get_string(&url, 8000)?;
    let json: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let arr = json.get("prices")?.as_array()?;
    if arr.is_empty() {
        return None;
    }
    let vol_arr = json.get("total_volumes").and_then(|v| v.as_array());

    let step = (arr.len() as f64 / 72.0).max(1.0);
    let mut pts = Vec::with_capacity(76);
    let mut ts = Vec::with_capacity(76);
    let mut vols = Vec::with_capacity(76);
    let mut idx = 0.0f64;
    while (idx as usize) < arr.len() {
        let i = idx as usize;
        let t = arr[i].get(0).and_then(|v| v.as_f64()).unwrap_or(0.0) as i64;
        if let Some(price) = arr[i].get(1).and_then(|v| v.as_f64()) {
            let vol = vol_arr
                .and_then(|va| va.get(i))
                .and_then(|v| v.get(1))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            pts.push(price);
            ts.push(t);
            vols.push(vol);
        }
        idx += step;
    }
    if let Some(last_entry) = arr.last() {
        let lt = last_entry.get(0).and_then(|v| v.as_f64()).unwrap_or(0.0) as i64;
        if let Some(last) = last_entry.get(1).and_then(|v| v.as_f64()) {
            if ts.last().copied() != Some(lt) {
                let lv = vol_arr
                    .and_then(|va| va.last())
                    .and_then(|v| v.get(1))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                pts.push(last);
                ts.push(lt);
                vols.push(lv);
            }
        }
    }
    Some((pts, ts, vols))
}
