//! The newest stories about AI and about hacks, from what well-known sites publish for news readers. They are asked after the start and every hour
//! if the user lets the app, and every few minutes while a page with news is open.
//! Only headlines and the sites' own short summaries are shown. The story opens in the browser.
use crate::lock;
use crate::world::fetch;
use serde::Serialize;
use std::sync::{LazyLock, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

type Site = (&'static str, &'static str);
/// Name and address.
const AI: [Site; 10] = [
    ("TechCrunch", "https://techcrunch.com/category/artificial-intelligence/feed/"),
    ("The Verge", "https://www.theverge.com/rss/ai-artificial-intelligence/index.xml"),
    ("Ars Technica", "https://arstechnica.com/ai/feed/"),
    ("The Decoder", "https://the-decoder.com/feed/"),
    ("MIT Technology Review", "https://www.technologyreview.com/topic/artificial-intelligence/feed"),
    ("OpenAI", "https://openai.com/news/rss.xml"),
    ("Google", "https://blog.google/technology/ai/rss/"),
    ("Google DeepMind", "https://deepmind.google/blog/rss.xml"),
    ("Hugging Face", "https://huggingface.co/blog/feed.xml"),
    ("Hacker News", "https://hn.algolia.com/api/v1/search_by_date?tags=story&query=AI&numericFilters=points%3E50&hitsPerPage=40"),
];
const ATTACKS: [Site; 11] = [
    ("BleepingComputer", "https://www.bleepingcomputer.com/feed/"),
    ("The Hacker News", "https://feeds.feedburner.com/TheHackersNews"),
    ("Krebs on Security", "https://krebsonsecurity.com/feed/"),
    ("SecurityWeek", "https://www.securityweek.com/feed/"),
    ("Dark Reading", "https://www.darkreading.com/rss.xml"),
    ("The Record", "https://therecord.media/feed"),
    ("DataBreaches", "https://databreaches.net/feed/"),
    ("The Register", "https://www.theregister.com/security/headlines.atom"),
    ("Help Net Security", "https://www.helpnetsecurity.com/feed/"),
    ("CyberScoop", "https://cyberscoop.com/feed/"),
    (PWNED, "https://haveibeenpwned.com/api/v3/breaches"),
];
/// Not a news site: its list of confirmed leaks, free to use when it is named and linked.
const PWNED: &str = "Have I Been Pwned";
const PWNED_HOME: &str = "https://haveibeenpwned.com/";
/// While a page with news is open.
const FRESH: Duration = Duration::from_secs(300);
/// By itself, whatever page is open.
const HOURLY: Duration = Duration::from_secs(3600);
/// Older ones aren't news. Some sites send their whole past.
const DAYS: i64 = 30;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Story {
    pub site: &'static str,
    pub title: String,
    pub about: String,
    pub link: String,
    /// In milliseconds.
    pub at: i64,
}

/// A company or site whose users' data got out.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Leak {
    pub name: String,
    pub accounts: u64,
    pub what: Vec<String>,
    /// The day it happened, as YYYY-MM-DD.
    pub happened: String,
    pub link: String,
    /// When it became known, in milliseconds.
    pub at: i64,
}

#[derive(Clone, Default, Serialize)]
pub struct News {
    pub at: i64,
    pub stories: Vec<Story>,
    pub leaks: Vec<Leak>,
    /// Sites that didn't answer the last time. Their older stories stay.
    pub silent: Vec<&'static str>,
    /// Some sites are still being asked.
    pub busy: bool,
}

#[derive(Default)]
struct Kept {
    news: News,
    /// When any site last answered.
    read: Option<Instant>,
    /// Not before this.
    next: Option<Instant>,
}

struct Board {
    sites: &'static [Site],
    kept: Mutex<Kept>,
}

static BOARDS: LazyLock<[Board; 2]> = LazyLock::new(|| [&AI[..], &ATTACKS[..]].map(|sites| Board { sites, kept: Mutex::default() }));

fn plain(text: &str) -> String {
    let text = text.trim();
    let text = text.strip_prefix("<![CDATA[").and_then(|t| t.strip_suffix("]]>")).unwrap_or(text);
    // Some hide their tags once more, so what comes out is looked at twice.
    let once = |t: &str| {
        let mut out = String::new();
        let mut inside = false;
        for c in t.chars() {
            match c {
                '<' => inside = true,
                '>' if inside => {
                    inside = false;
                    out.push(' ');
                }
                _ if !inside => out.push(c),
                _ => {}
            }
        }
        letters(&out)
    };
    once(&once(text)).split_whitespace().collect::<Vec<_>>().join(" ").replace(" ,", ",").replace(" .", ".")
}

/// Signs that are written as a name or a number, such as &#8217; for an apostrophe.
fn letters(t: &str) -> String {
    let mut parts = t.split('&');
    let mut out = parts.next().unwrap_or_default().to_string();
    for p in parts {
        let sign = p.split_once(';').filter(|(n, _)| n.len() <= 8).and_then(|(name, rest)| {
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                "hellip" => '…',
                "mdash" | "ndash" => '–',
                "rsquo" | "lsquo" => '’',
                "ldquo" => '“',
                "rdquo" => '”',
                _ => {
                    let n = name.strip_prefix('#')?;
                    char::from_u32(n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())?)?
                }
            };
            Some((c, rest))
        });
        match sign {
            Some((c, rest)) => {
                out.push(c);
                out.push_str(rest);
            }
            None => {
                out.push('&');
                out.push_str(p);
            }
        }
    }
    out
}

fn short(text: String) -> String {
    if text.chars().count() <= 240 {
        return text;
    }
    let cut: String = text.chars().take(235).collect();
    format!("{}…", cut.rsplit_once(' ').map_or(cut.as_str(), |c| c.0))
}

/// What stands between <name …> and </name>.
fn tag<'a>(part: &'a str, name: &str) -> Option<&'a str> {
    let begin = part.match_indices(&format!("<{name}")).find(|(i, m)| part[i + m.len()..].starts_with(['>', ' ']))?.0;
    let inside = &part[begin..];
    let inside = &inside[inside.find('>')? + 1..];
    Some(&inside[..inside.find(&format!("</{name}>"))?])
}

fn time(text: &str) -> Option<i64> {
    let text = text.trim();
    chrono::DateTime::parse_from_rfc2822(text).or_else(|_| chrono::DateTime::parse_from_rfc3339(text)).ok().map(|t| t.timestamp_millis())
}

/// Only what a browser can open safely.
fn safe(link: &str) -> bool {
    link.starts_with("https://") && link.len() < 600 && !link.contains(|c: char| c.is_whitespace() || c.is_control() || "\"'<>\\^`{|}".contains(c))
}

fn feed(site: &'static str, xml: &str) -> Vec<Story> {
    // One site calls them items, another entries.
    let mark = if xml.contains("<item>") || xml.contains("<item ") { "<item" } else { "<entry" };
    xml.split(mark)
        .skip(1)
        .take(60)
        .filter_map(|part| {
            let link = tag(part, "link").map(plain).filter(|l| !l.is_empty()).or_else(|| Some(letters(part.split_once("<link ")?.1.split_once("href=\"")?.1.split('"').next()?)))?;
            let at = ["pubDate", "published", "updated", "dc:date"].iter().find_map(|n| time(tag(part, n)?))?;
            let about = tag(part, "description").or_else(|| tag(part, "summary")).map(plain).unwrap_or_default();
            // WordPress ends each summary with a line about itself.
            let about = about.split(" The post ").next().unwrap_or_default().split("The article ").next().unwrap_or_default().trim().to_string();
            let title = plain(tag(part, "title")?);
            (safe(&link) && !title.is_empty()).then(|| Story { site, about: short(if about == title { String::new() } else { about }), title: short(title), link, at })
        })
        .collect()
}

fn hacker_news(site: &'static str, json: &[u8]) -> Vec<Story> {
    let all: serde_json::Value = serde_json::from_slice(json).unwrap_or_default();
    let one = |h: &serde_json::Value| {
        let title = h["title"].as_str()?;
        // The search also finds "ai" inside other words.
        let word = title.split(|c: char| !c.is_alphanumeric()).any(|w| ["AI", "LLM", "LLMs", "GPT", "Claude", "Gemini", "OpenAI", "Anthropic", "AGI"].contains(&w));
        let link = h["url"].as_str().filter(|l| safe(l)).map(String::from).or_else(|| Some(format!("https://news.ycombinator.com/item?id={}", h["objectID"].as_str()?.parse::<u64>().ok()?)))?;
        word.then(|| Story { site, title: short(plain(title)), about: String::new(), link, at: h["created_at_i"].as_i64().unwrap_or(0) * 1000 })
    };
    all["hits"].as_array().into_iter().flatten().filter_map(one).collect()
}

/// The newest confirmed leaks. Ones that would embarrass the people in them are left out, and so are lists for sending spam.
fn leaks(json: &[u8]) -> Vec<Leak> {
    let all: serde_json::Value = serde_json::from_slice(json).unwrap_or_default();
    let one = |b: &serde_json::Value| {
        let bad = ["IsSensitive", "IsSpamList", "IsFabricated", "IsRetired"].iter().any(|n| b[n] != false) || b["IsVerified"] != true;
        let id = b["Name"].as_str().filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric()))?;
        let what = b["DataClasses"].as_array().into_iter().flatten().filter_map(|w| Some(short(plain(w.as_str()?)))).collect();
        (!bad).then_some(Leak {
            name: short(plain(b["Title"].as_str()?)),
            accounts: b["PwnCount"].as_u64()?,
            what,
            happened: b["BreachDate"].as_str()?.to_string(),
            link: format!("{PWNED_HOME}Breach/{id}"),
            at: time(b["AddedDate"].as_str()?)?,
        })
    };
    let mut found: Vec<Leak> = all.as_array().into_iter().flatten().filter_map(one).collect();
    found.sort_by_key(|l| std::cmp::Reverse(l.at));
    found.truncate(12);
    found
}

enum Answer {
    Stories(Vec<Story>),
    Leaks(Vec<Leak>),
}

fn ask((site, address): Site) -> Option<Answer> {
    let answer = fetch(address).ok()?;
    if site == PWNED {
        let found = leaks(&answer);
        return (!found.is_empty()).then_some(Answer::Leaks(found));
    }
    let found = if site == "Hacker News" { hacker_news(site, &answer) } else { feed(site, &String::from_utf8_lossy(&answer)) };
    (!found.is_empty()).then_some(Answer::Stories(found))
}

/// Newest first, each story once.
fn sorted(mut all: Vec<Story>, now: i64) -> Vec<Story> {
    // A wrong clock at a site would keep its story on top for good.
    all.retain(|s| s.at <= now + 3_600_000 && s.at > now - DAYS * 86_400_000);
    all.sort_by(|a, b| b.at.cmp(&a.at).then(a.title.cmp(&b.title)));
    let mut seen = std::collections::HashSet::new();
    all.retain(|s| seen.insert(s.link.clone()) & seen.insert(s.title.to_lowercase()));
    all.truncate(250);
    all
}

impl Board {
    /// Asks every site at once and adds each answer as it comes, so a slow site holds nothing up. Does nothing while that is under way.
    fn refresh(&self, ask: fn(Site) -> Option<Answer>) {
        {
            let mut k = lock(&self.kept);
            if k.news.busy || k.next.is_some_and(|n| n > Instant::now()) {
                return;
            }
            k.news.busy = true;
        }
        let (tell, heard) = mpsc::channel();
        for &site in self.sites {
            let tell = tell.clone();
            thread::spawn(move || {
                // The other end is there until every site has said something or its thread is gone.
                let _ = tell.send((site.0, ask(site)));
            });
        }
        drop(tell);
        let mut left: Vec<_> = self.sites.iter().map(|s| s.0).collect();
        for (site, answer) in heard {
            let Some(answer) = answer else { continue };
            left.retain(|&s| s != site);
            let now = chrono::Utc::now().timestamp_millis();
            let mut k = lock(&self.kept);
            match answer {
                Answer::Leaks(l) => k.news.leaks = l,
                Answer::Stories(new) => {
                    let mut all = std::mem::take(&mut k.news.stories);
                    all.retain(|s| s.site != site);
                    all.extend(new);
                    k.news.stories = sorted(all, now);
                }
            }
            k.news.at = now;
            k.read = Some(Instant::now());
        }
        let mut k = lock(&self.kept);
        // Without internet it tries again soon.
        k.next = Some(Instant::now() + if left.len() == self.sites.len() { Duration::from_secs(30) } else { FRESH });
        k.news.silent = left;
        k.news.busy = false;
    }
}

/// Keeps both pages fresh in the background, so they are full when someone opens them.
pub fn watch(allowed: impl Fn() -> bool) {
    // The start of the app itself comes first.
    thread::sleep(Duration::from_secs(4));
    loop {
        for board in BOARDS.iter() {
            if allowed() && lock(&board.kept).read.is_none_or(|r| r.elapsed() >= HOURLY) {
                thread::spawn(|| board.refresh(ask));
            }
        }
        thread::sleep(Duration::from_secs(60));
    }
}

/// What is known now. It never waits: new stories are there the next time the page asks.
#[tauri::command(async)]
pub fn get_news(attacks: bool) -> News {
    let board = &BOARDS[usize::from(attacks)];
    let due = {
        let k = lock(&board.kept);
        !k.news.busy && k.next.is_none_or(|n| n <= Instant::now())
    };
    if due {
        thread::spawn(|| board.refresh(ask));
    }
    let mut news = lock(&board.kept).news.clone();
    news.busy |= due;
    news
}

/// Opens a story in the browser. Only one that is on the list.
#[tauri::command(async)]
pub fn open_story(link: String) -> Result<(), String> {
    let listed = |b: &Board| {
        let k = lock(&b.kept);
        k.news.stories.iter().any(|s| s.link == link) || k.news.leaks.iter().any(|l| l.link == link)
    };
    if !(link == PWNED_HOME || BOARDS.iter().any(listed)) || !safe(&link) {
        return Err("This story isn't on the list any more".into());
    }
    // Through the desktop, so the browser doesn't get the app's administrator rights.
    let windows = std::env::var("SystemRoot").map_err(|e| e.to_string())?;
    std::process::Command::new(format!(r"{windows}\explorer.exe")).arg(link).spawn().map(drop).map_err(|e| format!("Windows didn't open it: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_kinds_of_feeds_are_read() {
        let rss = r#"<rss><channel><title>Site</title><item><title><![CDATA[It&#8217;s <b>new</b> &amp; big]]></title><link>https://a.b/x</link><pubDate>Wed, 30 Dec 2026 15:27:00 +0000</pubDate>
            <description><![CDATA[<p><img src="x"/>Short &lt;i&gt;words&lt;/i&gt;.</p> The post It appeared first on A.]]></description></item>
            <item><title>No link</title></item><item><title>Bad</title><link>javascript:alert(1)</link><pubDate>Wed, 30 Dec 2026 15:27:00 +0000</pubDate></item></rss>"#;
        assert_eq!(feed("OpenAI", rss), [Story { site: "OpenAI", title: "It’s new & big".into(), about: "Short words.".into(), link: "https://a.b/x".into(), at: 1798644420000 }]);
        let atom = r#"<feed><entry><title type="html"><![CDATA[Two]]></title><link rel="alternate" type="text/html" href="https://a.b/y?a=1&amp;b=2" /><published>2026-12-30T09:28:47-05:00</published></entry></feed>"#;
        assert_eq!(feed("The Verge", atom).iter().map(|s| (s.link.as_str(), s.at)).collect::<Vec<_>>(), [("https://a.b/y?a=1&b=2", 1798640927000)]);
        assert!(feed("Google", "<item").is_empty() && feed("Google", "").is_empty());
    }

    #[test]
    fn broken_signs_stay_as_they_are() {
        assert_eq!(letters("a & b &unknown; &#x41;&#99999999; &"), "a & b &unknown; A&#99999999; &");
        assert!(short("word ".repeat(100)).chars().count() <= 240);
    }

    #[test]
    fn stories_are_newest_first_and_only_once() {
        let s = |title: &str, link: &str, at| Story { site: "Google", title: title.into(), about: String::new(), link: link.into(), at };
        let now = 100 * 86_400_000;
        let all = sorted(vec![s("a", "1", now - 5), s("b", "2", now), s("A", "3", now - 9), s("c", "2", now - 7), s("later", "4", now * 2), s("old", "5", 0)], now);
        assert_eq!(all.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        let hn = br#"{"hits":[{"title":"Rail in Spain","url":"https://a.b","created_at_i":1},{"title":"AI wins","url":"file:///c","objectID":"42","created_at_i":2}]}"#;
        assert_eq!(hacker_news("Hacker News", hn).iter().map(|s| s.link.as_str()).collect::<Vec<_>>(), ["https://news.ycombinator.com/item?id=42"]);
    }

    #[test]
    fn only_confirmed_leaks_are_shown() {
        let one = |name: &str, title: &str, added: &str, sensitive: bool, sure: bool| {
            serde_json::json!({ "Name": name, "Title": title, "BreachDate": "2026-12-01", "AddedDate": added, "PwnCount": 5, "DataClasses": ["Passwords"],
                "IsSensitive": sensitive, "IsVerified": sure, "IsSpamList": false, "IsFabricated": false, "IsRetired": false })
        };
        let json = serde_json::json!([one("Old", "Old", "2026-12-02T00:00:00Z", false, true), one("New", "A &amp; B", "2026-12-03T00:00:00Z", false, true),
            one("Private", "x", "2026-12-04T00:00:00Z", true, true), one("Maybe", "x", "2026-12-04T00:00:00Z", false, false), one("../x", "x", "2026-12-04T00:00:00Z", false, true)]);
        let found = leaks(json.to_string().as_bytes());
        assert_eq!(found.iter().map(|l| (l.name.as_str(), l.link.as_str())).collect::<Vec<_>>(), [("A & B", "https://haveibeenpwned.com/Breach/New"), ("Old", "https://haveibeenpwned.com/Breach/Old")]);
        assert!(leaks(b"<html>").is_empty());
    }

    #[test]
    fn a_slow_or_broken_site_holds_nothing_up() {
        static B: LazyLock<Board> = LazyLock::new(|| Board { sites: &[("quick", ""), ("slow", ""), ("broken", ""), ("dead", "")], kept: Mutex::default() });
        fn asked((site, _): Site) -> Option<Answer> {
            let now = chrono::Utc::now().timestamp_millis();
            match site {
                "slow" => thread::sleep(Duration::from_millis(600)),
                "broken" => panic!("on purpose"),
                "dead" => return None,
                _ => {}
            }
            Some(Answer::Stories(vec![Story { site, title: site.into(), about: String::new(), link: format!("https://a.b/{site}"), at: now }]))
        }
        let sites = || lock(&B.kept).news.stories.iter().map(|s| s.site).collect::<Vec<_>>();
        let run = thread::spawn(|| B.refresh(asked));
        thread::sleep(Duration::from_millis(250));
        assert!(sites() == ["quick"] && lock(&B.kept).news.busy);
        // Someone who comes back meanwhile starts nothing over.
        let again = Instant::now();
        B.refresh(asked);
        assert!(again.elapsed() < Duration::from_millis(100));
        run.join().unwrap();
        let k = lock(&B.kept);
        assert_eq!((k.news.stories.len(), k.news.busy, k.news.silent.clone()), (2, false, vec!["broken", "dead"]));
        assert!(k.next.unwrap() > Instant::now() + FRESH / 2);
    }

    #[test]
    #[ignore = "asks the news sites"]
    fn todays_news() {
        for (board, name) in BOARDS.iter().zip(["AI", "attacks"]) {
            let begun = Instant::now();
            board.refresh(ask);
            let n = lock(&board.kept).news.clone();
            println!("{name}: {} stories, {} leaks in {:?}, silent {:?}", n.stories.len(), n.leaks.len(), begun.elapsed(), n.silent);
            for site in board.sites {
                println!("  {}: {}", site.0, n.stories.iter().filter(|s| s.site == site.0).count());
            }
            n.stories.iter().take(6).for_each(|s| println!("{} | {} | {}", s.site, s.title, s.about));
            n.leaks.iter().take(3).for_each(|l| println!("{l:?}"));
        }
    }
}
