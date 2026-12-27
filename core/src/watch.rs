//! What happens outside the app: mods changed by hand or by OpenSmash, and the game closing or crashing.
use crate::{boot, ops::Locker};
use serde_json::json;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

fn print(l: &Locker) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mods = l.game.mods();
    if let Ok(r) = std::fs::read_dir(&mods) {
        let mut v: Vec<_> = r.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).map(|e| (e.file_name(), e.metadata().and_then(|m| m.modified()).ok())).collect();
        v.sort();
        v.hash(&mut h);
    }
    h.finish()
}

/// The newest crash report written since `since`.
fn report(l: &Locker, since: SystemTime) -> Option<String> {
    let mut v: Vec<_> = std::fs::read_dir(l.game.root.join("reports")).ok()?.flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("crash_"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).filter(|x| x.0 >= since).collect();
    v.sort();
    std::fs::read(&v.pop()?.1).ok().map(|d| String::from_utf8_lossy(&d).to_string())
}

pub fn start(l: Arc<Locker>) {
    std::thread::spawn(move || {
        let mut last = print(&l);
        let mut open: Option<SystemTime> = None;
        let mut n = 0u32;
        loop {
            std::thread::sleep(Duration::from_millis(1500));
            n += 1;
            let p = print(&l);
            if p != last { last = p; l.changed(); }
            l.vanilla.rest();
            if n % 2 != 0 { continue; }
            match (l.game.running(), open) {
                (true, None) => { open = Some(SystemTime::now()); (l.emit)("game", json!({"running": true})); }
                (false, Some(t)) => {
                    open = None;
                    (l.emit)("game", json!({"running": false}));
                    // (the report can come a moment after the window goes)
                    std::thread::sleep(Duration::from_millis(1200));
                    if let Some(r) = report(&l, t - Duration::from_secs(5)) {
                        let m = boot::plugin_in(&r, &l.game.skyline());
                        (l.emit)("crash", json!({"mod": m, "title": m.as_ref().map(|m| l.label(m))}));
                    }
                }
                _ => {}
            }
        }
    });
}
