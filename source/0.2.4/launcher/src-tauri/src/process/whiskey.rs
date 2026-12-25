//! Whiskey's own settings: what they set for the game, and the copy of the
//! saves made before every start.
use super::*;

/// The `LARP_*` variables Whiskey's settings page stands for. They are not
/// managed: one set by hand (or by a test script) before the launcher was
/// opened reaches the game as it is.
pub(super) fn variables(launch: &config::LaunchOptions) -> Vec<(&'static str, String)> {
    let on = |yes: bool| if yes { "1" } else { "0" }.to_owned();
    let mut set = vec![
        ("LARP_DSTORAGE_WORKERS", launch.loading_threads.to_string()),
        ("LARP_LATE_COPIES", on(launch.card_waits)),
        ("LARP_LOAD_FRAME_FIRST", on(launch.gentle_loading)),
        ("LARP_GAME_FIRST", on(launch.game_first)),
        // Nothing here ever holds a finished picture back.
        ("LARP_EVEN_FRAMES", on(false)),
        ("LARP_COPY_BOOST", on(false)),
    ];
    if launch.helper_threads {
        // Helpers join only once they are this far behind (microseconds).
        set.extend([
            ("LARP_THIN_BALANCE_LAG", "1000000".to_owned()),
            ("LARP_THIN_BALANCE_CLOSE_LAG", "1000000".to_owned()),
        ]);
    } else {
        set.extend(["LARP_DEFER_LISTS", "LARP_THIN_PRIORITY", "LARP_THIN_BALANCE"].map(|key| (key, on(false))));
    }
    set
}

pub(super) fn apply(child: &mut Command, launch: &config::LaunchOptions, by_hand: impl Fn(&str) -> bool) {
    for (key, value) in variables(launch) {
        if !by_hand(key) {
            child.env(key, value);
        }
    }
}

/// Old shader files are cleaned up while shaders are prepared, not while the
/// game runs: opening them one by one keeps the virus scanner busy.
pub(super) fn prepare(child: &mut Command, by_hand: impl Fn(&str) -> bool) {
    const CLEAN: &str = "LARP_CACHE_GC";
    if !by_hand(CLEAN) {
        child.env(CLEAN, "1");
    }
}

/// How many copies stay.
const KEPT: usize = 10;

/// Copies the story saves to `<base>/saves-backup/<seconds>` and removes the
/// oldest of these copies beyond [`KEPT`]. Only folders named by this function
/// are ever removed.
pub(super) fn back_up_saves(data: &Path, base: &Path) -> Result<Option<PathBuf>> {
    let saves = data.join(crate::save_import::TITLE).join("saves");
    if data.as_os_str().is_empty() || !crate::save_import::plain_dir(&saves) {
        return Ok(None);
    }
    let all = base.join("saves-backup");
    fs::create_dir_all(&all)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let to = all.join(now.to_string());
    if to.exists() {
        return Ok(None);
    }
    let staging = tempfile::tempdir_in(&all)?;
    crate::save_import::copy_tree(&saves, &staging.path().join("saves"))?;
    fs::rename(staging.path(), &to)?;
    let mut old: Vec<u64> = fs::read_dir(&all)?
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .collect();
    old.sort_unstable_by(|a, b| b.cmp(a));
    for stamp in old.into_iter().skip(KEPT) {
        let _ = fs::remove_dir_all(all.join(stamp.to_string()));
    }
    Ok(Some(to))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(launch: &config::LaunchOptions, key: &str) -> Option<String> {
        variables(launch).into_iter().find(|(k, _)| *k == key).map(|(_, v)| v)
    }

    #[test]
    fn defaults_are_the_settings_that_won_the_tests() {
        let launch = config::LaunchOptions::default();
        assert_eq!(find(&launch, "LARP_LATE_COPIES").as_deref(), Some("1"));
        assert_eq!(find(&launch, "LARP_DSTORAGE_WORKERS").as_deref(), Some("6"));
        assert_eq!(find(&launch, "LARP_DEFER_LISTS").as_deref(), Some("0"));
        assert_eq!(find(&launch, "LARP_LOAD_FRAME_FIRST").as_deref(), Some("0"));
        assert_eq!(find(&launch, "LARP_THIN_BALANCE_LAG"), None);
        let launch = config::LaunchOptions { helper_threads: true, ..launch };
        assert_eq!(find(&launch, "LARP_DEFER_LISTS"), None);
        assert!(find(&launch, "LARP_THIN_BALANCE_LAG").is_some());
    }

    #[test]
    fn a_variable_set_by_hand_wins() {
        let mut child = Command::new("fixture");
        apply(&mut child, &config::LaunchOptions::default(), |key| key == "LARP_LATE_COPIES");
        let names: Vec<_> = child.get_envs().map(|(key, _)| key.to_owned()).collect();
        assert!(!names.iter().any(|key| key == "LARP_LATE_COPIES"));
        assert!(names.iter().any(|key| key == "LARP_DSTORAGE_WORKERS"));
    }

    #[test]
    fn saves_are_copied_and_only_old_copies_go() {
        let temp = tempfile::tempdir().unwrap();
        let (data, base) = (temp.path().join("data"), temp.path().join("base"));
        assert!(back_up_saves(&data, &base).unwrap().is_none());
        let slot = data.join(crate::save_import::TITLE).join("saves/0009000000000001");
        fs::create_dir_all(&slot).unwrap();
        fs::write(slot.join("a"), "one").unwrap();
        let all = base.join("saves-backup");
        for stamp in 1..=12 {
            fs::create_dir_all(all.join(stamp.to_string())).unwrap();
        }
        fs::create_dir_all(all.join("mine")).unwrap();
        let to = back_up_saves(&data, &base).unwrap().unwrap();
        assert_eq!(fs::read(to.join("saves/0009000000000001/a")).unwrap(), b"one");
        assert_eq!(fs::read(slot.join("a")).unwrap(), b"one");
        assert!(all.join("mine").is_dir() && all.join("12").is_dir() && !all.join("3").exists());
        assert_eq!(fs::read_dir(&all).unwrap().count(), KEPT + 1);
    }
}
