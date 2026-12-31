//! How many tokens the AI tools on this PC used. Claude Code and Codex note them in their session files; only the numbers, the
//! model and the time are taken from there. Normal chats leave nothing on the PC, so those come from the file people can
//! download from Claude or ChatGPT, and are estimated from the length of the texts.

use crate::{Core, db::Db, lock};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State, WebviewWindow};
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::Win32::UI::Shell::{Common::COMDLG_FILTERSPEC, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
use windows::core::w;

const NO_CONSOLE: u32 = 0x0800_0000;

/// One answer of a model, or for a chat file one message.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Call {
    /// The same answer can be in several files, but counts once.
    pub id: String,
    pub day: String,
    pub tool: &'static str,
    pub model: String,
    /// Read anew, so without what came from or went to the cache.
    pub input: u64,
    pub write5: u64,
    pub write1: u64,
    pub read: u64,
    pub output: u64,
    pub fast: bool,
}

/// All calls of one day, tool and model.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Used {
    pub day: String,
    pub tool: String,
    pub model: String,
    pub calls: u64,
    pub input: u64,
    pub write5: u64,
    pub write1: u64,
    pub read: u64,
    pub output: u64,
    /// In US dollars at the public API price. None without one.
    pub cost: Option<f64>,
    #[serde(skip)]
    pub fast: bool,
    /// How many of the limits of 100,000 and 272,000 tokens the prompts went over.
    #[serde(skip)]
    pub long: u8,
}

#[derive(Serialize)]
pub struct Tokens {
    busy: bool,
    error: Option<String>,
    used: Vec<Used>,
}

/// Dollars for a million tokens: input, from the cache, output. Then from which `long` on a prompt costs more, and how many
/// times as much its input and its output. Writing to the cache costs 1.25 times the input for a short stay and 2 times for a long one.
/// From platform.claude.com/docs/en/about-claude/pricing and developers.openai.com/api/docs/pricing on 2026-12-31.
type Price = (&'static str, f64, f64, f64, u8, f64, f64);
const PRICES: [Price; 49] = [
    ("claude-fable-5-2", 8.0, 0.2, 40.0, 9, 1.0, 1.0),
    ("claude-mythos-5-2", 8.0, 0.2, 40.0, 9, 1.0, 1.0),
    ("claude-fable-5-1", 10.0, 0.25, 50.0, 9, 1.0, 1.0),
    ("claude-mythos-5-1", 10.0, 0.25, 50.0, 9, 1.0, 1.0),
    ("claude-fable-5", 10.0, 1.0, 50.0, 9, 1.0, 1.0),
    ("claude-mythos-5", 10.0, 1.0, 50.0, 9, 1.0, 1.0),
    ("claude-opus-5-6", 4.0, 0.2, 20.0, 9, 1.0, 1.0),
    ("claude-opus-5-5", 4.0, 0.2, 20.0, 9, 1.0, 1.0),
    ("claude-opus-5", 5.0, 0.5, 25.0, 9, 1.0, 1.0),
    ("claude-opus-4-8", 5.0, 0.5, 25.0, 9, 1.0, 1.0),
    ("claude-opus-4-7", 5.0, 0.5, 25.0, 9, 1.0, 1.0),
    ("claude-opus-4-6", 5.0, 0.5, 25.0, 9, 1.0, 1.0),
    ("claude-opus-4-5", 5.0, 0.5, 25.0, 9, 1.0, 1.0),
    ("claude-opus-4-1", 15.0, 1.5, 75.0, 9, 1.0, 1.0),
    ("claude-opus-4", 15.0, 1.5, 75.0, 9, 1.0, 1.0),
    ("claude-sonnet-5-6", 2.0, 0.1, 10.0, 9, 1.0, 1.0),
    ("claude-sonnet-5-5", 2.0, 0.1, 10.0, 9, 1.0, 1.0),
    ("claude-sonnet-5", 2.0, 0.2, 10.0, 9, 1.0, 1.0),
    ("claude-sonnet-4-6", 3.0, 0.3, 15.0, 9, 1.0, 1.0),
    ("claude-sonnet-4-5", 3.0, 0.3, 15.0, 9, 1.0, 1.0),
    ("claude-sonnet-4", 3.0, 0.3, 15.0, 9, 1.0, 1.0),
    ("claude-haiku-5-5", 0.1, 0.01, 0.5, 1, 5.0, 5.0),
    ("claude-haiku-4-5", 1.0, 0.1, 5.0, 9, 1.0, 1.0),
    ("gpt-6.3-astra", 8.0, 0.4, 40.0, 2, 2.0, 1.5),
    ("gpt-6.2-astra", 8.0, 0.4, 40.0, 2, 2.0, 1.5),
    ("gpt-6.2-sol", 2.0, 0.1, 10.0, 2, 2.0, 1.5),
    ("gpt-6.1-sol", 2.0, 0.1, 10.0, 2, 2.0, 1.5),
    ("gpt-6.1-terra", 1.0, 0.05, 5.0, 2, 2.0, 1.5),
    ("gpt-6-astra", 10.0, 1.0, 50.0, 2, 2.0, 1.5),
    ("gpt-6-sol", 2.0, 0.2, 10.0, 2, 2.0, 1.5),
    ("gpt-6-luna", 0.1, 0.01, 0.5, 2, 2.0, 1.5),
    ("gpt-5.6-sol", 5.0, 0.5, 30.0, 2, 2.0, 1.5),
    ("gpt-5.6-terra", 2.0, 0.2, 12.0, 2, 2.0, 1.5),
    ("gpt-5.6-luna", 0.2, 0.02, 1.2, 2, 2.0, 1.5),
    ("gpt-5.5", 5.0, 0.5, 30.0, 2, 2.0, 1.5),
    ("gpt-5.5-pro", 30.0, 30.0, 180.0, 2, 2.0, 1.5),
    ("gpt-5.4", 2.5, 0.25, 15.0, 2, 2.0, 1.5),
    ("gpt-5.4-pro", 30.0, 30.0, 180.0, 2, 2.0, 1.5),
    ("gpt-5.4-mini", 0.75, 0.075, 4.5, 9, 1.0, 1.0),
    ("gpt-5.4-nano", 0.2, 0.02, 1.25, 9, 1.0, 1.0),
    ("gpt-5.3-codex", 1.75, 0.175, 14.0, 9, 1.0, 1.0),
    ("gpt-5.2", 1.75, 0.175, 14.0, 9, 1.0, 1.0),
    ("gpt-5.2-pro", 21.0, 21.0, 168.0, 9, 1.0, 1.0),
    ("gpt-5.1", 1.25, 0.125, 10.0, 9, 1.0, 1.0),
    ("gpt-4.1", 2.0, 0.5, 8.0, 9, 1.0, 1.0),
    ("gpt-4.1-mini", 0.4, 0.1, 1.6, 9, 1.0, 1.0),
    ("gpt-4o", 2.5, 1.25, 10.0, 9, 1.0, 1.0),
    ("gpt-4o-mini", 0.15, 0.075, 0.6, 9, 1.0, 1.0),
    ("chat-latest", 5.0, 0.5, 30.0, 9, 1.0, 1.0),
];

/// A chat file doesn't say what a chat would have cost, so chats count at the price of the everyday model.
const EVERYDAY: [(&str, &str); 2] = [("claude-chat", "claude-sonnet-5-6"), ("chatgpt", "gpt-6.1-sol")];

fn price(model: &str) -> Option<&'static Price> {
    // A date can follow the name: claude-haiku-4-5-20251001, gpt-5.1-2025-11-13.
    PRICES.iter().find(|p| model.strip_prefix(p.0).is_some_and(|rest| rest.is_empty() || rest.starts_with("-20")))
}

fn cost(u: &Used) -> Option<f64> {
    let everyday = || EVERYDAY.iter().find(|e| e.0 == u.tool).and_then(|e| price(e.1));
    let &(_, input, read, output, limit, more_in, more_out) = price(&u.model).or_else(everyday)?;
    let (a, b) = if u.long >= limit { (more_in, more_out) } else { (1.0, 1.0) };
    let sum = a * (input * (u.input as f64 + 1.25 * u.write5 as f64 + 2.0 * u.write1 as f64) + read * u.read as f64) + b * output * u.output as f64;
    Some(sum * if u.fast { 2.0 } else { 1.0 } / 1e6)
}

/// What one short question to a model cost.
pub fn dollars(model: &str, input: u64, read: u64, output: u64) -> Option<f64> {
    cost(&Used { model: model.into(), input, read, output, ..Default::default() })
}

/// Puts prices on the groups from the database and joins those that differ only in price.
fn priced(groups: Vec<Used>) -> Vec<Used> {
    let mut all: Vec<Used> = Vec::new();
    for mut g in groups {
        g.cost = cost(&g);
        match all.last_mut() {
            Some(l) if (&l.day, &l.tool, &l.model) == (&g.day, &g.tool, &g.model) => {
                l.calls += g.calls;
                l.input += g.input;
                l.write5 += g.write5;
                l.write1 += g.write1;
                l.read += g.read;
                l.output += g.output;
                l.cost = l.cost.zip(g.cost).map(|(a, b)| a + b);
            }
            _ => all.push(g),
        }
    }
    all
}

fn day(time: &str) -> Option<String> {
    Some(DateTime::parse_from_rfc3339(time).ok()?.with_timezone(&Local).date_naive().to_string())
}

#[derive(Deserialize)]
struct Line {
    r#type: String,
    timestamp: Option<String>,
    message: Option<Message>,
}
#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: Option<Usage>,
}
#[derive(Deserialize)]
struct Usage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    cache_creation: Option<Stay>,
    speed: Option<String>,
}
#[derive(Deserialize)]
struct Stay {
    ephemeral_1h_input_tokens: Option<u64>,
}

fn has(line: &[u8], what: &[u8]) -> bool {
    memchr::memmem::find(line, what).is_some()
}

fn claude(line: &[u8]) -> Option<Call> {
    // Most lines are texts and pictures, some of them megabytes long.
    if !has(line, b"\"usage\"") {
        return None;
    }
    let l: Line = serde_json::from_slice(line).ok()?;
    let m = l.message.filter(|_| l.r#type == "assistant")?;
    let (u, model) = (m.usage?, m.model?);
    // Notes of the program itself come from "<synthetic>".
    if model.starts_with('<') {
        return None;
    }
    let n = |v: Option<u64>| v.unwrap_or(0);
    let write1 = n(u.cache_creation.and_then(|c| c.ephemeral_1h_input_tokens));
    Some(Call {
        id: m.id?,
        day: day(&l.timestamp?)?,
        tool: "claude-code",
        model,
        input: n(u.input_tokens),
        write5: n(u.cache_creation_input_tokens).saturating_sub(write1),
        write1,
        read: n(u.cache_read_input_tokens),
        output: n(u.output_tokens),
        fast: u.speed.as_deref() == Some("fast"),
    })
}

/// `model` is the one of the turn, which an earlier line names.
fn codex(line: &[u8], model: &mut String) -> Option<Call> {
    let head = &line[..line.len().min(400)];
    if has(head, b"\"turn_context\"") {
        let l: Value = serde_json::from_slice(line).ok()?;
        if let Some(m) = l["payload"]["model"].as_str().filter(|_| l["type"] == "turn_context") {
            *model = m.into();
        }
        return None;
    }
    if !has(head, b"\"token_count\"") {
        return None;
    }
    let l: Value = serde_json::from_slice(line).ok()?;
    let info = l["payload"].as_object().filter(|p| p.get("type").is_some_and(|t| t == "token_count"))?.get("info")?;
    let (all, last) = (&info["total_token_usage"], &info["last_token_usage"]);
    let n = |v: &Value, key: &str| v[key].as_u64().unwrap_or(0);
    let (input, read, write, output) = (n(last, "input_tokens"), n(last, "cached_input_tokens"), n(last, "cache_write_input_tokens"), n(last, "output_tokens"));
    // A limit alone is noted this way too.
    if input + output == 0 {
        return None;
    }
    Some(Call {
        // The count so far names the answer: a repeat has the same one, and so has the copy a helper starts with.
        id: format!("codex {} {} {} {input} {read} {output}", n(all, "input_tokens"), n(all, "cached_input_tokens"), n(all, "output_tokens")),
        day: day(l["timestamp"].as_str()?)?,
        tool: "codex",
        model: model.clone(),
        input: input.saturating_sub(read + write),
        write5: write,
        read,
        output,
        ..Call::default()
    })
}

/// How far a file was read, and the model at that point.
pub type Mark = (u64, String);

/// The calls in the part of a file after `from`, and how far that goes.
fn read(file: &Path, is_codex: bool, from: Mark) -> std::io::Result<(Vec<Call>, Mark)> {
    let mut f = File::open(file)?;
    let packed = file.extension().is_some_and(|e| e == "zst");
    let len = f.metadata()?.len();
    // Only a packed file is read as a whole. One that shrank is a new one.
    let (mut at, mut model) = if packed || from.0 > len { (0, String::new()) } else { from };
    f.seek(SeekFrom::Start(at))?;
    let source: Box<dyn Read> = if packed { Box::new(ruzstd::decoding::StreamingDecoder::new(f).map_err(std::io::Error::other)?) } else { Box::new(f) };
    let (mut source, mut line, mut calls) = (BufReader::with_capacity(1 << 18, source), Vec::new(), Vec::new());
    while source.read_until(b'\n', &mut line)? > 0 {
        // The end of a line that is still being written comes the next time.
        if !packed && line.last() != Some(&b'\n') {
            break;
        }
        calls.extend(if is_codex { codex(&line, &mut model) } else { claude(&line) });
        at += line.len() as u64;
        line.clear();
    }
    Ok((calls, (if packed { len } else { at }, model)))
}

fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&e.path(), found),
            Ok(t) if t.is_file() && [".jsonl", ".jsonl.zst"].iter().any(|end| e.file_name().to_string_lossy().ends_with(end)) => found.push(e.path()),
            _ => {}
        }
    }
}

/// Reads what is new in the session files, and in chat files among the downloads.
fn refresh(home: &Path, downloads: Option<&Path>, db: &Mutex<Db>) -> Result<(), String> {
    let folder = |var: &str, name: &str| std::env::var_os(var).filter(|v| !v.is_empty()).map_or_else(|| home.join(name), PathBuf::from);
    let codex_home = folder("CODEX_HOME", ".codex");
    let mut files = Vec::new();
    for (is_codex, dir) in [(false, folder("CLAUDE_CONFIG_DIR", ".claude").join("projects")), (true, codex_home.join("sessions")), (true, codex_home.join("archived_sessions"))] {
        let mut found = Vec::new();
        walk(&dir, &mut found);
        // By name is by time, so an answer counts for the day it was first seen on.
        found.sort();
        files.extend(found.into_iter().map(|f| (is_codex, f)));
    }
    let marks: HashMap<String, Mark> = lock(db).ai_marks().map_err(|e| e.to_string())?;
    let mut failed = 0;
    for (is_codex, file) in files {
        let name = file.to_string_lossy().into_owned();
        let mark = marks.get(&name).cloned().unwrap_or_default();
        if file.metadata().is_ok_and(|m| m.len() == mark.0) {
            continue;
        }
        match read(&file, is_codex, mark) {
            Ok((calls, mark)) => lock(db).save_ai(&calls, Some((&name, &mark))).map_err(|e| e.to_string())?,
            Err(_) => failed += 1,
        }
    }
    for file in downloads.and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
        let (path, name) = (file.path(), file.file_name().to_string_lossy().to_lowercase());
        let (key, Ok(m)) = (path.to_string_lossy().into_owned(), file.metadata()) else { continue };
        let fits = m.is_file() && (name.ends_with(".zip") || name.starts_with("conversations") && name.ends_with(".json"));
        if fits && marks.get(&key).is_none_or(|k| k.0 != m.len()) {
            // Any other file has no chats in it. That is noted too, so it isn't opened again.
            let calls = chats_in(&path).unwrap_or_default();
            lock(db).save_ai(&calls, Some((&key, &(m.len(), String::new())))).map_err(|e| e.to_string())?;
        }
    }
    if failed > 0 { Err(format!("{failed} session files could not be read")) } else { Ok(()) }
}

static BUSY: AtomicBool = AtomicBool::new(false);
static DONE: Mutex<Option<Instant>> = Mutex::new(None);
static ERROR: Mutex<Option<String>> = Mutex::new(None);

fn start(app: &AppHandle, core: Arc<Core>) {
    // The page asks again and again while it waits, and that is no reason to read again.
    if lock(&DONE).is_none_or(|d| d.elapsed() > Duration::from_secs(10)) && !BUSY.swap(true, Ordering::Relaxed) {
        let (home, downloads) = (app.path().home_dir(), app.path().download_dir());
        std::thread::spawn(move || {
            *lock(&ERROR) = home.map_err(|e| e.to_string()).and_then(|h| refresh(&h, downloads.ok().as_deref(), &core.db)).err();
            *lock(&DONE) = Some(Instant::now());
            BUSY.store(false, Ordering::Relaxed);
        });
    }
}

/// Claude Code deletes old sessions, so they are counted whether or not someone opens the page.
pub fn watch(app: AppHandle, core: Arc<Core>) {
    // The start of the app itself comes first.
    std::thread::sleep(Duration::from_secs(20));
    loop {
        start(&app, core.clone());
        std::thread::sleep(Duration::from_secs(3600));
    }
}

/// What is known now. New numbers are there the next time the page asks.
#[tauri::command(async)]
pub fn get_tokens(app: AppHandle, core: State<Arc<Core>>) -> Result<Tokens, String> {
    start(&app, core.inner().clone());
    // Asked before the numbers are read, so the last ones are never missed.
    let busy = BUSY.load(Ordering::Relaxed);
    let used = priced(lock(&core.db).ai_used().map_err(|e| e.to_string())?);
    Ok(Tokens { busy, error: lock(&ERROR).clone(), used })
}

#[derive(Deserialize)]
struct Chat {
    chat_messages: Option<Vec<ClaudeMessage>>,
    mapping: Option<HashMap<String, Node>>,
}
#[derive(Deserialize)]
struct ClaudeMessage {
    uuid: String,
    sender: String,
    created_at: String,
    #[serde(default)]
    text: Value,
    #[serde(default)]
    content: Value,
}
#[derive(Deserialize)]
struct Node {
    message: Option<GptMessage>,
}
#[derive(Deserialize)]
struct GptMessage {
    id: String,
    author: Author,
    create_time: Option<f64>,
    #[serde(default)]
    content: Value,
    #[serde(default)]
    metadata: Value,
}
#[derive(Deserialize)]
struct Author {
    role: String,
}

/// shortcut: four bytes to a token is a rule of thumb, the makers' own counters would be needed for more.
fn estimate<'a>(texts: impl Iterator<Item = &'a str>) -> u64 {
    (texts.map(str::len).sum::<usize>() as u64).div_ceil(4)
}

fn chats(file: impl Read) -> Result<Vec<Call>, String> {
    let mut calls = Vec::new();
    // Big accounts get several files, which arrive here one after the other.
    for list in serde_json::Deserializer::from_reader(BufReader::new(file)).into_iter::<Vec<Chat>>() {
        for chat in list.map_err(|_| "This is not a chat file from Claude or ChatGPT")? {
            for m in chat.chat_messages.into_iter().flatten() {
                let parts = estimate(m.content.as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()));
                let (n, mine) = (if parts > 0 { parts } else { estimate(m.text.as_str().into_iter()) }, m.sender == "human");
                if let (Some(day), true) = (day(&m.created_at), n > 0) {
                    calls.push(Call { id: m.uuid, day, tool: "claude-chat", model: String::new(), input: if mine { n } else { 0 }, output: if mine { 0 } else { n }, ..Call::default() });
                }
            }
            for m in chat.mapping.into_iter().flatten().filter_map(|(_, n)| n.message) {
                let n = estimate(m.content["parts"].as_array().into_iter().flatten().filter_map(Value::as_str));
                let mine = m.author.role == "user";
                let time = m.create_time.and_then(|t| DateTime::from_timestamp(t as i64, 0));
                if let (Some(time), true, true) = (time, n > 0, mine || m.author.role == "assistant") {
                    let model = m.metadata["model_slug"].as_str().unwrap_or_default().into();
                    calls.push(Call { id: m.id, day: time.with_timezone(&Local).date_naive().to_string(), tool: "chatgpt", model, input: if mine { n } else { 0 }, output: if mine { 0 } else { n }, ..Call::default() });
                }
            }
        }
    }
    if calls.is_empty() { Err("No chats found in this file".into()) } else { Ok(calls) }
}

fn chats_in(file: &Path) -> Result<Vec<Call>, String> {
    if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
        return chats(File::open(file).map_err(|e| e.to_string())?);
    }
    // Windows has its own tar, and that opens zip files too.
    let root = std::env::var("SystemRoot").map_err(|e| e.to_string())?;
    let mut tar = Command::new(format!(r"{root}\System32\tar.exe")).arg("-xOf").arg(file).arg("*conversations*.json").creation_flags(NO_CONSOLE).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let found = chats(tar.stdout.take().expect("it is piped"));
    let _ = tar.wait();
    found
}

/// None when the person closes the window without choosing.
fn choose(owner: isize) -> windows::core::Result<Option<PathBuf>> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("ZIP, JSON"), pszSpec: w!("*.zip;*.json") }])?;
        match dialog.Show(Some(HWND(owner as _))) {
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
            other => other?,
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_string();
        CoTaskMemFree(Some(name.0 as _));
        Ok(Some(PathBuf::from(path?)))
    }
}

/// Counts the chats in a file the person chooses, and says how many messages those are.
#[tauri::command(async)]
pub fn add_chats(window: WebviewWindow, core: State<Arc<Core>>) -> Result<Option<usize>, String> {
    let owner = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
    // A thread of its own, as the window for choosing needs one that nothing else has set up.
    let file = std::thread::spawn(move || choose(owner)).join().map_err(|_| "The window for choosing a file did not open")?.map_err(|e| e.message())?;
    let Some(file) = file else { return Ok(None) };
    let calls = chats_in(&file)?;
    lock(&core.db).save_ai(&calls, None).map_err(|e| e.to_string())?;
    Ok(Some(calls.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"{"type":"assistant","timestamp":"2026-12-30T12:00:00.000Z","message":{"id":"msg_1","model":"claude-opus-5-6","content":[{"type":"text","text":"\"usage\""}],"usage":{"input_tokens":2,"output_tokens":OUT,"cache_creation_input_tokens":300,"cache_read_input_tokens":4000,"cache_creation":{"ephemeral_5m_input_tokens":100,"ephemeral_1h_input_tokens":200},"speed":"standard"}}}"#;
    const COUNT: &str = r#"{"timestamp":"2026-11-13T12:00:00.000Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":TOTAL,"cached_input_tokens":60,"output_tokens":9},"last_token_usage":{"input_tokens":100,"cached_input_tokens":60,"output_tokens":9,"reasoning_output_tokens":4}}}}"#;
    const TURN: &str = r#"{"timestamp":"2026-11-13T12:00:00.000Z","type":"turn_context","payload":{"model":"gpt-6.1-sol"}}"#;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tokens-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_answer_counts_once_with_its_last_numbers() {
        let dir = folder("claude");
        let (a, b) = (dir.join("a.jsonl"), dir.join("b.jsonl"));
        let user = r#"{"type":"user","message":{"content":"\"usage\""}}"#;
        std::fs::write(&a, format!("{}\n{user}\nnot json \"usage\"\n{}\n{}", ANSWER.replace("OUT", "1"), ANSWER.replace("OUT", "50"), ANSWER.replace("OUT", "70"))).unwrap();
        std::fs::write(&b, format!("{}\n", ANSWER.replace("OUT", "50"))).unwrap();
        let mut db = Db::memory();
        let (calls, mark) = read(&a, false, Mark::default()).unwrap();
        assert_eq!(calls.len(), 2, "the last line is not finished yet");
        db.save_ai(&calls, Some(("a", &mark))).unwrap();
        db.save_ai(&read(&b, false, Mark::default()).unwrap().0, None).unwrap();
        let used = priced(db.ai_used().unwrap());
        assert_eq!(used.len(), 1);
        let u = &used[0];
        assert_eq!((u.calls, u.input, u.write5, u.write1, u.read, u.output), (1, 2, 100, 200, 4000, 50));
        assert!((u.cost.unwrap() - (2.0 * 4.0 + 100.0 * 5.0 + 200.0 * 8.0 + 4000.0 * 0.2 + 50.0 * 20.0) / 1e6).abs() < 1e-12);
        std::fs::write(&a, std::fs::read_to_string(&a).unwrap() + "\n").unwrap();
        let (more, end) = read(&a, false, db.ai_marks().unwrap()["a"].clone()).unwrap();
        assert_eq!((more.len(), more[0].output, end.0), (1, 70, a.metadata().unwrap().len()), "only what is new is read");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn codex_repeats_and_copies_count_once() {
        let mut model = String::new();
        assert!(codex(TURN.as_bytes(), &mut model).is_none());
        let first = codex(COUNT.replace("TOTAL", "100").as_bytes(), &mut model).unwrap();
        assert_eq!((first.model.as_str(), first.input, first.read, first.output), ("gpt-6.1-sol", 40, 60, 9));
        let next = codex(COUNT.replace("TOTAL", "200").as_bytes(), &mut model).unwrap();
        let mut db = Db::memory();
        db.save_ai(&[first.clone(), first, next], None).unwrap();
        assert_eq!(priced(db.ai_used().unwrap())[0].calls, 2);
        assert!(codex(br#"{"timestamp":"2026-11-13T12:00:00Z","type":"event_msg","payload":{"type":"token_count","info":null}}"#, &mut model).is_none());
    }

    #[test]
    fn prices_follow_the_name_and_the_length() {
        assert_eq!(price("claude-opus-4-20250514").unwrap().1, 15.0);
        assert_eq!(price("claude-opus-4-8").unwrap().1, 5.0);
        assert_eq!(price("gpt-5.4-mini").unwrap().1, 0.75);
        assert!(price("codex-auto-review").is_none() && price("gpt-5.4-other").is_none());
        let of = |model: &str, long| cost(&Used { model: model.into(), input: 1_000_000, output: 1_000_000, long, ..Used::default() }).unwrap();
        assert_eq!((of("gpt-6.1-sol", 1), of("gpt-6.1-sol", 2)), (12.0, 19.0));
        assert_eq!((of("claude-haiku-5-5", 0), of("claude-haiku-5-5", 1)), (0.6, 3.0));
        let mut db = Db::memory();
        let call = |id: &str, model: &str, input| Call { id: id.into(), day: "2026-12-01".into(), tool: "codex", model: model.into(), input, ..Call::default() };
        db.save_ai(&[call("a", "gpt-6.1-sol", 272_000), call("b", "gpt-6.1-sol", 272_001), call("c", "codex-auto-review", 5)], None).unwrap();
        let used = priced(db.ai_used().unwrap());
        assert_eq!(used.iter().map(|u| (u.calls, u.cost.is_some())).collect::<Vec<_>>(), [(1, false), (2, true)]);
        assert!((used[1].cost.unwrap() - (272_000.0 * 2.0 + 272_001.0 * 4.0) / 1e6).abs() < 1e-9);
    }

    #[test]
    fn chat_files_are_estimated() {
        let dir = folder("chats");
        std::fs::write(dir.join("conversations.json"), r#"[{"uuid":"c","name":"x","chat_messages":[{"uuid":"1","sender":"human","created_at":"2026-05-01T10:00:00Z","text":"12345678","content":[]},{"uuid":"2","sender":"assistant","created_at":"2026-05-01T10:00:05.123456Z","text":"","content":[{"type":"text","text":"1234"},{"type":"tool_use","text":null}]}]}]"#).unwrap();
        std::fs::write(dir.join("conversations-001.json"), r#"[{"title":"x","mapping":{"r":{"id":"r","message":null},"a":{"message":{"id":"3","author":{"role":"user"},"create_time":1770000000.5,"content":{"content_type":"text","parts":["1234",{"asset":"x"}]},"metadata":{}}},"b":{"message":{"id":"4","author":{"role":"assistant"},"create_time":1770000001.0,"content":{"parts":["12345"]},"metadata":{"model_slug":"gpt-5-2"}}},"s":{"message":{"id":"5","author":{"role":"system"},"create_time":null,"content":{"parts":["secret"]}}}}}]"#).unwrap();
        std::fs::write(dir.join("users.json"), "{}").unwrap();
        let zip = dir.join("export.zip");
        let root = std::env::var("SystemRoot").unwrap();
        assert!(Command::new(format!(r"{root}\System32\tar.exe")).current_dir(&dir).args(["-a", "-cf", "export.zip", "conversations.json", "conversations-001.json", "users.json"]).status().unwrap().success());
        let mut calls = chats_in(&zip).unwrap();
        calls.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(calls.iter().map(|c| (c.tool, c.input, c.output)).collect::<Vec<_>>(), [("claude-chat", 2, 0), ("claude-chat", 0, 1), ("chatgpt", 1, 0), ("chatgpt", 0, 2)]);
        assert!(cost(&Used { tool: "chatgpt".into(), model: "gpt-5-2".into(), input: 5, ..Used::default() }).is_some());
        assert!(chats_in(&dir.join("users.json")).is_err());
        std::fs::write(dir.join("other.zip"), "not a zip").unwrap();
        let db = Mutex::new(Db::memory());
        for _ in 0..2 {
            refresh(&dir, Some(&dir), &db).unwrap();
            assert_eq!(lock(&db).ai_used().unwrap().iter().map(|u| u.calls).sum::<u64>(), 4, "the ZIP and the files in it are the same chats");
        }
        assert_eq!(lock(&db).ai_marks().unwrap().len(), 4, "users.json is no chat file");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Prints totals to compare with another count. Reads this PC's session files, writes nothing.
    #[test]
    #[ignore = "reads the session files of this PC"]
    fn totals_of_this_pc() {
        let (db, start) = (Mutex::new(Db::memory()), Instant::now());
        refresh(Path::new(&std::env::var("USERPROFILE").unwrap()), None, &db).unwrap();
        println!("first {:?}", start.elapsed());
        let start = Instant::now();
        refresh(Path::new(&std::env::var("USERPROFILE").unwrap()), None, &db).unwrap();
        println!("again {:?}", start.elapsed());
        let mut all: HashMap<String, Used> = HashMap::new();
        for u in priced(lock(&db).ai_used().unwrap()) {
            let a = all.entry(format!("{} {}", u.tool, u.model)).or_default();
            (a.calls, a.input, a.write5, a.write1, a.read, a.output) = (a.calls + u.calls, a.input + u.input, a.write5 + u.write5, a.write1 + u.write1, a.read + u.read, a.output + u.output);
            a.cost = u.cost.map(|c| c + a.cost.unwrap_or(0.0));
        }
        for (k, a) in all {
            println!("{k}: calls {} in {} w5 {} w1 {} read {} out {} cost {:?}", a.calls, a.input, a.write5, a.write1, a.read, a.output, a.cost);
        }
    }
}
