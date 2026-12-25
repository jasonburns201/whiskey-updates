//! Whiskey's own updates. Nothing is downloaded: the source of a new version is
//! put into `updates`, beside the `run` folder this launcher is in. It is built
//! on this PC, and every built version stays in `versions`, so that going back
//! to an earlier one only swaps two files.
//!
//! A version that takes long to build waits in `next.json`, and is not offered.
//! Pushing it builds it while the installed one stays as it is; `update.json`
//! then names the finished version, and the Update button only swaps it in.
use std::collections::BTreeMap;

use super::*;

const NOTE: &str = "update.json";
const NEXT: &str = "next.json";
const KEPT_NOTE: &str = "version.json";
const SCRIPT: &str = "Build-Whiskey.ps1";
const CORE: &str = "vodka.exe";
const LAUNCHER: &str = "Whiskey.exe";

/// `updates/update.json`, and the shorter `versions/<version>/version.json`.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Note {
    version: String,
    /// Which source it is, so a corrected update with the same number is built again.
    #[serde(default)]
    id: String,
    /// The replacement shaders it needs. They are not kept with every version.
    #[serde(default)]
    shaders: String,
    #[serde(default)]
    notes: Vec<String>,
    #[serde(default)]
    minutes: u64,
    /// SHA-256 of each file of the update.
    #[serde(default)]
    files: BTreeMap<String, String>,
}

fn read_note(path: &Path) -> Result<Note> {
    let bytes = fs::read(path).with_context(|| format!("Reading {}", path.display()))?;
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let note: Note = serde_json::from_slice(text).with_context(|| format!("Reading {}", path.display()))?;
    ensure!(parse_semver(&note.version).is_some_and(|v| v.pre.is_empty()), "Invalid version in {}", path.display());
    Ok(note)
}

/// The folder that holds `run`, `updates` and `versions`.
fn home(launcher: &Path) -> Option<PathBuf> {
    let run = launcher.parent()?;
    run.file_name()?.eq_ignore_ascii_case("run").then(|| run.parent().map(Path::to_owned))?
}

/// Whiskey's folder, for a launcher that is in its `run` folder.
pub(crate) fn folder() -> Option<PathBuf> {
    home(&std::env::current_exe().ok()?)
}

fn info(note: &Note, update_available: bool) -> UpdateInfo {
    let mut notes = note.notes.iter().map(|line| format!("- {line}")).collect::<Vec<_>>().join("\n");
    if update_available && note.minutes > 0 {
        notes.push_str(&format!("\n\nUpdating takes about {} minutes.", note.minutes));
    }
    UpdateInfo {
        current_version: CURRENT_VERSION.to_owned(),
        latest_version: note.version.clone(),
        update_available,
        release_name: format!("Whiskey {}", note.version),
        release_url: String::new(),
        notes,
        asset_url: None,
        asset_size: None,
        checksums_url: None,
        source: "this PC".to_owned(),
        built: update_available && note.minutes == 0,
    }
}

fn up_to_date() -> UpdateInfo {
    let none = Note {
        version: CURRENT_VERSION.to_owned(),
        id: String::new(),
        shaders: String::new(),
        notes: Vec::new(),
        minutes: 0,
        files: BTreeMap::new(),
    };
    info(&none, false)
}

fn waiting(home: &Path) -> Result<Option<Note>> {
    let path = home.join("updates").join(NOTE);
    if !path.is_file() {
        return Ok(None);
    }
    let note = read_note(&path)?;
    Ok(is_newer(CURRENT_VERSION, &note.version).then_some(note))
}

fn check_in(home: &Path) -> Result<UpdateInfo> {
    Ok(waiting(home)?.map_or_else(up_to_date, |note| info(&note, true)))
}

pub fn check() -> Result<UpdateInfo> {
    match home(&std::env::current_exe()?) {
        Some(home) => check_in(&home),
        None => Ok(up_to_date()),
    }
}

/// A new version whose source is here, but that is not offered as an update.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Push {
    version: String,
    notes: Vec<String>,
    minutes: u64,
}

fn to_push(home: &Path) -> Result<Option<Note>> {
    let path = home.join("updates").join(NEXT);
    if !path.is_file() {
        return Ok(None);
    }
    let note = read_note(&path)?;
    let offered = waiting(home).ok().flatten().is_some_and(|other| {
        other.version == note.version && other.id == note.id || is_newer(&note.version, &other.version)
    });
    Ok((is_newer(CURRENT_VERSION, &note.version) && !offered).then_some(note))
}

pub fn pushable() -> Result<Option<Push>> {
    let Some(home) = home(&std::env::current_exe()?) else { return Ok(None) };
    Ok(to_push(&home)?.map(|note| Push { version: note.version, notes: note.notes, minutes: note.minutes }))
}

/// Builds the waiting version, then offers it as an update. What is installed stays as it is.
pub fn push(app: &AppHandle) -> Result<UpdateInfo> {
    let home = home(&std::env::current_exe()?).context("Whiskey.exe must stay in its run folder to be updated")?;
    let note = to_push(&home)?.context("There is no new version to push")?;
    let updates = home.join("updates");
    emit_progress(app, "building", "Checking the update…", 0, Some(100));
    verify(&updates, &note)?;
    build(app, &updates, true)?;
    waiting(&home)?
        .filter(|ready| ready.version == note.version && ready.id == note.id)
        .map(|ready| info(&ready, true))
        .context("The build left no finished version. Tell Claude.")
}

/// Built versions that can be put back as they are, the newest first.
fn kept(home: &Path) -> Vec<(Note, PathBuf)> {
    let shaders = read_note(&home.join("versions").join(CURRENT_VERSION).join(KEPT_NOTE))
        .map(|note| note.shaders)
        .unwrap_or_default();
    let mut found: Vec<_> = fs::read_dir(home.join("versions"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let dir = entry.path();
            let note = read_note(&dir.join(KEPT_NOTE)).ok()?;
            let same_name = entry.file_name().to_str() == Some(note.version.as_str());
            let whole = [CORE, LAUNCHER].iter().all(|name| dir.join(name).is_file());
            (same_name && whole && note.version != CURRENT_VERSION && (shaders.is_empty() || note.shaders == shaders))
                .then_some((note, dir))
        })
        .collect();
    found.sort_by(|(a, _), (b, _)| parse_semver(&b.version).cmp(&parse_semver(&a.version)));
    found
}

pub fn previous() -> Result<Vec<UpdateInfo>> {
    let Some(home) = home(&std::env::current_exe()?) else { return Ok(Vec::new()) };
    Ok(kept(&home).iter().map(|(note, _)| info(note, false)).collect())
}

/// The update must be complete and unchanged: it may still be on its way here.
fn verify(updates: &Path, note: &Note) -> Result<()> {
    for name in [SCRIPT, "source.zip"] {
        ensure!(note.files.contains_key(name), "The update has no {name}. Tell Claude.");
    }
    for (name, expected) in &note.files {
        ensure!(
            Path::new(name).components().count() == 1
                && matches!(Path::new(name).components().next(), Some(Component::Normal(_))),
            "Invalid file name in the update: {name}"
        );
        let mut file = File::open(updates.join(name)).with_context(|| format!("{name} is missing from the update"))?;
        let mut hasher = Sha256::new();
        std::io::copy(&mut file, &mut hasher)?;
        ensure!(
            format!("{:x}", hasher.finalize()).eq_ignore_ascii_case(expected),
            "{name} is not complete yet. Wait a minute and try again."
        );
    }
    Ok(())
}

/// One line of the build script: `##<percent>|<text>`, or `##error|<text>`.
#[derive(Debug, PartialEq)]
enum Line<'a> {
    Step(u64, &'a str),
    Failed(&'a str),
}

fn parse_line(line: &str) -> Option<Line<'_>> {
    let (key, text) = line.trim().strip_prefix("##")?.split_once('|')?;
    if key == "error" {
        return Some(Line::Failed(text));
    }
    key.parse().ok().map(|percent: u64| Line::Step(percent.min(100), text))
}

/// Builds the update without a window of its own. Closing the launcher ends the
/// whole build; nothing that is installed has been touched until then.
#[cfg(windows)]
fn build(app: &AppHandle, updates: &Path, push: bool) -> Result<()> {
    use std::{
        io::BufRead,
        process::{Command, Stdio},
    };
    let system = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("C:/Windows"), PathBuf::from);
    let mut command = Command::new(system.join("System32/WindowsPowerShell/v1.0/powershell.exe"));
    command
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(updates.join(SCRIPT))
        .arg("-FromLauncher")
        .args(push.then_some("-Push"))
        .current_dir(updates)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let (job, mut child) = crate::benchmark::spawn_tree(command).context("Starting the build")?;
    let mut failed = None;
    if let Some(out) = child.stdout.take() {
        for line in std::io::BufReader::new(out).split(b'\n') {
            match parse_line(&String::from_utf8_lossy(&line?)) {
                Some(Line::Step(percent, text)) => emit_progress(app, "building", text, percent, Some(100)),
                Some(Line::Failed(text)) => failed = Some(text.to_owned()),
                None => {}
            }
        }
    }
    let status = child.wait()?;
    drop(job);
    ensure!(
        status.success(),
        "The update was not installed: {} Whiskey stays as it was.",
        failed.as_deref().unwrap_or("the build stopped. Tell Claude: build.log has the reason.")
    );
    Ok(())
}

#[cfg(not(windows))]
fn build(_: &AppHandle, _: &Path, _: bool) -> Result<()> {
    bail!("Whiskey is built on Windows");
}

pub fn install_and_restart(app: &AppHandle, base: &Path, selected: &Path, version: Option<&str>) -> Result<UpdateInfo> {
    let current = std::env::current_exe().context("Locating current launcher executable")?;
    let home = home(&current).context("Whiskey.exe must stay in its run folder to be updated")?;
    let root = current.parent().context("Could not determine WHISKEY install directory")?.canonicalize()?;
    ensure!(
        selected.as_os_str().is_empty() || !selected.is_file() || selected.canonicalize()? == root.join(CORE),
        "Another vodka.exe is chosen in Settings. Choose the one in Whiskey's run folder, then update."
    );
    let (note, dir) = match version {
        Some(tag) => {
            let version = tag.trim_start_matches('v');
            kept(&home).into_iter().find(|(note, _)| note.version == version)
                .with_context(|| format!("Whiskey {version} is not kept on this PC"))?
        }
        None => {
            let note = waiting(&home)?.with_context(|| format!("WHISKEY v{CURRENT_VERSION} is already up to date"))?;
            let dir = home.join("versions").join(&note.version);
            let ready = |dir: &Path| {
                read_note(&dir.join(KEPT_NOTE)).is_ok_and(|kept| kept.version == note.version && kept.id == note.id)
            };
            // After going back to an older version, the newer one is still here.
            if !ready(&dir) {
                let updates = home.join("updates");
                emit_progress(app, "building", "Checking the update…", 0, Some(100));
                verify(&updates, &note)?;
                build(app, &updates, false)?;
                ensure!(ready(&dir), "The build left no finished version. Tell Claude.");
            }
            (note, dir)
        }
    };
    let read = |name: &str| -> Result<Vec<u8>> {
        let path = dir.join(name);
        fs::read(&path).with_context(|| format!("Reading {}", path.display()))
    };
    let (core, launcher) = (read(CORE)?, read(LAUNCHER)?);
    ensure!(
        history::build_stamp(&core)? == history::build_stamp(&launcher)?,
        "Launcher and runner builds do not match"
    );

    let transaction = begin_file_transaction()?;
    emit_progress(app, "installing", format!("Installing WHISKEY v{}…", note.version), 0, None);
    crate::save_import::before_update(base, &note.version)
        .context("Backing up saves before installing the update")?;
    let installation = crate::instance::lock_install_pair(&root, &current)?;
    install::apply(install::Package::pair(core, launcher), &root, Some(&current), |exe| {
        emit_progress(
            app,
            "restarting",
            format!("Installed v{} - restarting WHISKEY...", note.version),
            0,
            None,
        );
        crate::instance::restart(app, exe)
    })?;
    drop(installation);
    drop(transaction);
    app.exit(0);
    Ok(info(&note, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(dir: &Path, name: &str, text: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(name), text).unwrap();
    }

    #[test]
    fn only_a_launcher_in_its_run_folder_has_updates() {
        assert_eq!(home(Path::new("/x/Whiskey/run/Whiskey.exe")), Some("/x/Whiskey".into()));
        assert_eq!(home(Path::new("/x/Whiskey/Whiskey.exe")), None);
    }

    #[test]
    fn a_newer_update_is_offered_with_its_notes() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        assert!(!check_in(home).unwrap().update_available);
        let updates = home.join("updates");
        note(&updates, NOTE, "\u{feff}{\"version\":\"999.0.0\",\"notes\":[\"Faster\",\"Smoother\"],\"minutes\":5}");
        let found = check_in(home).unwrap();
        assert!(found.update_available);
        assert_eq!(found.latest_version, "999.0.0");
        assert!(found.notes.starts_with("- Faster\n- Smoother"));
        assert!(found.notes.contains("about 5 minutes"));
        note(&updates, NOTE, &format!("{{\"version\":\"{CURRENT_VERSION}\"}}"));
        assert!(!check_in(home).unwrap().update_available);
        note(&updates, NOTE, "{\"version\":\"../x\"}");
        assert!(check_in(home).is_err());
    }

    #[test]
    fn a_long_build_waits_to_be_pushed_and_is_then_offered_as_built() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let updates = home.join("updates");
        assert!(to_push(home).unwrap().is_none());
        note(&updates, NEXT, "{\"version\":\"999.0.0\",\"id\":\"a\",\"minutes\":5,\"notes\":[\"Faster\"]}");
        assert_eq!(to_push(home).unwrap().unwrap().minutes, 5);
        assert!(!check_in(home).unwrap().update_available, "not offered before it is pushed");
        note(&updates, NOTE, &format!("{{\"version\":\"{CURRENT_VERSION}\",\"id\":\"old\"}}"));
        assert!(to_push(home).unwrap().is_some());
        // What the build script writes at the end (Windows PowerShell adds the mark at the start).
        note(&updates, NOTE, "\u{feff}{\"version\":\"999.0.0\",\"id\":\"a\",\"minutes\":0,\"notes\":[\"Faster\"],\"files\":{}}");
        assert!(to_push(home).unwrap().is_none(), "pushed");
        let found = check_in(home).unwrap();
        assert!(found.update_available && found.built && found.notes == "- Faster");
        // The same number with other source is a new version again; an older one is not.
        note(&updates, NEXT, "{\"version\":\"999.0.0\",\"id\":\"b\"}");
        assert!(to_push(home).unwrap().is_some());
        note(&updates, NEXT, "{\"version\":\"998.0.0\",\"id\":\"c\"}");
        assert!(to_push(home).unwrap().is_none());
        note(&updates, NEXT, &format!("{{\"version\":\"{CURRENT_VERSION}\"}}"));
        assert!(to_push(home).unwrap().is_none());
    }

    #[test]
    fn an_update_that_is_still_being_copied_is_refused() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        fs::write(dir.join(SCRIPT), "script").unwrap();
        fs::write(dir.join("source.zip"), "whole").unwrap();
        let hash = |bytes: &[u8]| format!("{:X}", Sha256::digest(bytes));
        let mut note = read_note(&{
            let path = dir.join(NOTE);
            fs::write(&path, "{\"version\":\"999.0.0\"}").unwrap();
            path
        }).unwrap();
        assert!(verify(dir, &note).is_err());
        note.files.insert(SCRIPT.into(), hash(b"script"));
        note.files.insert("source.zip".into(), hash(b"whole"));
        verify(dir, &note).unwrap();
        fs::write(dir.join("source.zip"), "who").unwrap();
        assert!(verify(dir, &note).unwrap_err().to_string().contains("not complete yet"));
        fs::write(dir.join("source.zip"), "whole").unwrap();
        note.files.insert("../other".into(), hash(b""));
        assert!(verify(dir, &note).is_err());
    }

    #[test]
    fn whole_versions_with_the_same_shaders_can_be_put_back() {
        let temp = tempfile::tempdir().unwrap();
        let versions = temp.path().join("versions");
        let add = |folder: &str, version: &str, shaders: &str, whole: bool| {
            let dir = versions.join(folder);
            note(&dir, KEPT_NOTE, &format!("{{\"version\":\"{version}\",\"shaders\":\"{shaders}\"}}"));
            fs::write(dir.join(CORE), "core").unwrap();
            if whole {
                fs::write(dir.join(LAUNCHER), "launcher").unwrap();
            }
        };
        add(CURRENT_VERSION, CURRENT_VERSION, "a", true);
        add("900.0.2", "900.0.2", "a", true);
        add("900.0.10", "900.0.10", "a", true);
        add("900.0.3", "900.0.3", "b", true);
        add("900.0.4", "900.0.4", "a", false);
        add("older-900.0.5", "900.0.5", "a", true);
        let names: Vec<_> = kept(temp.path()).into_iter().map(|(note, _)| note.version).collect();
        assert_eq!(names, ["900.0.10", "900.0.2"]);
    }

    #[test]
    fn the_build_script_reports_steps_and_reasons() {
        assert_eq!(parse_line("##42|Building\r"), Some(Line::Step(42, "Building")));
        assert_eq!(parse_line("##error|No room."), Some(Line::Failed("No room.")));
        assert_eq!(parse_line("##900|x"), Some(Line::Step(100, "x")));
        assert_eq!(parse_line("00:10:00  Building"), None);
        assert_eq!(parse_line("##nonsense"), None);
    }
}
