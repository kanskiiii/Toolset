//! OpenWorld: public data about the world. Each source is contacted only while its layer is on, or for a country
//! or network the user picked. Requests hold only that choice, never anything about this PC or its connections.
use crate::geo::{self, Place, Problem};
use crate::planes::{Plane, Planes};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;
use std::net::IpAddr;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Country code, country, capital, longitude, latitude. From the World Bank's country list (CC BY 4.0).
type Capital = (String, String, String, f64, f64);
static CAPITALS: LazyLock<Vec<Capital>> = LazyLock::new(|| serde_json::from_str(include_str!("capitals.json")).unwrap_or_default());

#[derive(Clone, Debug, Serialize)]
pub struct Layer {
    /// When the source made this data, or when it was fetched if the source doesn't say.
    pub at: i64,
    pub items: Value,
    /// Why the newest try failed. The items are then the last good ones, or empty.
    pub problem: Option<String>,
}

#[derive(Default)]
struct Slot {
    layer: Option<Layer>,
    next: Option<Instant>,
}

pub struct World {
    planes: Planes,
    slots: Mutex<HashMap<String, Arc<Mutex<Slot>>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn fetch(url: &str) -> Result<Vec<u8>, String> {
    const MOST: u64 = 32 << 20;
    let (body, _) = geo::open(url, 40).map_err(|e| match e {
        Problem::Missing => "The source has nothing for this".to_string(),
        Problem::Other(e) if e.contains("429") => "The source's free limit is reached. It will be tried again later".into(),
        Problem::Other(e) if e.contains("status") => format!("The source has a problem. {e}"),
        Problem::Other(_) => "Can't be reached now. It will be tried again".into(),
    })?;
    let mut out = Vec::new();
    body.take(MOST + 1).read_to_end(&mut out).map_err(|e| format!("The download stopped: {e}"))?;
    if out.len() as u64 > MOST { Err("The answer is larger than expected".into()) } else { Ok(out) }
}

pub fn fetch_json(url: &str) -> Result<Value, String> {
    serde_json::from_slice(&fetch(url)?).map_err(|_| "The source sent something unreadable".to_string())
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn time(v: &Value) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(v.as_str()?).ok().map(|t| t.timestamp_millis())
}

/// Longitude and latitude, only when they are real ones.
fn spot(lon: &Value, lat: &Value) -> Option<(f64, f64)> {
    let (lon, lat) = (lon.as_f64()?, lat.as_f64()?);
    ((-180.0..=180.0).contains(&lon) && (-90.0..=90.0).contains(&lat)).then_some((lon, lat))
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

fn aircraft(v: &Value, about: impl FnOnce(&HashSet<String>) -> Option<HashMap<String, Plane>>) -> Option<(i64, Value)> {
    let at = v["time"].as_i64()? * 1000;
    let known = about(&list(&v["states"]).filter_map(|s| Some(s[0].as_str()?.to_string())).collect());
    let items = list(&v["states"]).filter_map(|s| {
        let plane = known.as_ref().map(|k| k.get(s[0].as_str().unwrap_or("")).cloned().unwrap_or_default());
        let (lon, lat) = spot(&s[5], &s[6])?;
        Some(json!({
            "id": s[0], "name": s[1].as_str().map(str::trim).filter(|n| !n.is_empty()), "country": s[2], "lon": lon, "lat": lat,
            // The height from pressure is what pilots and controllers use. The satellite one fills in when it is missing.
            "height": s[7].as_f64().or(s[13].as_f64()), "ground": s[8], "speed": s[9], "track": s[10], "climb": s[11],
            "t": s[3].as_i64().or(s[4].as_i64()).map(|t| t * 1000),
            "plane": plane.as_ref().and_then(|p| p.kind.as_ref()), "sign": plane.as_ref().and_then(|p| p.sign.as_ref()), "military": plane.as_ref().map(|p| p.military),
        }))
    });
    Some((at, items.collect()))
}

fn ships(places: &Value, about: &Value, now: i64) -> Option<(i64, Value)> {
    let known: HashMap<i64, &Value> = list(about).filter_map(|v| Some((v["mmsi"].as_i64()?, v))).collect();
    let at = time(&places["dataUpdatedTime"])?;
    let items = list(&places["features"]).filter_map(|f| {
        let (p, c) = (&f["properties"], &f["geometry"]["coordinates"]);
        let ((lon, lat), id, t) = (spot(&c[0], &c[1])?, p["mmsi"].as_i64()?, p["timestampExternal"].as_i64()?);
        // The list also holds ships that were last heard long ago.
        if now - t > 3_600_000 {
            return None;
        }
        let text = |k: &str| known.get(&id).and_then(|v| v[k].as_str()).map(str::trim).filter(|s| !s.is_empty());
        // In this system 102.3 knots, 360 degrees and heading 511 mean "not known".
        Some(json!({
            "id": id, "name": text("name"), "to": text("destination"), "type": known.get(&id).map(|v| &v["shipType"]), "lon": lon, "lat": lat, "t": t,
            "speed": p["sog"].as_f64().filter(|s| *s < 102.0), "track": p["cog"].as_f64().filter(|c| *c < 360.0).or(p["heading"].as_f64().filter(|h| *h < 360.0)),
        }))
    });
    Some((at, items.collect()))
}

fn quakes(v: &Value) -> Option<(i64, Value)> {
    let items = list(&v["features"]).filter_map(|f| {
        let (p, c) = (&f["properties"], &f["geometry"]["coordinates"]);
        let (lon, lat) = spot(&c[0], &c[1])?;
        Some(json!({ "id": f["id"], "name": p["place"], "size": p["mag"].as_f64()?, "depth": c[2], "t": p["time"], "tsunami": p["tsunami"] == 1, "lon": lon, "lat": lat }))
    });
    Some((v["metadata"]["generated"].as_i64()?, items.collect()))
}

fn events(v: &Value, now: i64) -> Option<(i64, Value)> {
    let items = v["events"].as_array()?.iter().filter_map(|e| {
        let last = list(&e["geometry"]).filter(|g| g["type"] == "Point").max_by_key(|g| time(&g["date"]))?;
        let (lon, lat) = spot(&last["coordinates"][0], &last["coordinates"][1])?;
        Some(json!({
            "id": e["id"], "name": e["title"], "kind": e["categories"][0]["id"], "kind_name": e["categories"][0]["title"], "t": time(&last["date"])?,
            "size": last["magnitudeValue"], "unit": last["magnitudeUnit"], "source": e["sources"][0]["id"], "lon": lon, "lat": lat,
        }))
    });
    Some((now, items.collect()))
}

fn weather(v: &Value) -> Option<(i64, Value)> {
    let answers = v.as_array()?;
    if answers.len() != CAPITALS.len() {
        return None;
    }
    let at = answers.iter().filter_map(|a| a["current"]["time"].as_i64()).max()? * 1000;
    let items = CAPITALS.iter().zip(answers).filter_map(|((code, country, city, lon, lat), a)| {
        let c = &a["current"];
        Some(json!({
            "id": code, "number": geo::number_of(code), "name": city, "country": country, "lon": lon, "lat": lat, "t": c["time"].as_i64()? * 1000,
            "temp": c["temperature_2m"].as_f64()?, "wind": c["wind_speed_10m"], "sky": c["weather_code"], "day": c["is_day"] == 1,
        }))
    });
    Some((at, items.collect()))
}

fn rain(v: &Value) -> Option<(i64, Value)> {
    let newest = v["radar"]["past"].as_array()?.last()?;
    let path = newest["path"].as_str().filter(|p| frame(p))?;
    Some((newest["time"].as_i64()? * 1000, json!([path])))
}

/// A radar frame's path, as the source names it. Anything else could point a request somewhere else.
fn frame(path: &str) -> bool {
    path.strip_prefix("/v2/radar/").is_some_and(|p| (1..=40).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
}

const UNREADABLE: &str = "The source answered in a form this version doesn't know";

/// One layer from its source, and how many seconds until it may be asked again.
fn load(name: &str, planes: &Planes) -> Result<(Result<(i64, Value), String>, u64), String> {
    let read = |r: Result<Option<(i64, Value)>, String>| r.and_then(|v| v.ok_or_else(|| UNREADABLE.to_string()));
    Ok(match name {
        // Free use allows 100 pictures of the whole sky a day.
        "aircraft" => (read(fetch_json("https://opensky-network.org/api/states/all").map(|v| aircraft(&v, |codes| planes.about(codes)))), 290),
        "ships" => {
            let both = fetch_json("https://meri.digitraffic.fi/api/ais/v1/locations")
                .and_then(|p| Ok((p, fetch_json("https://meri.digitraffic.fi/api/ais/v1/vessels")?)));
            (read(both.map(|(p, about)| ships(&p, &about, now()))), 55)
        }
        "quakes" => (read(fetch_json("https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/2.5_day.geojson").map(|v| quakes(&v))), 290),
        "events" => (read(fetch_json("https://eonet.gsfc.nasa.gov/api/v3/events?status=open&days=20").map(|v| events(&v, now()))), 1790),
        "weather" => {
            let all = |f: fn(&Capital) -> f64| CAPITALS.iter().map(|c| f(c).to_string()).collect::<Vec<_>>().join(",");
            let url = format!(
                "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,wind_speed_10m,weather_code,is_day&timeformat=unixtime",
                all(|c| c.4), all(|c| c.3),
            );
            (read(fetch_json(&url).map(|v| weather(&v))), 1790)
        }
        "rain" => (read(fetch_json("https://api.rainviewer.com/public/weather-maps.json").map(|v| rain(&v))), 290),
        _ => return Err("There is no layer by that name".into()),
    })
}

/// The satellite picture of one part of the world, always twice as wide as high. `day` is used only by the daily one.
/// "earth" has no clouds and no gaps, and stands in where the sun didn't rise.
pub fn picture(kind: &str, day: chrono::NaiveDate, west: f64, north: f64, width: f64) -> Result<Vec<u8>, String> {
    if !(1.0..=360.0).contains(&width) || !(-180.0..=180.0).contains(&west) || !(-90.0..=90.0).contains(&north) {
        return Err("That part of the map can't be shown".into());
    }
    let (layer, day) = match kind {
        "day" => ("VIIRS_NOAA20_CorrectedReflectance_TrueColor", day.to_string()),
        "lights" => ("VIIRS_Black_Marble", "2016-01-01".into()),
        "earth" => ("BlueMarble_ShadedRelief_Bathymetry", "2004-08-01".into()),
        _ => return Err("There is no picture by that name".into()),
    };
    let bytes = fetch(&format!(
        "https://gibs.earthdata.nasa.gov/wms/epsg4326/best/wms.cgi?SERVICE=WMS&REQUEST=GetMap&VERSION=1.1.1&SRS=EPSG:4326&FORMAT=image/jpeg&WIDTH=2048&HEIGHT=1024&LAYERS={layer}&TIME={day}&BBOX={west:.4},{:.4},{:.4},{north:.4}",
        north - width / 2.0, west + width,
    ))?;
    // Errors come back as text with a normal status.
    if bytes.starts_with(&[0xff, 0xd8]) { Ok(bytes) } else { Err("NASA has no picture for this".into()) }
}

pub fn rain_tile(path: &str, z: u32, x: u32, y: u32) -> Result<Vec<u8>, String> {
    if !frame(path) || z > 7 || x >= 1 << z || y >= 1 << z {
        return Err("That part of the rain map can't be shown".into());
    }
    let bytes = fetch(&format!("https://tilecache.rainviewer.com{path}/512/{z}/{x}/{y}/2/1_1.png"))?;
    if bytes.starts_with(b"\x89PNG") { Ok(bytes) } else { Err(UNREADABLE.into()) }
}

/// The newest figure of each kind the World Bank has for a country.
fn figures(v: &Value) -> Value {
    list(&v[1]).filter(|f| f["value"].is_number()).map(|f| json!({ "id": f["indicator"]["id"], "value": f["value"], "year": f["date"] })).collect()
}

fn country(code: &str) -> Value {
    let (bank, ripe, exchanges) = std::thread::scope(|s| {
        let get = |url: String| s.spawn(move || fetch_json(&url));
        let a = get(format!("https://api.worldbank.org/v2/country/{code}/indicator/SP.POP.TOTL;NY.GDP.PCAP.CD;IT.NET.USER.ZS;IT.NET.SECR.P6?source=2&format=json&mrnev=1"));
        let b = get(format!("https://stat.ripe.net/data/country-resource-stats/data.json?resource={code}"));
        let c = get(format!("https://www.peeringdb.com/api/ix?country={code}&fields=name,city,net_count"));
        let end = |h: std::thread::ScopedJoinHandle<Result<Value, String>>| h.join().unwrap_or_else(|_| Err("It stopped unexpectedly".into()));
        (end(a), end(b), end(c))
    });
    let problems: Vec<String> = [("World Bank", bank.as_ref().err()), ("RIPE NCC", ripe.as_ref().err()), ("PeeringDB", exchanges.as_ref().err())]
        .into_iter().filter_map(|(who, e)| e.map(|e| format!("{who}: {e}"))).collect();
    let newest = ripe.ok().and_then(|v| v["data"]["stats"].as_array()?.last().cloned());
    json!({
        "code": code, "figures": bank.ok().map(|v| figures(&v)),
        "networks": newest.as_ref().map(|n| &n["asns_ris"]), "blocks": newest.as_ref().map(|n| &n["v4_prefixes_ris"]), "blocks6": newest.as_ref().map(|n| &n["v6_prefixes_ris"]),
        "exchanges": exchanges.ok().map(|v| {
            let mut l: Vec<Value> = list(&v["data"]).cloned().collect();
            l.sort_by_key(|x| std::cmp::Reverse(x["net_count"].as_i64()));
            l
        }),
        "problems": problems,
    })
}

#[derive(Debug, PartialEq)]
enum Ask {
    Ip(IpAddr),
    Network(u32),
}

fn ask(text: &str) -> Result<Ask, String> {
    let t = text.trim();
    if let Ok(ip) = t.parse::<IpAddr>() {
        return if geo::is_public(ip) { Ok(Ask::Ip(ip)) } else { Err("This address belongs to a home or private network, so there is nothing public about it".into()) };
    }
    let digits = t.get(..2).filter(|p| p.eq_ignore_ascii_case("as")).map_or(t, |_| t[2..].trim_start());
    digits.parse().ok().filter(|n| *n > 0 && digits.bytes().all(|b| b.is_ascii_digit())).map(Ask::Network).ok_or_else(|| "Type an IP address, or a network number such as AS15169".into())
}

fn network(n: u32) -> Result<Value, String> {
    let about = fetch_json(&format!("https://stat.ripe.net/data/as-overview/data.json?resource=AS{n}"))?;
    let blocks = fetch_json(&format!("https://stat.ripe.net/data/announced-prefixes/data.json?resource=AS{n}"))?;
    let all: Vec<&str> = list(&blocks["data"]["prefixes"]).filter_map(|p| p["prefix"].as_str()).collect();
    Ok(json!({
        "asn": n, "holder": about["data"]["holder"].as_str().filter(|h| !h.is_empty()), "announced": about["data"]["announced"],
        "blocks": all.len(), "some": all.iter().take(12).collect::<Vec<_>>(), "given": about["data"]["block"]["desc"],
    }))
}

impl World {
    pub fn new(dir: &Path) -> Self {
        Self { planes: Planes::new(dir), slots: Mutex::default() }
    }

    /// Answers from memory until `wait` seconds have passed. Two callers of one thing never ask the source twice.
    fn keep(&self, key: String, load: impl FnOnce() -> (Result<(i64, Value), String>, u64)) -> Layer {
        let slot = lock(&self.slots).entry(key).or_default().clone();
        let mut slot = lock(&slot);
        if slot.next.is_none_or(|t| Instant::now() >= t) || slot.layer.is_none() {
            let (answer, wait) = load();
            slot.next = Some(Instant::now() + Duration::from_secs(if answer.is_ok() { wait } else { wait.min(60) }));
            slot.layer = Some(match (answer, slot.layer.take()) {
                (Ok((at, items)), _) => Layer { at, items, problem: None },
                (Err(e), Some(old)) => Layer { problem: Some(e), ..old },
                (Err(e), None) => Layer { at: 0, items: json!([]), problem: Some(e) },
            });
        }
        slot.layer.clone().unwrap_or(Layer { at: 0, items: json!([]), problem: None })
    }

    pub fn layer(&self, name: &str) -> Result<Layer, String> {
        if !["aircraft", "ships", "quakes", "events", "weather", "rain"].contains(&name) {
            return Err("There is no layer by that name".into());
        }
        Ok(self.keep(name.into(), || load(name, &self.planes).unwrap_or_else(|e| (Err(e), 60))))
    }

    /// `number` is the ISO number the map shapes use.
    /// Without `ask`, only the code is given and no source is contacted.
    pub fn country(&self, number: &str, ask: bool) -> Result<Layer, String> {
        let code = code_of(number).ok_or("There are no figures for this place")?;
        if !ask {
            return Ok(Layer { at: 0, items: json!({ "code": code, "problems": [] }), problem: None });
        }
        Ok(self.keep(format!("country {code}"), || {
            let v = country(&code);
            // A part that failed is worth asking for again soon.
            let wait = if v["problems"].as_array().is_some_and(|p| p.is_empty()) { 86_400 } else { 60 };
            (Ok((now(), v)), wait)
        }))
    }

    /// The place comes from the file on this PC. The network's facts come from RIPE NCC.
    pub fn look_up(&self, text: &str, place: impl Fn(IpAddr) -> Option<Place>) -> Result<Value, String> {
        match ask(text)? {
            Ask::Network(n) => network(n),
            Ask::Ip(ip) => {
                let v = fetch_json(&format!("https://stat.ripe.net/data/prefix-overview/data.json?resource={ip}"))?;
                let d = &v["data"];
                Ok(json!({ "ip": ip, "place": place(ip), "block": d["resource"], "announced": d["announced"], "asn": d["asns"][0]["asn"], "holder": d["asns"][0]["holder"] }))
            }
        }
    }
}

pub fn code_of(number: &str) -> Option<String> {
    static CODES: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
        let letters = || 'A'..='Z';
        letters().flat_map(|a| letters().map(move |b| format!("{a}{b}"))).filter_map(|c| Some((geo::number_of(&c)?, c))).collect()
    });
    CODES.get(number).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planes_without_a_position_are_left_out() {
        let v = json!({"time": 1798571949, "states": [
            ["ab1644", "UAL382  ", "United States", 1798571940, 1798571949, -87.2, 36.2, null, false, 182.4, 240.2, 0, null, 10248.9, "6502", false, 0],
            ["39de4f", "", "France", null, 1798571949, null, null, null, true, 0, null, null, null, null, null, false, 0],
            ["39de50", "        ", "France", null, 1798571949, 2.0, 191.0, null, true, 0, null, null, null, null, null, false, 0]]});
        let named = |_: &HashSet<String>| Some([("ab1644".to_string(), Plane { kind: Some("Airbus A-320".into()), sign: None, military: false })].into());
        let (at, items) = aircraft(&v, named).unwrap();
        assert_eq!((&items[0]["plane"], &items[0]["military"]), (&json!("Airbus A-320"), &json!(false)));
        // Without the list nothing is said about it.
        assert!(aircraft(&v, |_| None).unwrap().1[0]["military"].is_null());
        assert_eq!((at, items.as_array().unwrap().len()), (1798571949000, 1));
        assert_eq!((&items[0]["name"], &items[0]["height"], &items[0]["t"]), (&json!("UAL382"), &json!(10248.9), &json!(1798571940000i64)));
        assert!(aircraft(&json!({"error": "no"}), |_| None).is_none());
    }

    #[test]
    fn ships_get_their_names_and_old_or_unknown_values_go() {
        let t = 1798571694835i64;
        let ship = |id: i64, t: i64| json!({"geometry": {"coordinates": [23.3, 65.7]}, "properties": {"mmsi": id, "sog": 102.3, "cog": 360.0, "heading": 159, "timestampExternal": t}});
        let v = json!({"dataUpdatedTime": "2026-12-29T19:17:48Z", "features": [ship(1, t), ship(2, t - 4_000_000)]});
        let (_, items) = ships(&v, &json!([{"mmsi": 1, "name": "FINNSTAR ", "destination": "", "shipType": 60}]), t).unwrap();
        assert_eq!(items.as_array().unwrap().len(), 1);
        assert_eq!((&items[0]["name"], &items[0]["to"], &items[0]["speed"], &items[0]["track"]), (&json!("FINNSTAR"), &Value::Null, &Value::Null, &json!(159.0)));
    }

    #[test]
    fn an_event_sits_where_it_was_last_seen() {
        let g = |d: &str, lon: f64| json!({"type": "Point", "date": d, "coordinates": [lon, -10.3], "magnitudeValue": 55, "magnitudeUnit": "kts"});
        let v = json!({"events": [{"id": "E1", "title": "Cyclone", "categories": [{"id": "severeStorms", "title": "Severe Storms"}], "sources": [{"id": "JTWC"}],
            "geometry": [g("2026-12-22T18:00:00Z", -148.0), g("2026-12-22T06:00:00Z", -147.0)]}, {"id": "E2", "geometry": []}]});
        let (_, items) = events(&v, 5).unwrap();
        assert_eq!((items.as_array().unwrap().len(), &items[0]["lon"]), (1, &json!(-148.0)));
    }

    #[test]
    fn only_real_radar_frames_reach_the_address() {
        assert!(frame("/v2/radar/6a4bed19c009"));
        for bad in ["/v2/radar/", "/v2/radar/../x", "@evil.example/", "/v2/radar/a/b", "/v2/radar/a?b", ".evil.example/v2/radar/a"] {
            assert!(!frame(bad), "{bad}");
        }
        assert!(rain_tile("/v2/radar/abc", 3, 8, 0).is_err() && rain_tile("/v2/radar/abc", 9, 0, 0).is_err());
        assert!(picture("day", chrono::NaiveDate::MIN, f64::NAN, 0.0, 360.0).is_err());
    }

    #[test]
    fn a_question_is_an_address_or_a_network() {
        assert_eq!(ask(" 8.8.8.8 "), Ok(Ask::Ip("8.8.8.8".parse().unwrap())));
        assert_eq!(ask("as15169"), Ok(Ask::Network(15169)));
        assert_eq!(ask("AS 5617"), Ok(Ask::Network(5617)));
        for bad in ["192.168.1.1", "::1", "", "AS", "AS0", "AS+5", "łódź", "wp.pl", "8.8.8.8/../x"] {
            assert!(ask(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn sources_are_asked_once_and_old_data_survives_a_failure() {
        let w = World::new(Path::new(""));
        let asked = std::cell::Cell::new(0);
        let good = || { asked.set(asked.get() + 1); (Ok((7, json!([1]))), 100) };
        assert_eq!((w.keep("a".into(), good).at, w.keep("a".into(), good).at, asked.get()), (7, 7, 1));
        w.keep("b".into(), || (Ok((7, json!([1]))), 0));
        let after = w.keep("b".into(), || (Err("offline".into()), 100));
        assert_eq!((after.at, after.items, after.problem.as_deref()), (7, json!([1]), Some("offline")));
    }

    #[test]
    fn map_numbers_lead_to_countries_and_capitals_are_real_places() {
        assert_eq!((code_of("616").as_deref(), code_of("840").as_deref(), code_of("999")), (Some("PL"), Some("US"), None));
        assert!(CAPITALS.len() > 190 && CAPITALS.iter().all(|c| spot(&json!(c.3), &json!(c.4)).is_some()));
    }

    /// Asks every source once.
    #[test]
    #[ignore]
    fn live_sources_answer() {
        let w = World::new(&std::env::temp_dir());
        std::thread::scope(|s| {
            for name in ["aircraft", "ships", "quakes", "events", "weather", "rain"] {
                let w = &w;
                s.spawn(move || {
                    let l = w.layer(name).unwrap();
                    println!("{name}: {} items, {} s old, {:?}, first {}", l.items.as_array().unwrap().len(), (now() - l.at) / 1000, l.problem, l.items[0]);
                });
            }
            s.spawn(|| println!("PL: {}", serde_json::to_string(&w.country("616", true).unwrap()).unwrap()));
            for q in ["8.8.8.8", "AS5617"] {
                let w = &w;
                s.spawn(move || println!("{q}: {:?}", w.look_up(q, |_| None)));
            }
            let day = chrono::Utc::now().date_naive() - chrono::Days::new(1);
            s.spawn(move || println!("picture {:?}", picture("day", day, 0.0, 60.0, 40.0).map(|b| b.len())));
            s.spawn(|| println!("lights {:?}", picture("lights", chrono::NaiveDate::MIN, -180.0, 90.0, 360.0).map(|b| b.len())));
        });
        let path = w.layer("rain").unwrap().items[0].as_str().unwrap().to_string();
        println!("tile {:?}", rain_tile(&path, 2, 2, 1).map(|b| b.len()));
    }
}
