//! locker://localhost/… : portraits, previews, test pictures and 3D models, made when they are asked for.
use crate::Shell;
use locker_core::ops::Locker;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{http::{Request, Response}, Manager, UriSchemeResponder};

fn kinds(t: &str) -> Vec<u8> {
    t.split(',').filter_map(|k| k.parse().ok()).collect()
}

fn find(app: &tauri::AppHandle, path: &str, w: u32) -> Option<PathBuf> {
    let live = app.state::<Shell>().0.lock().clone()?;
    let l: &Arc<Locker> = &live.l;
    let p: Vec<String> = path.trim_matches('/').split('/').map(|s| percent_encoding::percent_decode_str(s).decode_utf8_lossy().to_string()).collect();
    let p: Vec<&str> = p.iter().map(|s| s.as_str()).collect();
    // (a name from the page is a mod's folder, never a path out of the mods folder)
    let named = |n: &str| (!n.is_empty() && !n.starts_with('.') && !n.contains(['/', '\\', ':'])).then(|| l.folder(n));
    let base = |s: u16| if s > 7 { 0 } else { s };
    match p.as_slice() {
        ["game", f, s, k] => l.game_portrait(f, base(s.parse().ok()?), &kinds(k), w),
        ["mod", m, f, s, k] => { named(m)?; let s = s.parse().ok()?; l.mod_face(m, f, s, &kinds(k), w).or_else(|| l.game_portrait(f, base(s), &kinds(k), w)) }
        ["preview", m, n] => { named(m)?; let s = l.look(m).ok()?; l.thumb(s.scan.previews.get(n.parse::<usize>().ok()?)?, w).ok() }
        ["shot", n] if !n.contains(['/', '\\', ':']) && n.ends_with(".jpg") => l.thumb(&l.game.locker().join("shots").join(n), w).ok(),
        ["new", id, key, n] => l.thumb(&live.q.preview(id.parse().ok()?, key.parse().ok()?, n.parse().ok()?)?, w).ok(),
        ["newface", id, key, f, s, k] => {
            let (id, key, s) = (id.parse().ok()?, key.parse().ok()?, s.parse::<u16>().ok()?);
            l.mod_portrait(&live.q.root(id, key)?, live.q.adds(id, key).as_ref(), f, s, &kinds(k), w).or_else(|| l.thumb(&live.q.preview(id, key, 0)?, w).ok()).or_else(|| l.game_portrait(f, base(s), &kinds(k), w))
        }
        ["model", "game", f, s] => l.model(None, f, s.parse().ok()?).ok(),
        ["model", "mod", m, f, s] => l.model(Some(&named(m)?), f, s.parse().ok()?).ok(),
        ["model", "new", id, key, f, s] => l.model(Some(&live.q.root(id.parse().ok()?, key.parse().ok()?)?), f, s.parse().ok()?).ok(),
        _ => None,
    }
}

fn kind(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()) { Some("png") => "image/png", Some("glb") => "model/gltf-binary", _ => "image/jpeg" }
}

pub fn answer(app: tauri::AppHandle, req: Request<Vec<u8>>, res: UriSchemeResponder) {
    tauri::async_runtime::spawn_blocking(move || {
        let u = req.uri();
        let w = u.query().unwrap_or("").split('&').find_map(|q| q.strip_prefix("w=")?.parse().ok()).unwrap_or(512u32).clamp(16, 2048);
        let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| find(&app, u.path(), w))).ok().flatten().and_then(|p| Some((kind(&p), std::fs::read(&p).ok()?)));
        let r = Response::builder().header("Access-Control-Allow-Origin", "*");
        res.respond(match found {
            // (an address that can change carries its version with it)
            Some((k, d)) => r.header("Content-Type", k).header("Cache-Control", "max-age=604800").body(d),
            None => r.status(404).header("Cache-Control", "no-store").body(vec![]),
        }.unwrap());
    });
}
