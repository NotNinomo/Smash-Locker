//! Drives the whole engine on a stand-in install (dev/devtree.py) and says what went wrong.
use anyhow::Result;
use locker_core::{edit::*, game::Game, manifest::Manifest, ops::*, queue::*};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn tree(l: &Locker) -> BTreeMap<String, u64> {
    // every file of every mod, by its content
    let m = l.game.mods();
    let mut out = BTreeMap::new();
    for e in walkdir::WalkDir::new(&m).into_iter().filter_entry(|e| e.file_name() != ".locker").flatten().filter(|e| e.file_type().is_file()) {
        let d = std::fs::read(e.path()).unwrap();
        let rel = e.path().strip_prefix(&m).unwrap().to_string_lossy().to_string();
        let mut h = crc32fast::Hasher::new();
        h.update(&d);
        if rel != "mods.json" { out.insert(rel, h.finalize() as u64 | (d.len() as u64) << 32); }
    }
    let j = Manifest::load(&l.game).unwrap();
    for (i, n) in j.order().iter().enumerate() { out.insert(format!("#{i} {n} {}", j.enabled(n)), 0); }
    out
}

fn wait(q: &Queue, what: &str) -> Vec<Item> {
    let t = Instant::now();
    loop {
        let v = q.list();
        if q.idle() && v.iter().all(|i| matches!(i.stage.as_str(), "review" | "done" | "failed" | "pick" | "paused")) {
            println!("-- {what}: {:?}", t.elapsed());
            for i in &v { println!("   [{}] {} {} {:?} {:?}", i.stage, i.id, i.title, i.error, i.candidates.iter().map(|c| format!("{} | {} | {} | on {} alt {:?} taken {:?}", c.title, c.summary, c.verdict, c.on, c.instead_of, c.taken.iter().map(|t| (t.slot, t.suggest)).collect::<Vec<_>>())).collect::<Vec<_>>()); }
            return v;
        }
        if t.elapsed() > Duration::from_secs(50) { panic!("{what}: stuck {:?}", v.iter().map(|i| (&i.title, &i.stage)).collect::<Vec<_>>()); }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let g = Game::at(&a[0])?;
    assert!(g.root.to_string_lossy().contains(".locker"), "only on a stand-in");
    let fx = |n: &str| Path::new(&a[1]).join(n).to_string_lossy().to_string();
    let toasts = Arc::new(parking_lot::Mutex::new(vec![]));
    let t2 = toasts.clone();
    let l = Locker::open(g, PathBuf::from(&a[2]), Arc::new(move |k, v| if k == "toast" { t2.lock().push(v.to_string()) }))?;
    let t = Instant::now();
    l.index()?;
    println!("index {:?}", t.elapsed());
    let t = Instant::now();
    let s = l.snapshot()?;
    println!("snapshot {:?}", t.elapsed());
    let t = Instant::now();
    l.snapshot()?;
    println!("again {:?}", t.elapsed());
    for m in &s.mods { println!("  {} | {} | {} | {} | {} | {:?}", m.title, m.author, m.summary, m.verdict, m.online.level, m.findings.iter().map(|f| &f.title).collect::<Vec<_>>()); }
    println!("  clashes {:?} issues {:?}", s.clashes.len(), s.issues.iter().map(|i| &i.finding.title).collect::<Vec<_>>());
    let start = tree(&l);
    let q = Queue::start(l.clone());

    // many at once, bad ones among them
    q.add(&["Beach Pack.zip", "inside.zip", "evil.zip", "notamod.zip", "cut.zip", "page.zip", "Folder Luigi", "taken.zip"].map(|n| fx(n)));
    let v = wait(&q, "eight at once");
    let by = |n: &str| v.iter().find(|i| i.title == n).unwrap_or_else(|| panic!("{n}"));
    // Unpack order varies. A prior suggestion can reserve one of these slots.
    for name in ["inside", "evil", "Folder Luigi"] {
        let item = by(name);
        if item.stage != "done" {
            assert_eq!(item.stage, "review", "{name}");
            assert!(item.candidates.iter().any(|c| !c.taken.is_empty()), "{name}");
        }
    }
    for n in ["notamod", "cut", "page"] { assert_eq!(by(n).stage, "failed", "{n}"); }
    assert_eq!(by("Beach Pack").stage, "review");
    assert_eq!(by("taken").stage, "review");
    for d in l.game.root.ancestors().take(4).chain([Path::new("C:/"), l.game.mods().as_path(), l.game.locker().as_path()]) { assert!(!d.join("evil.txt").exists(), "escaped to {}", d.display()); }
    // what is offered to a batch never puts two on one costume, or one on a costume that's in use
    let mut seen = l.taken()?;
    for c in v.iter().filter(|i| i.stage == "review").flat_map(|i| &i.candidates).filter(|c| c.on) {
        for at in locker_core::queue::lands(c) { println!("  {} lands on {} c{:02}", c.title, at.0, at.1); assert!(seen.insert(at.clone(), c.title.clone()).is_none(), "{} is offered {at:?}, which is in use", c.title); }
    }
    for name in ["inside", "evil", "Folder Luigi"] {
        let job = by(name);
        if job.stage == "review" {
            q.install(job.id, Some(job.candidates.iter().map(|c| Choice {
                key: c.key, on: c.on, enable: c.enable, edit: suggested(c),
            }).collect()))?;
        }
    }
    // the taken one to its suggested costume
    let c = &by("taken").candidates[0];
    q.install(by("taken").id, Some(vec![Choice { key: c.key, on: true, enable: true, edit: suggested(c) }]))?;
    // A failed journal write must preserve the review files, history and installed mods.
    let checkpoint = tree(&l);
    let blocked = l.game.locker().join("journal.tmp");
    std::fs::create_dir(&blocked)?;
    assert!(q.install(by("Beach Pack").id, None).is_err());
    assert_eq!(tree(&l), checkpoint, "failed installation rolled back");
    assert!(l.undo().is_err());
    assert_eq!(tree(&l), checkpoint, "failed undo rolled back");
    assert!(l.clear_history().is_err());
    std::fs::remove_dir(&blocked)?;
    l.undo()?;
    l.redo()?;
    assert_eq!(tree(&l), checkpoint, "history survived failed saves");
    let n = q.install(by("Beach Pack").id, None)?;
    assert!(q.install(by("Beach Pack").id, None).is_err(), "double install");
    println!("pack put in {n:?}");
    let s = l.snapshot()?;
    for m in &s.mods { println!("  {} [{}] {} | {} | {}", m.id, m.enabled, m.title, m.summary, m.verdict); }
    println!("  clashes {:?}", s.clashes.iter().map(|c| (&c.what, &c.mods)).collect::<Vec<_>>());

    // a costume beyond the eight (the player's own mods, which are here too, may have some already)
    let more = |l: &Locker| std::fs::read_to_string(l.folder(EXTRAS).join("ui/param/database/ui_chara_db.prcxml")).unwrap_or_default();
    let luigi = |l: &Locker| more(l).contains("index=\"10\"");
    assert!(!luigi(&l));
    let full = tree(&l);
    let who = s.mods.iter().find(|m| m.title == "Vacation Luigi").unwrap().id.clone();
    println!("{:?}", l.place(&who, "luigi", 1, 8, None)?);
    assert!(l.folder(&who).join("fighter/luigi/model/body/c08/model.numshb").is_file());
    let x = more(&l);
    assert!(x.contains("\"color_num\">9<") && luigi(&l), "{x}");
    let s2 = l.snapshot()?;
    let m = s2.mods.iter().find(|m| m.id == who).unwrap();
    println!("  now {} {} {:?} online {}", m.summary, m.verdict, m.findings, m.online.level);
    assert_eq!(m.verdict, "ok");
    // the voice left out, back again
    l.edit(&[(who.clone(), Edit { moves: vec![], off: vec!["portrait".into()] })], None)?;
    assert!(!l.folder(&who).join("ui").exists() && l.folder(&who).join("fighter/luigi/model/body/c01").is_dir() && !luigi(&l));
    l.edit(&[(who.clone(), Edit::default())], None)?;
    assert_eq!(tree(&l), full, "putting it back as it was made");
    // swap with the one on c02
    let other = s.mods.iter().find(|m| m.title == "Beach Luigi").unwrap().id.clone();
    l.place(&who, "luigi", 1, 2, Some((other.clone(), 2)))?;
    assert!(l.folder(&who).join("fighter/luigi/model/body/c02").is_dir() && l.folder(&other).join("fighter/luigi/model/body/c01").is_dir());
    let h = l.history();
    println!("  history {:?}", h["steps"].as_array().unwrap().iter().map(|s| s["label"].as_str().unwrap().to_string()).collect::<Vec<_>>());
    for _ in 0..4 { l.undo()?; }
    assert_eq!(tree(&l), full, "four undos");
    for _ in 0..4 { l.redo()?; }
    for _ in 0..4 { l.undo()?; }
    assert_eq!(tree(&l), full, "redo and undo");

    // a clash on purpose, and who wins it
    let n = q.list().iter().find(|i| i.title == "taken").unwrap().installed[0].clone();
    l.edit(&[(n.clone(), Edit::default())], None)?;
    let s = l.snapshot()?;
    let c = s.clashes.iter().find(|c| c.kind == "costume").expect("a clash");
    println!("  clash {} won by {} (hidden {})", c.what, c.mods[0], c.hidden);
    let (w, lost) = (c.mods[0].clone(), c.mods[1].clone());
    let keep = tree(&l);
    l.win(&lost, &w)?;
    let s = l.snapshot()?;
    let c2 = s.clashes.iter().find(|c| c.kind == "costume").unwrap();
    println!("  after: {:?}", c2.mods);
    assert!(c2.mods[0].ends_with(&lost) && c2.mods[1].ends_with(&w));
    l.win(&c2.mods[1].clone(), &c2.mods[0].clone())?;
    let s = l.snapshot()?;
    println!("  and back: {:?}", s.clashes.iter().find(|c| c.kind == "costume").unwrap().mods);
    l.undo()?;
    l.undo()?;
    assert_eq!(tree(&l), keep, "undoing who wins");

    // presets and share codes
    l.preset_save("Everything", None)?;
    let ids: Vec<String> = s.mods.iter().map(|m| m.id.clone()).collect();
    l.toggle(&[who.clone()], false)?;
    let p = l.snapshot()?.presets[0].id.clone();
    l.preset_use(&p)?;
    let (code, local) = l.share_code("Mine", &l.snapshot()?.mods.iter().map(|m| m.id.clone()).collect::<Vec<_>>())?;
    println!("  code of {} characters, {local} mods of {} only here", code.len(), ids.len());
    assert_eq!(unpack_code(code.strip_prefix("WSPACK1:").unwrap())?["mods"].as_array().unwrap().len(), l.snapshot()?.mods.len());

    // removing, and everything back to the start
    l.remove(&[who.clone(), other.clone()])?;
    assert!(!l.folder(&who).exists());
    l.go_to(0)?;
    assert_eq!(tree(&l), start, "back to the start");
    println!("back at the start; the bin holds {} MB", l.history()["bytes"].as_u64().unwrap() >> 20);

    // a fighter that a mod adds: a board and portraits of its own, and costumes that stay where its code wants them
    let s = l.snapshot()?;
    let (m, a) = s.mods.iter().find_map(|m| Some((m, m.adds.clone()?))).expect("the stand-in has Ultimate Shadow");
    println!("  {} adds {a:?}", m.title);
    assert_eq!((a.id.as_str(), a.name.as_str(), a.base.as_str(), &a.slots), ("shadow", "Shadow", "sonic", &(66..74).collect::<Vec<u16>>()));
    let on = |who: &str, skin: bool| -> Vec<(u64, String)> { l.board(who).unwrap()["slots"].as_array().unwrap().iter().flat_map(|s| { let n = s["slot"].as_u64().unwrap(); s["mods"].as_array().unwrap().iter().filter(|x| !skin || x["skin"] == true).map(move |x| (n, x["mod"].as_str().unwrap().to_string())).collect::<Vec<_>>() }).collect() };
    assert_eq!(on("shadow", true), (66..74).map(|c| (c, m.id.clone())).collect::<Vec<_>>());
    assert!(on("sonic", false).iter().all(|x| x.0 < 8 && x.1 != m.id), "{:?}", on("sonic", false));
    assert!(l.board("shadow")?["next"].is_null() && l.board("sonic")?["next"] == 8);
    for e in [l.place(&m.id, "sonic", 66, 0, None).err(), l.place(&m.id, "sonic", 66, 67, Some((m.id.clone(), 67))).err(), l.place(&s.mods.iter().find(|m| m.title == "Vacation Luigi").unwrap().id, "luigi", 1, 2, Some((m.id.clone(), 66))).err(), l.edit(&[(m.id.clone(), Edit { moves: vec![], off: vec!["voice".into()] })], None).err()] {
        let e = format!("{:#}", e.expect("a mod with code was changed"));
        assert!(e.contains("Ultimate Shadow can't be changed"), "{e}");
    }
    assert_eq!(tree(&l), start, "a refused move changes nothing");
    // (its maker made a bust for the first only; the app asks for the square one next)
    let face = |c: u16| l.mod_face(&m.id, "shadow", c, &[7, 1], 300).unwrap();
    let all: std::collections::HashSet<PathBuf> = (66..74).map(face).collect();
    assert_eq!((all.len(), face(66)), (8, l.mod_portrait(&l.folder(&m.id), None, "sonic", 66, &[7, 1], 300).unwrap()));
    println!("  its model {} KB", std::fs::metadata(l.model(Some(&l.folder(&m.id)), "shadow", 66)?)?.len() >> 10);
    // a skin made for it goes over it, not to a free costume of the fighter it's built on
    assert_eq!(l.under(&[m.id.clone()]), Vec::<String>::new());
    let had = more(&l);
    q.add(&[fx("Shadow Recolour")]);
    let v = wait(&q, "a recolour of the added fighter");
    let j = v.iter().find(|i| i.title == "Shadow Recolour").unwrap();
    assert_eq!(j.stage, "done", "{:?}", j.candidates.iter().map(|c| c.taken.len()).collect::<Vec<_>>());
    let c = l.snapshot()?.clashes.into_iter().find(|c| c.mods.contains(&j.installed[0])).expect("it covers the one below");
    println!("  clash {} for {:?}", c.what, c.fighter);
    assert_eq!((c.fighter.as_deref(), c.slots.as_slice()), (Some("shadow"), &[67u16][..]));
    assert_eq!(on("shadow", true).iter().filter(|x| x.0 == 67).count(), 2);
    // (it's judged, and test launched, with the mod it's for)
    let red = j.installed[0].clone();
    assert_eq!(l.mod_face(&red, "shadow", 67, &[3], 900), l.mod_face(&m.id, "shadow", 67, &[3], 900), "it has no big picture: Shadow's");
    let view = |l: &Locker| l.snapshot().unwrap().mods.into_iter().find(|m| m.id == red).map(|m| (m.verdict, m.findings.into_iter().map(|f| f.id).collect::<Vec<_>>())).unwrap();
    assert_eq!(l.under(&[red.clone()]), vec![m.id.clone()]);
    assert_eq!(view(&l), ("ok".to_string(), vec![]));
    l.toggle(&[m.id.clone()], false)?;
    assert_eq!(view(&l), ("warn".to_string(), vec!["asleep".to_string()]));
    assert_eq!(l.under(&[red.clone()]), vec![m.id.clone()]);
    l.toggle(&[m.id.clone()], true)?;
    assert_eq!(more(&l), had, "Sonic gets no more costumes for it");
    l.go_to(0)?;
    assert_eq!(tree(&l), start, "back to the start after the added fighter");

    // downloads, each cut off half way the first time
    if std::env::var("LOCKER_GB").is_ok() {
        let base = std::env::var("LOCKER_GB")?;
        q.clear_done();
        for i in q.list() { q.act(i.id, "drop"); }
        let card = |id| locker_core::gb::detail(id);
        let (one, two) = (card(100)?, card(103)?);
        q.add_file(&one.card, &one.files[0], vec![]);
        q.add_file(&two.card, &two.files[0], vec![]);
        println!("  base {base}");
        let v = wait(&q, "downloads");
        assert_eq!(v[1].stage, "done");
        assert_eq!(v[0].stage, "review");
        q.act(v[0].id, "drop");
        let n = &v[1].installed[0];
        let m = Manifest::load(&l.game)?;
        println!("  {:?}", m.entry(n));
        println!("  updates {}", check_updates(&l)?);
        // the same download again takes the old one's place
        q.add_file(&two.card, &two.files[0], vec![]);
        let v = wait(&q, "the same again");
        assert_eq!(&v.last().unwrap().installed[0], n);
        l.go_to(0)?;
        assert_eq!(tree(&l), start, "back to the start again");
    }
    l.clear_history()?;
    l.vanilla.stop();
    l.save_checks();
    println!("toasts {:?}\nALL GOOD", toasts.lock());
    Ok(())
}
