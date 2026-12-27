use anyhow::Result;
use locker_core::*;
use std::path::Path;
fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a[0].as_str() {
        "scan" => for d in std::fs::read_dir(&a[1])?.flatten().filter(|d| d.path().is_dir() && !d.file_name().to_string_lossy().starts_with('.')) {
            let t = std::time::Instant::now();
            let s = scan::scan(&d.path())?;
            println!("{:?}: {} | {} files {} MB {:?}\n  parts {:?}\n  loose {:?} plugins {:?}", d.file_name(), s.summary(), s.files.len(), s.size >> 20, t.elapsed(), s.parts().iter().map(|p| format!("{}:{}", p.id, p.files)).collect::<Vec<_>>(), s.loose, s.plugins);
        },
        "check" => {
            let arc = arcidx::ArcIndex::load(Path::new(&a[1])).ok();
            for d in &a[2..] {
                let t = std::time::Instant::now();
                let s = scan::scan(Path::new(d))?;
                let v = check::check(&s, arc.as_ref());
                println!("== {} [{}] {} online:{:?} ({:?})", d.rsplit('/').next().unwrap(), check::verdict(&v), s.summary(), check::online(&s).level, t.elapsed());
                for x in v { println!("   {:?} {} | {} | {} files, fix {:?}", x.level, x.title, x.detail, x.files.len(), x.fix); }
            }
        }
        "move" => {
            // move <arc dir> <original> <dest> <fighter> <from> <to> [part off...]
            let g = game::Game::detect().unwrap();
            let arc = arcidx::ArcIndex::load(&Path::new(&a[1]).join("index.bin"))?;
            let sm = edit::SlotMap::load(&Path::new(&a[1]).join("slots.json"))?;
            let cache = Path::new(&a[1]).join("files");
            let vanilla = |v: &[String]| { let _ = g.extract(Path::new("helper/arc_helper.py"), v, &cache); v.iter().map(|p| (p.clone(), cache.join(p))).filter(|x| x.1.is_file()).collect() };
            let ctx = edit::Ctx { game: &g, arc: Some(&arc), slots: Some(&sm), vanilla: &vanilla };
            let e = edit::Edit { moves: vec![edit::Move { fighter: a[4].clone(), from: a[5].parse()?, to: a[6].parse().ok() }], off: a[7..].to_vec() };
            println!("{:?}", edit::render(&ctx, Path::new(&a[2]), &e, Path::new(&a[3]))?);
            let db = prcx::parse(&std::fs::read(cache.join("ui/param/database/ui_chara_db.prc"))?)?;
            let s = scan::scan(Path::new(&a[3]))?;
            let used = s.fighters().into_iter().map(|f| (f.id, f.slots.into_iter().collect())).collect();
            println!("{:?} rows {:?}", prcx::chara_row(&db, "luigi"), edit::costume_counts(&db, &used));
        }
        "boot" => {
            // boot <out dir> <fighter:slot,...> <mod folder>...
            let g = game::Game::detect().unwrap();
            let picks = a[2].split(',').filter(|x| !x.is_empty()).map(|x| { let (f, s) = x.split_once(':').unwrap(); boot::Pick { fighter: f.into(), slot: s.parse().unwrap() } }).collect();
            let mods = a[3..].iter().map(|m| (Path::new(m).file_name().unwrap().to_string_lossy().to_string(), Path::new(m).to_path_buf())).collect();
            // (LOCKER_TIMES=5 plays it that often, one straight after the other)
            let plan = boot::Plan { mods, picks, stage: None, frames: 420 };
            for _ in 1..std::env::var("LOCKER_TIMES").ok().and_then(|x| x.parse().ok()).unwrap_or(1) {
                match boot::run(&g, &plan, &Default::default(), &|_| {}) { Ok(o) => println!("{} {} in {:.1}s", o.result, o.detail, o.seconds), Err(e) => println!("ERROR {e:#}") }
            }
            let t = std::time::Instant::now();
            let o = boot::run(&g, &plan, &Default::default(), &|s| println!("  {:6.1}s {s}", t.elapsed().as_secs_f32()))?;
            println!("{} {} reached {} in {:.1}s plugin {:?}", o.result, o.detail, o.reached, o.seconds, o.plugin);
            println!("{:?}", boot::keep_shots(&o, Path::new(&a[1]), "t"));
        }
        "matches" => {
            // matches: the matches a test of everything that's on would play
            let l = ops::Locker::open(game::Game::detect().unwrap(), "helper/arc_helper.py".into(), std::sync::Arc::new(|_, _| {}))?;
            let set = tester::plan(&l)?;
            for (m, p) in &set.picks { println!("{} c{:02}  {m}", p.fighter, p.slot); }
            for (i, g) in set.matches.iter().enumerate() { println!("match {}: {} {}", i + 1, g.picks.iter().map(|p| format!("{} c{:02}", p.fighter, p.slot)).collect::<Vec<_>>().join(", "), g.stage.as_deref().unwrap_or("")); }
            println!("{} not played", set.missed);
        }
        "gb" => {
            let p = gb::browse(&gb::Query { text: a.get(1).cloned().unwrap_or_default(), category: a.get(2).and_then(|x| x.parse().ok()), page: 1, sort: a.get(3).cloned().unwrap_or_default(), adult: false })?;
            println!("{} mods, last {}", p.total, p.last);
            for m in p.mods.iter().take(5) { println!("  {} {} by {} [{} / {}] {} likes {}", m.id, m.name, m.author, m.root, m.category, m.likes, m.images.first().map_or("", |i| &i.small)); }
            if let Some(m) = p.mods.first() { let d = gb::detail(m.id)?; println!("{} files, {} chars, needs {:?}", d.files.len(), d.text.len(), d.needs); if let Some(f) = d.files.first() { println!("{:?}\n{:?}", f, gb::paths(f.id)?.iter().take(4).collect::<Vec<_>>()); } }
            println!("{:?}", gb::files_of(&[418557, 425829, 1])?.iter().map(|(k, v)| (*k, v.len())).collect::<Vec<_>>());
        }
        "unpack" => { let t = std::time::Instant::now(); let stop = Default::default(); let tell = |_: u64, _: u64| {}; let w = install::Watch { stop: &stop, done: Default::default(), tell: &tell };
            install::unpack(Path::new(&a[1]), Path::new(&a[2]), &w)?; println!("{:?} {:?}", t.elapsed(), install::find(Path::new(&a[2]))?.iter().map(|f| f.leaf.clone()).collect::<Vec<_>>()); }
        "glb" => {
            // glb <root> <helper> <fighter> <slot> [mod folder]
            let l = ops::Locker::open(game::Game::at(&a[1])?, a[2].clone().into(), std::sync::Arc::new(|_, _| {}))?;
            l.index()?;
            for (f, c) in a[3].split(',').zip(a[4].split(',')) {
                let t = std::time::Instant::now();
                match l.model(a.get(5).map(Path::new), f, c.parse()?) { Ok(p) => println!("{f} c{c} {} KB {:?} {}", std::fs::metadata(&p)?.len() >> 10, t.elapsed(), p.display()), Err(e) => println!("{f} {e:#}") }
            }
        }
        "png" => { let d = std::fs::read(&a[1])?; let t = tex::parse(&a[1], &d)?; println!("{} {}x{} {:?} mips {} layers {}", t.name, t.width, t.height, t.format, t.mips, t.layers); t.rgba(a.get(3).map_or(0, |m| m.parse().unwrap()))?.save(Path::new(&a[2]))?; }
        _ => println!("?"),
    }
    Ok(())
}
