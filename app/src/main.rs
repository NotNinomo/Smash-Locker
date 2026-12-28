#![windows_subsystem = "windows"]
mod serve;

use anyhow::{anyhow, bail, Result};
use locker_core::{edit::Edit, game::Game, gb, ops::Locker, queue::{self, Choice, Queue}, roster, slots, state::Settings, tester::Tester, watch};
use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{Emitter, Manager};

pub struct Live {
    pub l: Arc<Locker>,
    pub q: Arc<Queue>,
    pub t: Arc<Tester>,
    hunt: AtomicBool,
    stop_hunt: AtomicBool,
}

#[derive(Default)]
pub struct Shell(pub Mutex<Option<Arc<Live>>>);

const HELPER: &str = include_str!("../../helper/arc_helper.py");

/// Where the player said the game is, when it wasn't in a usual place.
fn note() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Smash Locker").join("game.txt"))
}

fn open(app: &tauri::AppHandle, game: Game) -> Result<()> {
    let shell = app.state::<Shell>();
    let helper = game.locker().join("cache").join("arc_helper.py");
    std::fs::create_dir_all(helper.parent().unwrap())?;
    if std::fs::read_to_string(&helper).map_or(true, |t| t != HELPER) { std::fs::write(&helper, HELPER)?; }
    let a = app.clone();
    let l = Locker::open(game, helper, Arc::new(move |k: &str, v: Value| { let _ = a.emit(k, v); }))?;
    let q = Queue::start(l.clone());
    let t = Tester::start(l.clone());
    {
        let (l, t) = (l.clone(), t.clone());
        *q.after.lock() = Some(Box::new(move |names: &[String]| {
            if l.state.lock().settings.auto_test { t.ask(names.to_vec()); }
        }));
    }
    watch::start(l.clone());
    {
        let l = l.clone();
        std::thread::spawn(move || {
            if let Err(e) = l.index() { l.toast("bad", format!("The game's file list couldn't be read, so some checks are off: {e:#}")); }
            l.changed();
            l.save_checks();
            let (on, last) = { let s = l.state.lock(); (s.settings.check_updates, s.updates_checked) };
            if on && locker_core::state::now().saturating_sub(last) > 6 * 3600 { let _ = queue::check_updates(&l); }
        });
    }
    *shell.0.lock() = Some(Arc::new(Live { l, q, t, hunt: AtomicBool::new(false), stop_hunt: AtomicBool::new(false) }));
    Ok(())
}

fn arg<T: DeserializeOwned>(a: &Value, k: &str) -> Result<T> {
    serde_json::from_value(a[k].clone()).map_err(|e| anyhow!("{k}: {e}"))
}

fn show(path: &std::path::Path) -> Result<()> {
    std::process::Command::new("explorer.exe").arg(path).spawn()?;
    Ok(())
}

fn run(app: &tauri::AppHandle, name: &str, a: &Value) -> Result<Value> {
    let live = app.state::<Shell>().0.lock().clone();
    match name {
        "hello" => {
            let roster: Vec<Value> = roster::ROSTER.iter().map(|f| json!({"id": f.id, "num": f.num, "name": f.name, "series": f.series})).collect();
            return Ok(json!({"open": live.is_some(), "roster": roster, "version": env!("CARGO_PKG_VERSION")}));
        }
        "useGame" => {
            let p: String = arg(a, "path")?;
            let g = Game::at(&p)?;
            open(app, g)?;
            if let Some(n) = note() { let _ = std::fs::create_dir_all(n.parent().unwrap()); let _ = std::fs::write(n, p); }
            return Ok(Value::Null);
        }
        _ => {}
    }
    let live = live.ok_or(anyhow!("OpenSmash hasn't been found yet"))?;
    let (l, q, t) = (&live.l, &live.q, &live.t);
    let s = |k: &str| arg::<String>(a, k);
    Ok(match name {
        "snapshot" => serde_json::to_value(l.snapshot()?)?,
        "board" => l.board(&s("fighter")?)?,
        "source" => l.source(&s("mod")?)?,
        "toggle" => { l.toggle(&arg::<Vec<String>>(a, "mods")?, arg(a, "on")?)?; Value::Null }
        "remove" => { l.remove(&arg::<Vec<String>>(a, "mods")?)?; Value::Null }
        "rename" => { l.rename(&s("mod")?, &s("title")?)?; Value::Null }
        "hush" => { l.hush(&s("mod")?, &s("id")?, arg(a, "on")?)?; Value::Null }
        "edit" => { let e: Edit = arg(a, "edit")?; json!(l.edit(&[(s("mod")?, e)], None)?) }
        "place" => {
            let swap: Option<(String, u16)> = arg(a, "swap")?;
            json!(l.place(&s("mod")?, &s("fighter")?, arg(a, "from")?, arg(a, "to")?, swap)?)
        }
        "unlike" => json!(slots::unlike(&s("fighter")?, arg(a, "from")?, arg(a, "to")?)),
        "win" => { l.win(&s("winner")?, &s("loser")?)?; Value::Null }
        "fix" => { let x: Option<String> = arg(a, "arg")?; json!(l.fix(&s("fix")?, &arg::<Vec<String>>(a, "mods")?, x.as_deref())?) }
        "undo" => json!(l.undo()?),
        "redo" => json!(l.redo()?),
        "history" => l.history(),
        "goTo" => { l.go_to(arg(a, "id")?)?; Value::Null }
        "clearHistory" => { l.clear_history()?; Value::Null }
        "presetSave" => { let id: Option<String> = arg(a, "id")?; l.preset_save(&s("name")?, id.as_deref())?; Value::Null }
        "presetDrop" => { l.preset_drop(&s("id")?)?; Value::Null }
        "presetUse" => json!(l.preset_use(&s("id")?)?),
        "share" => { let (code, local) = l.share_code(&s("name")?, &arg::<Vec<String>>(a, "mods")?)?; json!({"code": code, "local": local}) }
        "savePack" => { let p: String = arg(a, "path")?; std::fs::write(p, serde_json::to_vec_pretty(&l.pack(&s("name")?, &arg::<Vec<String>>(a, "mods")?)?)?)?; Value::Null }
        "settings" => { l.set_settings(arg::<Settings>(a, "settings")?)?; Value::Null }
        "preflight" => serde_json::to_value(l.preflight()?)?,
        "play" => { l.play(arg(a, "vanilla")?)?; Value::Null }
        "queue" => serde_json::to_value(q.list())?,
        "add" => json!(q.add(&arg::<Vec<String>>(a, "things")?)),
        "addFile" => {
            let id: u64 = arg(a, "id")?;
            let file: u64 = arg(a, "file")?;
            let d = gb::detail(id)?;
            let f = d.files.iter().find(|f| f.id == file).ok_or(anyhow!("That file isn't on the page any more"))?;
            q.add_file(&d.card, f, arg::<Option<Vec<String>>>(a, "updates")?.unwrap_or_default());
            Value::Null
        }
        "pick" => { q.pick(arg(a, "id")?, &arg::<Vec<u64>>(a, "files")?); Value::Null }
        "act" => { q.act(arg(a, "id")?, &s("what")?); Value::Null }
        "install" => json!(q.install(arg(a, "id")?, Some(arg::<Vec<Choice>>(a, "choices")?))?),
        "clearDone" => { q.clear_done(); Value::Null }
        "browse" => serde_json::to_value(gb::browse(&arg(a, "query")?)?)?,
        "detail" => serde_json::to_value(gb::detail(arg(a, "id")?)?)?,
        "categories" => serde_json::to_value(gb::categories(arg(a, "of")?)?)?,
        "paths" => json!(gb::paths(arg(a, "file")?)?),
        "test" => { t.ask(arg::<Vec<String>>(a, "mods")?); Value::Null }
        "testCancel" => { t.cancel(); Value::Null }
        "testing" => t.waiting(),
        "hunt" => {
            if live.hunt.swap(true, Ordering::Relaxed) { bail!("Already looking"); }
            live.stop_hunt.store(false, Ordering::Relaxed);
            let r = t.hunt(&live.stop_hunt);
            live.hunt.store(false, Ordering::Relaxed);
            r?
        }
        "huntStop" => { live.stop_hunt.store(true, Ordering::Relaxed); Value::Null }
        "updates" => json!(queue::check_updates(l)?),
        "folder" => { show(&a["mod"].as_str().map_or(l.game.mods(), |m| l.folder(m)))?; Value::Null }
        "launcher" => { std::process::Command::new(l.game.root.join("OpenSmash.exe")).current_dir(&l.game.root).spawn()?; Value::Null }
        "link" => {
            let u = s("url")?;
            if !u.starts_with("https://gamebanana.com/") { bail!("Only GameBanana pages open from here"); }
            // (rundll32 takes the address as it is, with no shell to read it)
            std::process::Command::new("rundll32.exe").args(["url.dll,FileProtocolHandler", &u]).spawn()?;
            Value::Null
        }
        _ => bail!("no such command: {name}"),
    })
}

#[tauri::command]
async fn api(app: tauri::AppHandle, name: String, args: Value) -> Result<Value, String> {
    // (each on a thread that may wait: files, downloads, a test launch)
    tauri::async_runtime::spawn_blocking(move || {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&app, &name, &args))).unwrap_or_else(|_| Err(anyhow!("Something went wrong inside Smash Locker")))
    }).await.map_err(|e| e.to_string())?.map_err(|e| format!("{e:#}"))
}

fn main() {
    let mut b = tauri::Builder::default();
    // (a test run goes beside the player's own window, which it must not touch)
    if std::env::var("LOCKER_ASIDE").is_err() {
        b = b.plugin(tauri_plugin_single_instance::init(|app, argv, _| {
            if let Some(w) = app.get_webview_window("main") { let _ = w.unminimize(); let _ = w.set_focus(); }
            if let Some(v) = app.state::<Shell>().0.lock().clone() { v.q.add(&argv[1..]); }
        }));
    }
    b
        .plugin(tauri_plugin_dialog::init())
        .manage(Shell::default())
        .register_asynchronous_uri_scheme_protocol("locker", |ctx, req, res| serve::answer(ctx.app_handle().clone(), req, res))
        .invoke_handler(tauri::generate_handler![api])
        .setup(|app| {
            let h = app.handle().clone();
            // Never fall back to the player's saved installation during isolated runs.
            let g = if let Some(root) = std::env::var_os("LOCKER_GAME_ROOT") {
                Some(Game::at(PathBuf::from(root))?)
            } else {
                Game::detect().or_else(|| Game::at(std::fs::read_to_string(note()?).ok()?.trim()).ok())
            };
            if let Some(g) = g { open(&h, g)?; }
            let mut w = tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::default())
                .title("Smash Locker").inner_size(1360.0, 860.0).min_inner_size(960.0, 620.0).decorations(false).shadow(true)
                .background_color(tauri::window::Color(22, 19, 17, 255)).center();
            // (the tests run it off to the side)
            // (a position given here is ignored, and it would open over what the player is doing: it's moved before it shows)
            let aside = std::env::var("LOCKER_ASIDE").is_ok();
            if aside { w = w.visible(false).focused(false).focusable(false).skip_taskbar(true); }
            let w = w.build()?;
            if aside { w.set_position(tauri::PhysicalPosition::new(-20000, 0))?; w.show()?; }
            if let Some(v) = h.state::<Shell>().0.lock().clone() { let a: Vec<String> = std::env::args().skip(1).collect(); if !a.is_empty() { v.q.add(&a); } }
            Ok(())
        })
        .build(tauri::generate_context!()).expect("Smash Locker couldn't start")
        .run(|app, e| if let tauri::RunEvent::Exit = e {
            if let Some(v) = app.state::<Shell>().0.lock().take() { v.t.cancel(); v.stop_hunt.store(true, Ordering::Relaxed); v.l.vanilla.stop(); v.l.save_checks(); }
        });
}
