//! The newest stories about AI, from what well-known sites publish for news readers. They are asked only while the page is open.
//! Only headlines and the sites' own short summaries are shown. The story opens in the browser.
use crate::lock;
use crate::world::fetch;
use serde::Serialize;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Name and address.
const SITES: [(&str, &str); 10] = [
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
const FRESH: Duration = Duration::from_secs(300);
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

#[derive(Clone, Default, Serialize)]
pub struct News {
    pub at: i64,
    pub stories: Vec<Story>,
    /// Sites that didn't answer the last time. Their older stories stay.
    pub silent: Vec<&'static str>,
}

static KEPT: LazyLock<Mutex<Option<(Instant, News)>>> = LazyLock::new(Mutex::default);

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

fn ask((site, address): (&'static str, &str)) -> Option<Vec<Story>> {
    let answer = fetch(address).ok()?;
    let found = if site == "Hacker News" { hacker_news(site, &answer) } else { feed(site, &String::from_utf8_lossy(&answer)) };
    (!found.is_empty()).then_some(found)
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

#[tauri::command(async)]
pub fn get_news() -> Result<News, String> {
    let old = lock(&KEPT).clone();
    if let Some((next, news)) = &old
        && *next > Instant::now()
    {
        return Ok(news.clone());
    }
    let old = old.map(|o| o.1).unwrap_or_default();
    let answers: Vec<_> = std::thread::scope(|s| {
        let asked: Vec<_> = SITES.iter().map(|&site| (site.0, s.spawn(move || ask(site)))).collect();
        asked.into_iter().map(|(name, a)| (name, a.join().ok().flatten())).collect()
    });
    let silent: Vec<_> = answers.iter().filter(|a| a.1.is_none()).map(|a| a.0).collect();
    let mut all: Vec<Story> = old.stories.into_iter().filter(|s| silent.contains(&s.site)).collect();
    all.extend(answers.into_iter().flat_map(|a| a.1.unwrap_or_default()));
    let now = chrono::Utc::now().timestamp_millis();
    let news = News { at: if silent.len() == SITES.len() { old.at } else { now }, stories: sorted(all, now), silent };
    // Without internet it tries again soon.
    let wait = if news.silent.len() == SITES.len() { Duration::from_secs(30) } else { FRESH };
    *lock(&KEPT) = Some((Instant::now() + wait, news.clone()));
    if news.stories.is_empty() { Err("None of the news sites answered. Is this PC online?".into()) } else { Ok(news) }
}

/// Opens a story in the browser. Only one that is on the list.
#[tauri::command(async)]
pub fn open_story(link: String) -> Result<(), String> {
    if !lock(&KEPT).as_ref().is_some_and(|k| k.1.stories.iter().any(|s| s.link == link)) || !safe(&link) {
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
    #[ignore = "asks the news sites"]
    fn todays_news() {
        let n = get_news().unwrap();
        println!("{} stories, silent {:?}", n.stories.len(), n.silent);
        for site in SITES {
            println!("{}: {}", site.0, n.stories.iter().filter(|s| s.site == site.0).count());
        }
        n.stories.iter().take(8).for_each(|s| println!("{} | {} | {}", s.site, s.title, s.about));
    }
}
