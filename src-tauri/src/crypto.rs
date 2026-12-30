//! Prices of cryptocurrencies from CoinGecko's free service. It is asked only while the page is open, and only for what the page
//! shows. Nothing here can buy or sell anything.
use crate::world::fetch_json;
use crate::{Shared, lock};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const HOME: &str = "https://api.coingecko.com/api/v3";
/// How many coins one page has.
const PAGE: u32 = 100;
/// The only place logos may come from. The page's own rules in tauri.conf.json allow no other either.
const LOGOS: &str = "https://coin-images.coingecko.com/";

#[derive(Clone, Serialize)]
pub struct Answer {
    /// When it was read, in milliseconds.
    at: i64,
    data: Value,
    /// Why the newest try failed. The data is then the last good one.
    problem: Option<String>,
}

struct Kept {
    answer: Answer,
    next: Instant,
}
static KEPT: LazyLock<Mutex<HashMap<String, Kept>>> = LazyLock::new(Mutex::default);

/// The service allows only a few questions a minute, so an answer is used again for a while.
fn ask(path: &str, fresh: Duration, read: fn(&Value) -> Option<Value>) -> Result<Answer, String> {
    if let Some(k) = lock(&KEPT).get(path).filter(|k| k.next > Instant::now()) {
        return Ok(k.answer.clone());
    }
    let new = fetch_json(&format!("{HOME}{path}")).and_then(|v| read(&v).ok_or("The source sent something unreadable".into()));
    let mut kept = lock(&KEPT);
    match new {
        Ok(data) => {
            // Only the last pages someone looked at matter.
            if kept.len() > 60 {
                kept.retain(|_, k| k.next > Instant::now());
            }
            let answer = Answer { at: chrono::Utc::now().timestamp_millis(), data, problem: None };
            kept.insert(path.into(), Kept { answer: answer.clone(), next: Instant::now() + fresh });
            Ok(answer)
        }
        Err(e) => {
            let k = kept.get_mut(path).ok_or(e.clone())?;
            // Asking at once again would only keep the limit reached.
            k.next = Instant::now() + Duration::from_secs(30);
            k.answer.problem = Some(e);
            Ok(k.answer.clone())
        }
    }
}

fn coins(v: &Value) -> Option<Value> {
    let one = |c: &Value| {
        let week = c["sparkline_in_7d"]["price"].as_array();
        json!({
            "id": c["id"], "symbol": c["symbol"], "name": c["name"], "rank": c["market_cap_rank"], "price": c["current_price"], "cap": c["market_cap"], "volume": c["total_volume"],
            "hour": c["price_change_percentage_1h_in_currency"], "day": c["price_change_percentage_24h_in_currency"], "week": c["price_change_percentage_7d_in_currency"],
            "high": c["high_24h"], "low": c["low_24h"], "best": c["ath"], "best_at": c["ath_date"], "supply": c["circulating_supply"], "most": c["max_supply"],
            "logo": c["image"].as_str().filter(|u| u.starts_with(LOGOS)).map(|u| u.replacen("/large/", "/small/", 1)),
            // 168 hours, of which every fourth is enough for a line this small.
            "line": week.map(|w| w.iter().step_by(4).chain(w.last()).cloned().collect::<Vec<_>>()),
        })
    };
    Some(v.as_array()?.iter().map(one).collect())
}

fn valid(id: &str) -> bool {
    (1..=120).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn markets(currency: &str, what: &str) -> String {
    format!("/coins/markets?vs_currency={currency}&order=market_cap_desc&per_page={PAGE}&sparkline=true&price_change_percentage=1h,24h,7d{what}")
}

fn of(currency: &str, ids: &[String]) -> Result<Answer, String> {
    let ids: Vec<_> = ids.iter().filter(|id| valid(id)).take(PAGE as usize).map(String::as_str).collect();
    if ids.is_empty() {
        return Ok(Answer { at: chrono::Utc::now().timestamp_millis(), data: json!([]), problem: None });
    }
    ask(&markets(currency, &format!("&ids={}", ids.join(","))), Duration::from_secs(60), coins)
}

fn currency(core: &Shared) -> String {
    lock(&core.settings).currency.to_lowercase()
}

/// Everything that is searched for becomes part of an address, so only letters and digits stay as they are.
fn escaped(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[tauri::command(async)]
pub fn get_coins(core: Shared, page: u32) -> Result<Answer, String> {
    ask(&markets(&currency(&core), &format!("&page={}", page.clamp(1, 1000))), Duration::from_secs(60), coins)
}

#[tauri::command(async)]
pub fn get_coins_of(core: Shared, ids: Vec<String>) -> Result<Answer, String> {
    of(&currency(&core), &ids)
}

#[tauri::command(async)]
pub fn find_coins(core: Shared, text: String) -> Result<Answer, String> {
    let text: String = text.trim().to_lowercase().chars().take(40).collect();
    let found = ask(&format!("/search?query={}", escaped(&text)), Duration::from_secs(3600), |v| Some(v["coins"].as_array()?.iter().take(50).map(|c| c["id"].clone()).collect()))?;
    let ids: Vec<String> = serde_json::from_value(found.data).unwrap_or_default();
    of(&currency(&core), &ids)
}

/// The price over the last days, at most a year.
#[tauri::command(async)]
pub fn get_coin_days(core: Shared, id: String, days: u32) -> Result<Answer, String> {
    if !valid(&id) || ![1, 7, 30, 90, 365].contains(&days) {
        return Err("There is no such coin".into());
    }
    let path = format!("/coins/{id}/market_chart?vs_currency={}&days={days}", currency(&core));
    ask(&path, Duration::from_secs(if days == 1 { 120 } else { 900 }), |v| {
        let all = v["prices"].as_array()?;
        // More points than the chart has dots across help nobody.
        Some(all.iter().step_by(all.len().div_ceil(400).max(1)).chain(all.last()).cloned().collect())
    })
}

#[tauri::command(async)]
pub fn get_coin_market(core: Shared) -> Result<Answer, String> {
    let mut a = ask("/global", Duration::from_secs(300), |v| Some(v["data"].as_object()?.clone().into()))?;
    let c = currency(&core);
    a.data = json!({
        "coins": a.data["active_cryptocurrencies"], "cap": a.data["total_market_cap"][&c], "volume": a.data["total_volume"][&c],
        "change": a.data["market_cap_change_percentage_24h_usd"], "bitcoin": a.data["market_cap_percentage"]["btc"], "ether": a.data["market_cap_percentage"]["eth"],
    });
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_stays_a_word_in_the_address() {
        assert_eq!(escaped("a b&c=ł"), "a%20b%26c%3D%C5%82");
        assert!(valid("usd-coin") && valid("0x_token.2") && !valid("") && !valid("a/b") && !valid("a&b") && !valid("a,b"));
    }

    #[test]
    fn a_coin_keeps_what_the_page_shows() {
        let week: Vec<_> = (0..168).collect();
        let c = coins(&json!([{ "id": "bitcoin", "image": "https://coin-images.coingecko.com/coins/images/1/large/bitcoin.png?1", "current_price": 5.5, "sparkline_in_7d": { "price": week } }, { "id": "new", "image": "https://elsewhere.example/large/a.png", "current_price": null }])).unwrap();
        assert_eq!((c[0]["price"].as_f64(), c[0]["line"].as_array().unwrap().len(), c[0]["line"][42].as_i64()), (Some(5.5), 43, Some(167)));
        assert_eq!((c[0]["logo"].as_str(), c[1]["logo"].as_str()), (Some("https://coin-images.coingecko.com/coins/images/1/small/bitcoin.png?1"), None));
        assert!(c[1]["price"].is_null() && c[1]["line"].is_null());
        assert!(coins(&json!({ "error": "limit" })).is_none());
    }
}
