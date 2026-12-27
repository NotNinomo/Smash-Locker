//! Does a mod work? The game itself, started out of sight on a copy of its folders, says.
//!
//! The copy (mods/.locker/sandbox) is made of links: it takes next to no space, has saves, settings and reports of its
//! own, and nothing the player has is written to. The game runs with no window and no sound at low priority, walks its own
//! menus into a match with the costumes being tested, and saves pictures of it.
use crate::{game::{games, players_game, Game}, manifest::Manifest};
use anyhow::{bail, Context, Result};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static OURS: Lazy<Mutex<HashSet<u32>>> = Lazy::new(Default::default);
/// One test at a time: they share the copy.
static ONE: Lazy<Mutex<()>> = Lazy::new(Default::default);

pub fn is_ours(pid: u32) -> bool {
    OURS.lock().contains(&pid)
}

const VERSION: &str = "2";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pick {
    pub fighter: String,
    pub slot: u16,
}

#[derive(Clone, Debug)]
pub struct Plan {
    /// (the folder's name in mods/, where it is), the first one's files winning
    pub mods: Vec<(String, PathBuf)>,
    pub picks: Vec<Pick>,
    pub stage: Option<String>,
    pub frames: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// "ok" | "crashed" | "froze" | "slow" | "stopped" | "busy" | "setup"
    pub result: String,
    pub detail: String,
    pub seconds: f32,
    /// How far it got: "start" | "menus" | "fight" | "end"
    pub reached: String,
    pub shots: Vec<PathBuf>,
    /// The plugin's file or mod the crash report names.
    pub plugin: Option<String>,
    pub report: Option<PathBuf>,
}

impl Outcome {
    pub fn ok(&self) -> bool {
        self.result == "ok"
    }
    pub fn failed(&self) -> bool {
        matches!(self.result.as_str(), "crashed" | "froze" | "slow")
    }
}

fn is_link(p: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::symlink_metadata(p).map_or(false, |m| m.file_attributes() & 0x400 != 0)
}

/// Deletes a folder of ours without ever going through a link in it.
pub fn remove_tree(p: &Path) -> std::io::Result<()> {
    if is_link(p) {
        return std::fs::remove_dir(p).or_else(|_| std::fs::remove_file(p));
    }
    if !p.is_dir() {
        return if p.exists() { std::fs::remove_file(p) } else { Ok(()) };
    }
    for e in std::fs::read_dir(p)? {
        let e = e?;
        let q = e.path();
        if is_link(&q) || e.file_type()?.is_dir() {
            remove_tree(&q)?;
        } else if std::fs::remove_file(&q).is_err() {
            // (deleting one name of a hard-linked, read-only file)
            use std::os::windows::fs::MetadataExt;
            let m = std::fs::metadata(&q)?;
            if m.file_attributes() & 1 != 0 && m.len() > 0 {
                return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, format!("{} is read-only", q.display())));
            }
            std::fs::remove_file(&q)?;
        }
    }
    std::fs::remove_dir(p)
}

fn junction(src: &Path, dst: &Path) -> Result<()> {
    if !src.is_dir() || dst.symlink_metadata().is_ok() {
        return Ok(());
    }
    junction::create(src, dst).with_context(|| format!("linking {}", src.display()))
}

fn copy_tree(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)?.flatten() {
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_tree(&e.path(), &to)?;
        } else {
            std::fs::copy(e.path(), &to)?;
        }
    }
    Ok(())
}

fn same_file_state(a: &Path, b: &Path) -> bool {
    let m = |p: &Path| std::fs::metadata(p).ok().and_then(|m| Some((m.len(), m.modified().ok()?)));
    matches!((m(a), m(b)), (Some(x), Some(y)) if x == y)
}

/// A hard link to a file the game only reads, replaced when the original was.
fn hard(src: &Path, dst: &Path) -> Result<()> {
    if dst.exists() {
        if same_file_state(src, dst) {
            return Ok(());
        }
        std::fs::remove_file(dst)?;
    }
    if std::fs::hard_link(src, dst).is_err() {
        if std::fs::metadata(src)?.len() > 256 << 20 {
            bail!("test launches need the mods folder on the same drive as the game");
        }
        std::fs::copy(src, dst).with_context(|| format!("copying {}", src.display()))?;
    }
    Ok(())
}

fn entries(d: &Path) -> Vec<std::fs::DirEntry> {
    std::fs::read_dir(d).map(|r| r.flatten().collect()).unwrap_or_default()
}

pub fn sandbox(game: &Game) -> PathBuf {
    game.locker().join("sandbox")
}

/// Makes the copy, or brings it up to date with the player's own folders.
fn prepare(game: &Game, step: &dyn Fn(&str)) -> Result<PathBuf> {
    let (root, b) = (&game.root, sandbox(game));
    let mark = b.join("version.txt");
    if b.exists() && std::fs::read_to_string(&mark).map_or(true, |v| v.trim() != VERSION) {
        step("Updating the test copy");
        // (the shader list is what takes long to make, and is the same in every version)
        for e in entries(&b).into_iter().filter(|e| e.file_name() != "shadercache") {
            remove_tree(&e.path())?;
        }
    }
    for d in ["dump/modules", "dump/nro", "dump/skyline", "dump/mods", "mods", "reports", "shots", "build/nro", "shadercache", "cache"] {
        std::fs::create_dir_all(b.join(d))?;
    }
    for d in ["skyline", "third_party", "media", "tools", "runtime", "locales", "deps"] {
        junction(&root.join(d), &b.join(d))?;
    }
    // files the game reads and nothing writes are links; what applying mods writes is copied
    for d in ["dump/modules", "dump/nro"] {
        for e in entries(&root.join(d)) {
            let (n, to) = (e.file_name().to_string_lossy().to_string(), b.join(d).join(e.file_name()));
            let fixed = n.starts_with("lua2cpp_") || n.ends_with(".nca") || n.ends_with(".bin") && !n.ends_with(".reloc.bin") || matches!(n.as_str(), "main.reloc.bin" | "sdk.reloc.bin" | "subsdk0.reloc.bin");
            if e.file_type()?.is_dir() {
                junction(&e.path(), &to)?;
            } else if fixed {
                hard(&e.path(), &to)?;
            } else {
                std::fs::copy(e.path(), &to)?;
            }
        }
    }
    for e in entries(&root.join("build")) {
        let (n, to) = (e.file_name().to_string_lossy().to_string(), b.join("build").join(e.file_name()));
        if e.file_type()?.is_dir() {
            match n.as_str() {
                "plugins" => copy_tree(&e.path(), &to)?,
                "nro" => for m in entries(&e.path()) {
                    if m.file_type()?.is_dir() { junction(&m.path(), &to.join(m.file_name()))?; } else { std::fs::copy(m.path(), to.join(m.file_name()))?; }
                },
                _ => junction(&e.path(), &to)?,
            }
        } else if n.ends_with(".exe") || n.ends_with(".dll") || n.ends_with(".img") || n.ends_with(".lib") {
            hard(&e.path(), &to)?;
        } else if !n.starts_with("play.") && e.metadata()?.len() < 64 << 20 {
            std::fs::copy(e.path(), &to)?;
        }
    }
    for d in ["dump/skyline", "save", "config"] {
        if root.join(d).is_dir() {
            let _ = remove_tree(&b.join(d));
            copy_tree(&root.join(d), &b.join(d))?;
        }
    }
    shaders(&root.join("dump").join("shadercache"), &b.join("shadercache"), step)?;
    std::fs::write(&mark, VERSION)?;
    Ok(b)
}

/// The compiled shaders the player's game has, so a test needn't make them again.
fn shaders(src: &Path, dst: &Path, step: &dyn Fn(&str)) -> Result<()> {
    if !src.is_dir() {
        return Ok(());
    }
    let have: HashSet<String> = entries(dst).iter().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    let names: Vec<String> = entries(src).iter().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    let newest = names.iter().filter(|n| n.ends_with(".spv")).filter_map(|n| n.split('_').next()).max().unwrap_or("").to_string();
    let todo: Vec<&String> = names.iter().filter(|n| n.ends_with(".spv") && n.starts_with(&format!("{newest}_")) && !have.contains(*n)).collect();
    if todo.len() > 2000 {
        step("Setting up the test copy (first time only)");
    }
    todo.par_iter().for_each(|n| { let _ = std::fs::hard_link(src.join(n), dst.join(n)); });
    for n in names.iter().filter(|n| n.starts_with("vulkan") || n.ends_with(".txt")) {
        if !have.contains(n) || !todo.is_empty() {
            let _ = std::fs::copy(src.join(n), dst.join(n));
        }
    }
    Ok(())
}

/// The mods the copy's game will see, applied by OpenSmash's own tool.
fn put_mods(b: &Path, game: &Game, plan: &Plan, step: &dyn Fn(&str)) -> Result<()> {
    let dir = b.join("mods");
    for e in entries(&dir) {
        remove_tree(&e.path())?;
    }
    let mut order = vec![];
    let mut mods = serde_json::Map::new();
    let real = Manifest::load(game).ok();
    for (name, folder) in &plan.mods {
        let src = folder.canonicalize().map(|p| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\").to_string())).unwrap_or(folder.clone());
        junction::create(&src, dir.join(name)).with_context(|| format!("linking {name}"))?;
        let mut e = real.as_ref().and_then(|m| m.entry(name).cloned()).unwrap_or(json!({}));
        e["enabled"] = json!(true);
        mods.insert(name.clone(), e);
        order.push(name.clone());
    }
    std::fs::write(dir.join("mods.json"), serde_json::to_vec(&json!({"order": order, "mods": mods, "code_patches": true}))?)?;
    let _ = std::fs::remove_file(b.join("dump/mods/apply_pending"));
    step("Applying the mods to the test copy");
    let copy = Game { root: b.to_path_buf() };
    let python = game.python()?;
    copy.tool_with(&python, "os_mods.py", &["apply"], |l| if l.starts_with("translating") || l.contains("percent") { step("Building its plugin for the test") })?;
    Ok(())
}

fn menus(game: &Game) -> Result<String> {
    let t = std::fs::read_to_string(game.root.join("tools").join("dev").join("pipeline_sweep.py")).unwrap_or_default();
    let t = t.replace("\r\n", "\n");
    if let Some(m) = t.split("MENUS = \"\"\"").nth(1).and_then(|r| r.split("\"\"\"").next()) {
        return Ok(m.to_string());
    }
    Ok("\n@movie\n@draws:430-520/30\n30:A\n@until:400-3000/40:A/150\n300:A\n300:A\n300:A\n@until:3000-3400/30:A/300\n60:SUP/30 20:SLEFT/18 30:A\n90:PLUS\n100:A\n@fight\n240\n".into())
}

/// The first costume of each fighter in the match. The debug match knows costumes 0-7 only; an added one is reached the way
/// a new character's are, by counting from another first costume (dump/skyline/prcxml_redirects.txt).
fn starts(picks: &[Pick]) -> BTreeMap<String, u16> {
    let mut m: BTreeMap<String, u16> = BTreeMap::new();
    for who in picks.iter().map(|p| &p.fighter) {
        let of = || picks.iter().filter(|p| &p.fighter == who).map(|p| p.slot);
        if of().max().unwrap_or(0) > 7 {
            m.insert(who.clone(), of().min().unwrap_or(0));
        }
    }
    m
}

/// Whether these costumes can be in one match.
pub fn together(picks: &[Pick]) -> bool {
    picks.len() <= 4 && starts(picks).iter().all(|(who, s)| picks.iter().filter(|p| &p.fighter == who).all(|p| p.slot - s < 8))
}

/// Costumes sorted into as few matches as they fit in.
pub fn matches_for(picks: &[Pick]) -> Vec<Vec<Pick>> {
    let mut out: Vec<Vec<Pick>> = vec![];
    for p in picks {
        match out.iter_mut().find(|g| { let mut t = g.to_vec(); t.push(p.clone()); together(&t) }) {
            Some(g) => g.push(p.clone()),
            None => out.push(vec![p.clone()]),
        }
    }
    out
}

fn ui_name(id: &str) -> &str {
    crate::roster::find(id).map_or(id, |f| f.ui[0])
}

fn match_text(plan: &Plan, starts: &BTreeMap<String, u16>) -> String {
    let mut t = vec![];
    let mut picks = plan.picks.clone();
    if picks.is_empty() { picks.push(Pick { fighter: "mario".into(), slot: 0 }); }
    if picks.len() == 1 { picks.push(Pick { fighter: if picks[0].fighter == "mario" { "luigi" } else { "mario" }.into(), slot: 0 }); }
    for (i, p) in picks.iter().take(4).enumerate() {
        t.push(format!("p{0}={1},c{0}={2}", i + 1, ui_name(&p.fighter), p.slot - starts.get(&p.fighter).copied().unwrap_or(0)));
    }
    t.push("p2=cpu,cpu=3".into());
    t.push(format!("stage={},form=normal,stock=3,items=off", plan.stage.as_deref().unwrap_or("end")));
    t.join(",")
}

/// Runs one test. `step` is told what is going on; `stop` ends it.
pub fn run(game: &Game, plan: &Plan, stop: &AtomicBool, step: &dyn Fn(&str)) -> Result<Outcome> {
    let _one = ONE.lock();
    let t0 = Instant::now();
    let mut out = Outcome { reached: "start".into(), ..Default::default() };
    if game.running() {
        out.result = "busy".into();
        out.detail = "Your game is open. Close it to run a test.".into();
        return Ok(out);
    }
    if !game.exe().is_file() {
        bail!("the game isn't built yet: open the OpenSmash launcher once to finish its setup");
    }
    step("Getting the test copy ready");
    let b = prepare(game, step)?;
    if !together(&plan.picks) {
        bail!("those costumes can't be in one match");
    }
    put_mods(&b, game, plan, step)?;
    let first = starts(&plan.picks);
    if !first.is_empty() {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().append(true).create(true).open(b.join("dump/skyline/prcxml_redirects.txt"))?;
        for (who, n) in first.iter().filter(|x| *x.1 > 0) {
            writeln!(f, "{:#x} {n}", crate::hash::hash40(&format!("ui_chara_{}", ui_name(who))))?;
        }
    }
    if stop.load(Ordering::Relaxed) {
        out.result = "stopped".into();
        return Ok(out);
    }
    for d in ["shots", "reports"] {
        for e in entries(&b.join(d)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let log = b.join("test.log");
    let lf = std::fs::File::create(&log)?;
    let p = |s: &str| b.join(s).to_string_lossy().to_string();
    let mut cmd = Command::new(b.join("build").join("ssbu.exe"));
    for (k, _) in std::env::vars().filter(|(k, _)| k.starts_with("SSBU_")) {
        cmd.env_remove(k);
    }
    cmd.arg("dump\\modules").current_dir(&b).stdin(Stdio::null()).stdout(lf.try_clone()?).stderr(lf)
        .envs([("SSBU_HEADLESS", "1"), ("SSBU_VOLUME", "0"), ("SSBU_SPEED", "0"), ("SSBU_SKIP_MOVIES", "1"), ("SSBU_RENDERER", "vulkan"), ("SSBU_VK_MAKE_LOG", "0"),
            ("SSBU_RESULTS_LOBBY", "off"), ("SSBU_ERROR_DIALOG", "0"), ("SSBU_RB", "0"), ("SSBU_RUNAHEAD", "0"), ("SDL_AUDIO_DRIVER", "dummy"), ("SSBU_TESTRUN", "1"),
            ("SSBU_CAPTURE_EVERY", "0.5"), ("SSBU_CAPTURE_FROM", "40"), ("SSBU_CAPTURE_MAX", "6")])
        .env("SSBU_SHADER_CACHE", p("shadercache")).env("SSBU_DATA_ROOT", p("")).env("SSBU_CWD", p("")).env("SSBU_CAPTURE", p("shots"))
        .env("SSBU_SEQ", menus(game)?).env("SSBU_DEBUG_MATCH", match_text(plan, &first)).env("SSBU_DEBUG_END", plan.frames.to_string());
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000 | 0x4000); // no window, below normal priority
    }
    step("Starting the game out of sight");
    let started = std::time::SystemTime::now();
    let mut child = cmd.spawn().context("starting the test")?;
    let pid = child.id();
    OURS.lock().insert(pid);
    let (mut size, mut last, mut why) = (0u64, Instant::now(), "");
    let t1 = Instant::now();
    let mut tick = 0u32;
    let mut seen = String::new();
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        std::thread::sleep(Duration::from_millis(250));
        tick += 1;
        let now = std::fs::metadata(&log).map(|m| m.len()).unwrap_or(0);
        if now != size {
            use std::io::{Read, Seek, SeekFrom};
            if let Ok(mut f) = std::fs::File::open(&log) {
                let _ = f.seek(SeekFrom::Start(size));
                let mut new = vec![];
                let _ = f.read_to_end(&mut new);
                let new = String::from_utf8_lossy(&new).to_string();
                if new.contains("ARCropolis mounted mods") && out.reached == "start" { out.reached = "menus".into(); step("Walking the menus"); }
                if new.contains("[capture] vk_frame") && out.reached != "fight" { out.reached = "fight".into(); step("In a match"); }
                if new.contains("host exception 0x") { seen = "exception".into(); }
            }
            size = now;
            last = Instant::now();
        }
        if stop.load(Ordering::Relaxed) { why = "stopped"; }
        else if last.elapsed() > Duration::from_secs(if seen == "exception" { 25 } else { 60 }) { why = "froze"; }
        else if t1.elapsed() > Duration::from_secs(240) { why = "slow"; }
        else if tick % 8 == 0 && players_game() { why = "busy"; }
        if !why.is_empty() {
            let _ = child.kill();
            break child.wait()?;
        }
    };
    OURS.lock().remove(&pid);
    // (a crashing game starts a second one to write its report: the next test waits for it to be done)
    for _ in 0..40 {
        if !games().1 { break; }
        std::thread::sleep(Duration::from_millis(250));
    }
    out.seconds = t0.elapsed().as_secs_f32();
    let text = String::from_utf8_lossy(&std::fs::read(&log)?).to_string();
    let done = text.lines().rev().take(60).any(|l| l.contains("SSBU_DEBUG_END:") && l.contains("fight frames at frame"));
    if done { out.reached = "end".into(); }
    out.report = entries(&b.join("reports")).into_iter().filter(|e| e.file_name().to_string_lossy().starts_with("crash_") && e.path().extension().map_or(false, |x| x == "txt"))
        .filter(|e| e.metadata().and_then(|m| m.modified()).map_or(false, |m| m >= started)).map(|e| e.path()).next();
    if let Some(r) = &out.report {
        out.plugin = plugin_in(&String::from_utf8_lossy(&std::fs::read(r)?), &b.join("dump").join("skyline"));
    }
    out.result = match why {
        "busy" => { out.detail = "Your game opened, so the test stopped to get out of its way.".into(); "busy" }
        "stopped" => "stopped",
        _ if out.report.is_some() || (why.is_empty() && !(status.success() && done)) => { out.detail = crashed(&out.reached); "crashed" }
        "froze" if !done => { out.detail = "The game stopped responding.".into(); "froze" }
        "slow" => { out.detail = "It didn't get through a match in four minutes.".into(); "slow" }
        _ => "ok",
    }.into();
    out.shots = {
        let mut v: Vec<PathBuf> = entries(&b.join("shots")).into_iter().map(|e| e.path()).filter(|p| p.extension().map_or(false, |x| x == "bmp")).collect();
        v.sort();
        v
    };
    Ok(out)
}

fn crashed(reached: &str) -> String {
    match reached {
        "start" => "The game crashed while it was starting.",
        "menus" => "The game crashed on the way into a match.",
        _ => "The game crashed during the match.",
    }.into()
}

/// The mod whose plugin a crash report's backtrace is in.
pub fn plugin_in(report: &str, skyline: &Path) -> Option<String> {
    let map: serde_json::Value = serde_json::from_slice(&std::fs::read(skyline.join("plugins.json")).ok()?).ok()?;
    let mods: BTreeMap<String, String> = map.as_object()?.values().filter_map(|v| Some((v["module"].as_str()?.to_string(), v["mod"].as_str()?.to_string())))
        .filter(|(_, m)| !m.starts_with("(standard)")).collect();
    let guest = report.split("guest backtrace").nth(1).unwrap_or("");
    for l in report.lines().filter(|l| l.contains("in plugin ")).chain(guest.lines().take(24)) {
        for (module, m) in &mods {
            if l.contains(&format!("{module}+0x")) || l.contains(&format!("in plugin {module}")) {
                return Some(m.clone());
            }
        }
    }
    None
}

/// The test's pictures, kept as small JPEGs under `to`.
pub fn keep_shots(out: &Outcome, to: &Path, name: &str) -> Vec<PathBuf> {
    let _ = std::fs::create_dir_all(to);
    out.shots.par_iter().enumerate().filter_map(|(i, p)| {
        let im = image::open(p).ok()?.to_rgb8();
        let small = image::imageops::resize(&im, 1280, 1280 * im.height() / im.width(), image::imageops::FilterType::Triangle);
        let f = to.join(format!("{name}_{i}.jpg"));
        let mut w = std::io::BufWriter::new(std::fs::File::create(&f).ok()?);
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut w, 86).encode_image(&small).ok()?;
        Some(f)
    }).collect()
}

/// Removes the copy (links only: what they lead to stays).
pub fn clear(game: &Game) -> Result<()> {
    let _one = ONE.lock();
    let b = sandbox(game);
    if b.is_dir() { remove_tree(&b)?; }
    Ok(())
}

pub fn exists(game: &Game) -> bool {
    sandbox(game).join("version.txt").is_file()
}
