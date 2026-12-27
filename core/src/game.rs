use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

// Both apply and vanilla emit RESULT. A silent exit cannot confirm the active mod set.
fn tool_result(success: bool, result: Option<serde_json::Value>, stderr: &str) -> Result<serde_json::Value> {
    match result {
        Some(r) if r["ok"] == true && success => Ok(r),
        Some(r) if r["ok"] != true => {
            bail!("{}", r["error"].as_str().or(r["message"].as_str()).unwrap_or("OpenSmash couldn't apply the mod selection"))
        }
        _ if !success => bail!("{}", stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("OpenSmash's mod tool stopped")),
        _ => bail!("OpenSmash didn't confirm the mod selection. Check your installation and try again."),
    }
}

#[cfg(test)]
mod tool_tests {
    use super::tool_result;
    use serde_json::json;

    #[test]
    fn requires_clean_exit_and_explicit_confirmation() {
        let ok = Some(json!({"ok": true}));
        assert!(tool_result(true, ok.clone(), "").is_ok());
        assert!(tool_result(false, ok, "failed").is_err());
        assert!(tool_result(true, None, "").is_err());
        assert!(tool_result(true, Some(json!({})), "").is_err());
    }

    #[test]
    fn preserves_the_mod_tools_failure_reason() {
        let error = Some(json!({"ok": false, "error": "missing plugin"}));
        assert_eq!(tool_result(false, error, "").unwrap_err().to_string(), "missing plugin");
    }
}

/// An OpenSmash-Ultimate install.
#[derive(Clone, Debug)]
pub struct Game {
    pub root: PathBuf,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct GameInfo {
    pub root: String,
    pub version: String,
    pub built: bool,
    pub arcropolis: bool,
    pub running: bool,
    pub free_bytes: u64,
}

#[cfg(windows)]
pub fn quiet(cmd: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000)
}

impl Game {
    pub fn at(root: impl Into<PathBuf>) -> Result<Game> {
        let root = root.into();
        if !root.join("tools").join("mods.py").is_file() {
            bail!("{} isn't an OpenSmash folder (it has no tools\\mods.py)", root.display());
        }
        Ok(Game { root })
    }

    /// The usual places: a folder called OpenSmash at the top of a drive, and the shortcuts' usual homes.
    pub fn detect() -> Option<Game> {
        if let Ok(r) = std::env::var("LOCKER_GAME_ROOT") {
            return Game::at(r).ok();
        }
        let mut places = vec![];
        if let Ok(exe) = std::env::current_exe() {
            places.extend(exe.ancestors().skip(1).take(4).map(|p| p.to_path_buf()));
        }
        for d in b'A'..=b'Z' {
            let drive = PathBuf::from(format!("{}:\\", d as char));
            for n in ["OpenSmash", "OpenSmash-Ultimate", "Games\\OpenSmash", "Games\\OpenSmash-Ultimate"] {
                places.push(drive.join(n));
            }
        }
        for v in ["USERPROFILE", "LOCALAPPDATA", "ProgramFiles"] {
            if let Ok(h) = std::env::var(v) {
                for n in ["OpenSmash", "OpenSmash-Ultimate", "Documents\\OpenSmash", "Downloads\\OpenSmash", "Desktop\\OpenSmash"] {
                    places.push(Path::new(&h).join(n));
                }
            }
        }
        places.into_iter().find_map(|p| Game::at(p).ok())
    }

    pub fn mods(&self) -> PathBuf {
        self.root.join("mods")
    }
    /// Smash Locker's own files. OpenSmash ignores folders in mods/ whose name starts with a dot.
    pub fn locker(&self) -> PathBuf {
        self.mods().join(".locker")
    }
    pub fn cache(&self) -> PathBuf {
        self.locker().join("cache")
    }
    pub fn skyline(&self) -> PathBuf {
        self.root.join("dump").join("skyline")
    }
    pub fn exe(&self) -> PathBuf {
        self.root.join("build").join("ssbu.exe")
    }

    pub fn python(&self) -> Result<PathBuf> {
        if let Ok(t) = std::fs::read_to_string(self.root.join("build").join("python_path.txt")) {
            let p = PathBuf::from(t.trim().trim_start_matches('\u{feff}'));
            if p.is_file() {
                return Ok(p);
            }
        }
        let p = self.root.join("deps").join("venv").join("Scripts").join("python.exe");
        if p.is_file() {
            return Ok(p);
        }
        Err(anyhow!("OpenSmash's own Python isn't there. Open the OpenSmash launcher once so it can finish its setup"))
    }

    pub fn version(&self) -> String {
        for f in ["VERSION", "version.txt", "build\\commit.txt"] {
            if let Ok(t) = std::fs::read_to_string(self.root.join(f)) {
                let t = t.trim();
                if !t.is_empty() {
                    return t.lines().next().unwrap_or("").chars().take(24).collect();
                }
            }
        }
        String::new()
    }

    pub fn info(&self) -> GameInfo {
        GameInfo {
            root: self.root.display().to_string(),
            version: self.version(),
            built: self.exe().is_file(),
            arcropolis: self.root.join("skyline").join("plugins").join("libarcropolis.nro").is_file(),
            running: self.running(),
            free_bytes: free_bytes(&self.root),
        }
    }

    /// Whether the player's game is open (test boots started from here run from a sandbox and don't count).
    pub fn running(&self) -> bool {
        players_game()
    }

    /// One of OpenSmash's own tools, its output handed to `line` as it comes. Returns the RESULT json.
    pub fn tool(&self, script: &str, args: &[&str], line: impl FnMut(&str)) -> Result<serde_json::Value> {
        self.tool_with(&self.python()?, script, args, line)
    }

    pub fn tool_with(&self, python: &Path, script: &str, args: &[&str], mut line: impl FnMut(&str)) -> Result<serde_json::Value> {
        use std::io::BufRead;
        let mut cmd = Command::new(python);
        cmd.arg(self.root.join("tools").join(script)).args(args).current_dir(&self.root)
            .env("PYTHONIOENCODING", "utf-8").env("PYTHONUTF8", "1")
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = quiet(&mut cmd).spawn().context("starting OpenSmash's mod tool")?;
        let mut err = child.stderr.take().unwrap();
        let errs = std::thread::spawn(move || {
            let mut s = vec![];
            let _ = std::io::Read::read_to_end(&mut err, &mut s);
            String::from_utf8_lossy(&s).to_string()
        });
        let mut result = None;
        for l in std::io::BufReader::new(child.stdout.take().unwrap()).split(b'\n') {
            let l = String::from_utf8_lossy(&l?).trim_end().to_string();
            if let Some(r) = l.strip_prefix("RESULT ") {
                result = serde_json::from_str::<serde_json::Value>(r).ok();
            } else {
                line(l.strip_prefix("LOG ").unwrap_or(&l));
            }
        }
        let status = child.wait()?;
        let errs = errs.join().unwrap_or_default();
        tool_result(status.success(), result, &errs)
    }

    /// Reads files out of the player's own game copy into `into`. Returns the paths the game has.
    pub fn extract(&self, helper: &Path, paths: &[String], into: &Path) -> Result<Vec<String>> {
        if paths.is_empty() {
            return Ok(vec![]);
        }
        std::fs::create_dir_all(into)?;
        let mut cmd = Command::new(self.python()?);
        cmd.arg(helper).arg(&self.root).arg("get").arg(into).current_dir(&self.root).env("PYTHONUTF8", "1")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = quiet(&mut cmd).spawn()?;
        let text = paths.join("\n");
        let mut stdin = child.stdin.take().unwrap();
        let feeder = std::thread::spawn(move || { let _ = stdin.write_all(text.as_bytes()); });
        let out = child.wait_with_output()?;
        let _ = feeder.join();
        if !out.status.success() {
            bail!("reading the game's files: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or(""));
        }
        Ok(String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.trim_end().strip_prefix("OK ").map(String::from)).collect())
    }
}

/// Whether the player's own game is open. Test launches run from the sandbox folder and don't count, and nor does the
/// second ssbu.exe a crashing one starts to write its report.
pub fn players_game() -> bool { games().0 }

/// Whether the player's game is open, and whether anything a test started still is.
pub fn games() -> (bool, bool) {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut s = System::new();
    s.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let v: Vec<Pid> = s.processes().values().filter(|p| p.name().eq_ignore_ascii_case("ssbu.exe")).map(|p| p.pid()).collect();
    if v.is_empty() { return (false, false); }
    s.refresh_processes_specifics(ProcessesToUpdate::Some(&v), true, ProcessRefreshKind::nothing().with_exe(UpdateKind::Always));
    let test = |p: &sysinfo::Process| {
        let of_a_test = p.exe().map_or(false, |e| e.to_string_lossy().to_lowercase().replace('/', "\\").contains("\\.locker\\sandbox\\"));
        of_a_test || crate::boot::is_ours(p.pid().as_u32()) || p.parent().map_or(false, |x| crate::boot::is_ours(x.as_u32()))
    };
    let v: Vec<bool> = v.iter().filter_map(|p| s.process(*p)).map(test).collect();
    (v.contains(&false), v.contains(&true))
}

#[cfg(windows)]
pub fn free_bytes(p: &Path) -> u64 {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, avail: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }
    let w: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
    let mut a = 0u64;
    unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut a, std::ptr::null_mut(), std::ptr::null_mut()) };
    a
}
