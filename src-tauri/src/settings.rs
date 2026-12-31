use crate::assistant::Choice;
use crate::lights::{Lights, rgb};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

/// The names in styles.css. The light ones come last.
const THEMES: [&str; 19] = ["snow", "dark", "midnight", "ember", "reef", "neon", "mono", "nebula", "galaxy", "hole", "eclipse", "planet", "polar", "warp", "wave", "own", "light", "sakura", "own-light"];

pub const LANGUAGES: [&str; 3] = ["en", "pl", "ru"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// One of LANGUAGES. The page translates everything it shows.
    pub language: String,
    pub theme: String,
    /// The sections and the window buttons stand on the right.
    pub right_side: bool,
    /// The three light colours of the user's own theme, as #rrggbb.
    pub glows: [String; 3],
    pub lights: Lights,
    /// Stay by the clock when the window closes, if the lights only move with the app.
    pub keep_lights: bool,
    /// Latitude and longitude the user picked on the map. Never found out by itself.
    pub home: Option<(f64, f64)>,
    pub refresh_ms: u64,
    pub retention_days: u32,
    pub currency: String,
    /// Cryptocurrencies with the user's star, by CoinGecko's names for them.
    pub coins: Vec<String>,
    /// Who answers on the Assistant page.
    pub ask: Choice,
    /// The user asked for Core Temp to come and go with the app.
    pub start_core_temp: bool,
    /// Scan the home network while the Devices page is open.
    pub auto_scan: bool,
    /// Ask GitHub for a newer version when the window opens, and every few hours after that.
    pub check_updates: bool,
    /// Load the news after the start and every hour, also when no page with news is open.
    pub auto_news: bool,
    /// None until the user enters one: no tariff is assumed.
    pub price_per_kwh: Option<f64>,
    pub base_watts: f64,
    pub psu_efficiency: f64,
    pub plug_address: String,
    pub warn_cpu_pct: f64,
    pub warn_ram_pct: f64,
    pub warn_cpu_temp: f64,
    pub warn_gpu_temp: f64,
    pub warn_disk_pct: f64,
    pub warn_total_watts: f64,
    /// A soft chime when a limit is passed.
    pub warn_sound: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "en".into(),
            theme: "dark".into(),
            right_side: false,
            glows: ["#ff3d81", "#7a3cff", "#00b3ff"].map(Into::into),
            lights: Lights::default(),
            keep_lights: true,
            home: None,
            refresh_ms: 1000,
            retention_days: 30,
            currency: "PLN".into(),
            coins: vec![],
            ask: Choice::default(),
            start_core_temp: true,
            auto_scan: true,
            check_updates: true,
            auto_news: true,
            price_per_kwh: None,
            base_watts: 35.0,
            psu_efficiency: 0.88,
            plug_address: String::new(),
            warn_cpu_pct: 95.0,
            warn_ram_pct: 90.0,
            warn_cpu_temp: 90.0,
            warn_gpu_temp: 83.0,
            warn_disk_pct: 90.0,
            warn_total_watts: 400.0,
            warn_sound: true,
        }
    }
}

impl Settings {
    pub fn is_light(&self) -> bool {
        ["light", "sakura", "own-light"].contains(&self.theme.as_str())
    }

    pub fn validate(&self) -> Result<(), String> {
        let within = |v: f64, lo: f64, hi: f64, name: &str| {
            if v.is_finite() && (lo..=hi).contains(&v) {
                Ok(())
            } else {
                Err(format!("{name} must be between {lo} and {hi}"))
            }
        };
        if !LANGUAGES.contains(&self.language.as_str()) {
            return Err("There is no such language".into());
        }
        if !THEMES.contains(&self.theme.as_str()) {
            return Err("There is no theme with that name".into());
        }
        // These end up in the page's style, so nothing but a plain colour may pass.
        if !self.glows.iter().all(|c| rgb(c).is_some()) {
            return Err("A colour must look like #7a3cff".into());
        }
        self.lights.validate()?;
        self.ask.validate()?;
        if let Some((lat, lon)) = self.home {
            within(lat, -90.0, 90.0, "Latitude")?;
            within(lon, -180.0, 180.0, "Longitude")?;
        }
        if !["PLN", "EUR", "USD"].contains(&self.currency.as_str()) {
            return Err("Currency must be PLN, EUR or USD".into());
        }
        if self.coins.len() > 100 || self.coins.iter().any(|c| c.is_empty() || c.len() > 120) {
            return Err("At most 100 coins can have a star".into());
        }
        within(self.refresh_ms as f64, 500.0, 5000.0, "Refresh interval (ms)")?;
        within(self.retention_days as f64, 1.0, 365.0, "History length (days)")?;
        if let Some(p) = self.price_per_kwh {
            within(p, 0.0, 100.0, "Electricity price")?;
        }
        within(self.base_watts, 0.0, 500.0, "Allowance for other parts (W)")?;
        // Checked in percent, the unit the settings page shows.
        within(self.psu_efficiency * 100.0, 50.0, 100.0, "Power supply efficiency (%)")?;
        within(self.warn_cpu_pct, 1.0, 100.0, "CPU warning (%)")?;
        within(self.warn_ram_pct, 1.0, 100.0, "Memory warning (%)")?;
        within(self.warn_cpu_temp, 30.0, 110.0, "CPU temperature warning (°C)")?;
        within(self.warn_gpu_temp, 30.0, 110.0, "GPU temperature warning (°C)")?;
        within(self.warn_disk_pct, 1.0, 100.0, "Drive space warning (%)")?;
        within(self.warn_total_watts, 10.0, 3000.0, "Power warning (W)")?;
        if !self.plug_address.is_empty() {
            local_address(&self.plug_address)?;
        }
        Ok(())
    }
}

/// Only a plain address on the user's own network, so the app can never be pointed at the internet.
pub fn local_address(text: &str) -> Result<SocketAddr, String> {
    let addr: SocketAddr = text
        .parse()
        .or_else(|_| text.parse().map(|ip| SocketAddr::new(ip, 80)))
        .map_err(|_| "Enter the plug's IP address, for example 192.168.1.50".to_string())?;
    let local = match addr {
        SocketAddr::V4(a) => a.ip().is_private(),
        SocketAddr::V6(a) => a.ip().is_unique_local(),
    };
    if local { Ok(addr) } else { Err("The plug must be on your home network (192.168.x.x, 10.x.x.x or 172.16-31.x.x)".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_assume_no_price() {
        Settings::default().validate().unwrap();
        assert_eq!(Settings::default().price_per_kwh, None);
    }

    #[test]
    fn nonsense_is_rejected() {
        let bad: [fn(&mut Settings); 15] = [
            |s| s.ask.claude = "claude-1".into(),
            |s| s.language = "xx".into(),
            |s| s.lights.light.speed = 11,
            |s| s.glows[0] = "red".into(),
            |s| s.glows[1] = "#12345;".into(),
            |s| s.glows[2] = "#ąąą".into(),
            |s| s.theme = "pink".into(),
            |s| s.home = Some((91.0, 0.0)),
            |s| s.psu_efficiency = 0.0,
            |s| s.price_per_kwh = Some(-1.0),
            |s| s.base_watts = f64::NAN,
            |s| s.refresh_ms = 1,
            |s| s.currency = "GBP".into(),
            |s| s.coins = vec![String::new()],
            |s| s.plug_address = "8.8.8.8".into(),
        ];
        for change in bad {
            let mut s = Settings::default();
            change(&mut s);
            assert!(s.validate().is_err(), "{s:?}");
        }
    }

    #[test]
    fn plug_address_must_be_a_private_ip() {
        assert_eq!(local_address("192.168.1.50").unwrap().to_string(), "192.168.1.50:80");
        assert_eq!(local_address("10.0.0.2:8080").unwrap().port(), 8080);
        for bad in ["1.1.1.1", "example.com", "192.168.1.5/admin", "http://192.168.1.5", "127.0.0.1", ""] {
            assert!(local_address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn settings_from_an_older_version_still_load() {
        let s: Settings = serde_json::from_str(r#"{"theme":"light"}"#).unwrap();
        assert_eq!((s.theme.as_str(), s.refresh_ms), ("light", 1000));
    }
}
