//! Transition (old name): remove in the cleanup release.
//!
//! What Quill still knows of its old name: the folder of older versions, and moving it to where Quill keeps its
//! things now; on a Mac also the bundle and the app ID of older versions.
// Human: users of older versions have their chats, pictures and recovery files in the old folder. The first
// start of a window moves the whole folder with one rename; nothing is merged, so two Quills starting at the
// same moment can't lose anything: the one that finds the new folder already there uses it.
// On a Mac the bundle takes the new name too, at the first start of a window from it, and starts again under
// that name.
// Agent: READS and RENAMES folders in the home folder; call `settle_home` and `settle_bundle` only from a run
// that opens a window, and never from tests (they give `move_folder` temporary folders).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use craft_settings::Location;

use crate::update::install;

pub mod clients;
pub mod files;
pub mod leftovers;

/// The ending of the bundles older versions wrote.
pub const OLD_ENDING: &str = "pencraft";
/// The home folder's data folder in older versions.
pub const OLD_FOLDER: &str = ".pencraft";
/// The home folder's data folder now.
pub const NEW_FOLDER: &str = ".quill";
/// The folder in the temporary folder where the chat's programs run. Claude Code keeps its sessions by the folder, so
/// the name stays during the transition and chats started in older versions can be continued.
pub const OLD_CHAT_FOLDER: &str = "pencraft-chat";
/// The Mac app of older versions.
pub const OLD_BUNDLE: &str = "Pencraft.app";
/// The app ID of older versions, which names the window state and preferences macOS kept for them.
const OLD_APP_ID: &str = "dev.pencraft.desktop";
/// The `UpgradeCode` of the MSI of older versions, by which Windows knows its installs. Quill's own MSI has it
/// too: it is how that MSI replaces an older one.
const OLD_UPGRADE_CODE: &str = "8F4CDB5D-7FC3-4DF3-8A5D-7F5815112903";

/// The name of Quill's maker of generated drawings in the settings of older versions.
pub const OLD_SVG_PROVIDER: &str = "Pencraft";
/// The name the keys were filed under in the keychain in older versions.
pub const OLD_SERVICE: &str = "Pencraft";
/// The folder of the settings, inside the platform's config folder, in older versions.
pub const OLD_SETTINGS_FOLDER: &str = "pencraft";
/// The folder of the settings, inside the platform's config folder, now.
pub const NEW_SETTINGS_FOLDER: &str = "quill";
/// The variable that chooses the settings folder in older versions.
const OLD_CONFIG_VARIABLE: &str = "PENCRAFT_CONFIG_DIR";
/// The variable that chooses the settings folder now.
const NEW_CONFIG_VARIABLE: &str = "QUILL_CONFIG_DIR";

/// Quill's own program: the one that runs, or the Quill program beside it when this run was started through the
/// alias with the old name that the Windows installers put beside Quill (an AI app running the old command does).
/// What is written into another app's settings is always Quill's own program, never the alias.
#[must_use]
pub fn own_program() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(program_beside(exe, &Path::is_file))
}

/// `exe`, or the Quill program beside it when `exe` has the name of an older version's program and a Quill
/// program is there (`is_file` says).
#[must_use]
fn program_beside(exe: PathBuf, is_file: &dyn Fn(&Path) -> bool) -> PathBuf {
    let old = exe.file_name().is_some_and(|name| clients::OLD_PROGRAMS.iter().any(|program| name.eq_ignore_ascii_case(program)));
    if !old {
        return exe;
    }
    clients::NEW_PROGRAMS.iter().map(|name| exe.with_file_name(name)).find(|program| is_file(program)).unwrap_or(exe)
}

/// What [`move_folder`] did.
#[expect(clippy::enum_variant_names, reason = "the names read well at the call: `Moved::Moved`")]
#[derive(Debug, PartialEq, Eq)]
pub enum Moved {
    /// There was no old folder.
    Nothing,
    /// The old folder is the new one now.
    Moved,
    /// The old folder stays where it is, for this reason.
    Kept(String),
}

/// Moves the folder `old` to `new` with one rename, when `old` exists and `new` doesn't.
// Agent: WRITES by renaming; never copies, merges or removes anything.
#[must_use]
pub fn move_folder(old: &Path, new: &Path) -> Moved {
    if !old.exists() {
        return Moved::Nothing;
    }
    if new.exists() {
        return Moved::Kept(format!("{} is there already", new.display()));
    }
    match std::fs::rename(old, new) {
        Ok(()) => Moved::Moved,
        Err(error) => Moved::Kept(format!("{} can't be moved yet: {error}", old.display())),
    }
}

/// `new`, unless only `old` exists: a folder that couldn't be moved is used where it is.
#[must_use]
pub fn pick(new: PathBuf, old: PathBuf) -> PathBuf {
    if !new.exists() && old.exists() { old } else { new }
}

/// Where the settings are when only the variable of older versions says so: that folder, or nowhere (memory
/// only) when it is empty, as the settings library treats the variable of the new name. `None` leaves the
/// choice to the library.
#[must_use]
pub fn settings_location(var: &dyn Fn(&str) -> Option<OsString>) -> Option<Location> {
    if var(NEW_CONFIG_VARIABLE).is_some() {
        return None;
    }
    let old = var(OLD_CONFIG_VARIABLE)?;
    Some(if old.is_empty() { Location::Memory } else { Location::Dir(PathBuf::from(old)) })
}

/// Reads a key from the keychain under the new name, or else under the old one, and moves it to the new name.
///
/// `Ok(None)` means there is no key under either name. A key found only under the old name is copied to the
/// new name first, and the old one is forgotten only when the copy worked; when it didn't, the key is still
/// returned and stays where it was, so the next read tries again.
///
/// # Errors
/// The keychain's sentence when either name couldn't be read.
// Agent: the four closures are the keychain; tests give them a map, never the real keychain.
pub fn get_moving(
    new: &dyn Fn() -> Result<Option<String>, String>,
    old: &dyn Fn() -> Result<Option<String>, String>,
    put_new: &dyn Fn(&str) -> Result<(), String>,
    forget_old: &dyn Fn() -> Result<(), String>,
) -> Result<Option<String>, String> {
    if let Some(key) = new()? {
        return Ok(Some(key));
    }
    let Some(key) = old()? else {
        return Ok(None);
    };
    match put_new(&key) {
        Ok(()) => {
            if let Err(error) = forget_old() {
                log::warn!("a key of older versions stays in the keychain: {error}");
            }
        }
        Err(error) => log::warn!("a key of older versions couldn't be moved yet: {error}"),
    }
    Ok(Some(key))
}

/// Moves the data folder in the home folder and the settings folder in the config folder to their new names,
/// and says in the log when one stays. On a Mac it also removes what macOS kept under the old app ID.
// Human: while an older version runs, its folders stay where they are: it would make the old folder again and go
// on writing there, and what it wrote would be left behind. The gate then has the user quit it, and the next
// start moves them. The running programs are only asked for when there is a folder to move.
// Agent: WRITES (renames, and removes the old app ID's files) in the real home and config folders, and may RUN
// `ps` or `powershell` (`leftovers::old_version_runs`): only the start of a window run calls it.
pub fn settle_home() {
    let runs = std::cell::OnceCell::new();
    let old_runs = || *runs.get_or_init(leftovers::old_version_runs);
    if let Some(home) = crate::imagery::store::home() {
        settle(&home.join(OLD_FOLDER), &home.join(NEW_FOLDER), &old_runs);
        if cfg!(target_os = "macos") {
            forget_old_app_id(&home);
        }
    }
    if let Some(config) = dirs::config_dir() {
        settle(&config.join(OLD_SETTINGS_FOLDER), &config.join(NEW_SETTINGS_FOLDER), &old_runs);
    }
}

/// Moves the folder `old` to `new` as [`move_folder`] does, unless an older version runs (`old_runs` says, asked
/// only when there is something to move); says in the log when the old folder stays.
fn settle(old: &Path, new: &Path, old_runs: &dyn Fn() -> bool) -> Moved {
    let moved = if old.exists() && !new.exists() && old_runs() {
        Moved::Kept(format!("{} stays while an older version is running", old.display()))
    } else {
        move_folder(old, new)
    };
    if let Moved::Kept(reason) = &moved {
        log::warn!("the folder of older versions stays: {reason}");
    }
    moved
}

/// Removes the window state and the preferences macOS kept for the old app ID in `home`, when they are there.
// Human: Quill keeps the window's size and place in its own settings, so nothing the user chose is lost; what
// macOS kept would only lie there unused.
// Agent: REMOVES `Library/Saved Application State/<old ID>.savedState` and `Library/Preferences/<old ID>.plist`.
fn forget_old_app_id(home: &Path) {
    let library = home.join("Library");
    let state = library.join("Saved Application State").join(format!("{OLD_APP_ID}.savedState"));
    if state.exists()
        && let Err(error) = std::fs::remove_dir_all(&state)
    {
        log::warn!("the window state of older versions stays: {error}");
    }
    let preferences = library.join("Preferences").join(format!("{OLD_APP_ID}.plist"));
    if preferences.exists()
        && let Err(error) = std::fs::remove_file(&preferences)
    {
        log::warn!("the preferences of older versions stay: {error}");
    }
}

/// What the start of a window does with a bundle of the old name it runs from.
#[derive(Debug, PartialEq, Eq)]
pub enum BundleStep {
    /// Gives the bundle (first) the new name (second).
    Rename(PathBuf, PathBuf),
    /// Leaves the bundle its name, because something is under the new name beside it, and only shows it in the
    /// Finder.
    Show(PathBuf),
}

/// What to do with the bundle the program `exe` runs from, when that is an older version's bundle: rename it when
/// nothing is under the new name beside it yet (`exists` says), else show it; `None` for any other bundle.
#[must_use]
pub fn bundle_step(exe: &Path, exists: &dyn Fn(&Path) -> bool) -> Option<BundleStep> {
    let bundle = install::bundle_of(exe)?;
    if bundle.file_name()? != OLD_BUNDLE {
        return None;
    }
    Some(match new_name(&bundle, exists) {
        Some(renamed) => BundleStep::Rename(bundle, renamed),
        None => BundleStep::Show(bundle),
    })
}

/// The new name beside `bundle`, when `bundle` is an older version's and nothing is under the new name yet
/// (`exists` says); `None` for any other bundle, one the user renamed too.
#[must_use]
pub fn new_name(bundle: &Path, exists: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    if bundle.file_name()? != OLD_BUNDLE {
        return None;
    }
    let renamed = bundle.with_file_name(install::BUNDLE);
    (!exists(&renamed)).then_some(renamed)
}

/// On a Mac, gives an older version's bundle the new name and starts the app again from it with `args`; `true`
/// when it did, and this run should end. When the bundle can't take the new name (the name is taken, or the
/// folder can't be written to), it is only shown in the Finder; anywhere else nothing happens.
// Human: nothing renamed is nothing started, so there is no loop of starts: the app started under the new name
// isn't in an older version's bundle any more. A bundle that keeps the old name may be the hidden copy from
// Quill's disk image: it is shown, so that the user sees the second copy beside Quill.app and can remove it.
// Agent: RENAMES the running bundle in its real folder, RUNS chflags and SPAWNS `open`; only the start of a
// window run calls it.
#[must_use]
pub fn settle_bundle(args: &[OsString]) -> bool {
    if !cfg!(target_os = "macos") {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let (old, new) = match bundle_step(&exe, &|path| path.symlink_metadata().is_ok()) {
        None => return false,
        Some(BundleStep::Show(bundle)) => {
            log::warn!("the bundle of an older version keeps its name: {} is there already", bundle.with_file_name(install::BUNDLE).display());
            show_bundle(&bundle);
            return false;
        }
        Some(BundleStep::Rename(old, new)) => (old, new),
    };
    if !old.parent().is_some_and(install::writable) {
        log::warn!("the bundle of an older version keeps its name: its folder can't be written to");
        show_bundle(&old);
        return false;
    }
    if let Err(error) = std::fs::rename(&old, &new) {
        log::warn!("the bundle of an older version keeps its name: {error}");
        show_bundle(&old);
        return false;
    }
    // Human: the renamed bundle is shown in the Finder, also when it was hidden before.
    show_bundle(&new);
    match Command::new("/usr/bin/open").arg("-n").arg(&new).arg("--args").args(args).spawn() {
        Ok(_) => true,
        Err(error) => {
            log::warn!("the renamed app couldn't be started; this one goes on: {error}");
            false
        }
    }
}

/// Clears the Finder's hidden flag of `bundle`.
// Agent: RUNS chflags on the real bundle.
fn show_bundle(bundle: &Path) {
    match Command::new("/usr/bin/chflags").arg("nohidden").arg(bundle).status() {
        Ok(status) if status.success() => {}
        Ok(status) => log::warn!("{} may stay hidden in the Finder: chflags ended with {status}", bundle.display()),
        Err(error) => log::warn!("{} may stay hidden in the Finder: {error}", bundle.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("quill-legacy-{name}-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Keys by (service, name) in memory, with the four closures of `get_moving` over them.
    struct Keys {
        map: std::cell::RefCell<std::collections::HashMap<&'static str, String>>,
        fail_put: bool,
        forgot: std::cell::Cell<bool>,
    }

    impl Keys {
        fn with(entries: &[(&'static str, &str)], fail_put: bool) -> Self {
            let map = entries.iter().map(|(service, key)| (*service, (*key).to_owned())).collect();
            Self { map: std::cell::RefCell::new(map), fail_put, forgot: std::cell::Cell::new(false) }
        }

        fn run(&self) -> Result<Option<String>, String> {
            get_moving(
                &|| Ok(self.map.borrow().get("new").cloned()),
                &|| Ok(self.map.borrow().get("old").cloned()),
                &|key| {
                    if self.fail_put {
                        return Err("denied".to_owned());
                    }
                    self.map.borrow_mut().insert("new", key.to_owned());
                    Ok(())
                },
                &|| {
                    self.forgot.set(true);
                    self.map.borrow_mut().remove("old");
                    Ok(())
                },
            )
        }
    }

    #[test]
    fn key_under_new_name_is_read_and_old_untouched() {
        let keys = Keys::with(&[("new", "fresh"), ("old", "stale")], false);
        assert_eq!(keys.run(), Ok(Some("fresh".to_owned())));
        assert!(!keys.forgot.get());
        assert_eq!(keys.map.borrow().get("old").map(String::as_str), Some("stale"));
    }

    #[test]
    fn key_only_under_old_name_is_copied_then_old_forgotten() {
        let keys = Keys::with(&[("old", "stale")], false);
        assert_eq!(keys.run(), Ok(Some("stale".to_owned())));
        assert_eq!(keys.map.borrow().get("new").map(String::as_str), Some("stale"));
        assert!(keys.forgot.get());
        assert!(!keys.map.borrow().contains_key("old"));
    }

    #[test]
    fn old_key_kept_when_copy_fails() {
        let keys = Keys::with(&[("old", "stale")], true);
        assert_eq!(keys.run(), Ok(Some("stale".to_owned())));
        assert!(!keys.forgot.get());
        assert_eq!(keys.map.borrow().get("old").map(String::as_str), Some("stale"));
        assert!(!keys.map.borrow().contains_key("new"));
    }

    #[test]
    fn no_key_anywhere_is_none() {
        let keys = Keys::with(&[], false);
        assert_eq!(keys.run(), Ok(None));
        assert!(!keys.forgot.get());
    }

    #[test]
    fn move_folder_moves_old_when_new_missing() {
        let home = folder("moves");
        let (old, new) = (home.join(OLD_FOLDER), home.join(NEW_FOLDER));
        std::fs::create_dir_all(old.join("chats")).unwrap();
        std::fs::write(old.join("chats/a.json"), "{}").unwrap();
        assert_eq!(move_folder(&old, &new), Moved::Moved);
        assert!(new.join("chats/a.json").exists());
        assert!(!old.exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn move_folder_leaves_both_when_new_exists() {
        let home = folder("both");
        let (old, new) = (home.join(OLD_FOLDER), home.join(NEW_FOLDER));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(old.join("a.json"), "old").unwrap();
        std::fs::write(new.join("b.json"), "new").unwrap();
        assert!(matches!(move_folder(&old, &new), Moved::Kept(_)));
        assert_eq!(std::fs::read_to_string(old.join("a.json")).unwrap(), "old");
        assert_eq!(std::fs::read_to_string(new.join("b.json")).unwrap(), "new");
        assert!(!new.join("a.json").exists() && !old.join("b.json").exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn move_folder_without_old_is_nothing() {
        let home = folder("nothing");
        assert_eq!(move_folder(&home.join(OLD_FOLDER), &home.join(NEW_FOLDER)), Moved::Nothing);
        assert!(!home.join(NEW_FOLDER).exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn folders_stay_while_an_older_version_runs() {
        let home = folder("runs");
        let (old, new) = (home.join(OLD_FOLDER), home.join(NEW_FOLDER));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("a.json"), "old").unwrap();
        assert!(matches!(settle(&old, &new, &|| true), Moved::Kept(_)));
        assert!(old.join("a.json").exists() && !new.exists());
        // Human: once it has been quit, the next start moves them.
        assert_eq!(settle(&old, &new, &|| false), Moved::Moved);
        assert!(new.join("a.json").exists() && !old.exists());
        // Human: with nothing to move, the running programs aren't asked for.
        let asked = std::cell::Cell::new(false);
        let ask = || {
            asked.set(true);
            true
        };
        assert_eq!(settle(&old, &new, &ask), Moved::Nothing);
        std::fs::create_dir_all(&old).unwrap();
        assert!(matches!(settle(&old, &new, &ask), Moved::Kept(_)));
        assert!(!asked.get() && old.exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn pick_uses_old_folder_when_only_it_exists() {
        let home = folder("pick-old");
        let (old, new) = (home.join(OLD_FOLDER), home.join(NEW_FOLDER));
        std::fs::create_dir_all(&old).unwrap();
        assert_eq!(pick(new, old.clone()), old);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn pick_prefers_new_when_both_exist() {
        let home = folder("pick-both");
        let (old, new) = (home.join(OLD_FOLDER), home.join(NEW_FOLDER));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        assert_eq!(pick(new.clone(), old), new);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn pick_new_when_neither_exists() {
        let home = folder("pick-none");
        let (old, new) = (home.join(OLD_FOLDER), home.join(NEW_FOLDER));
        assert_eq!(pick(new.clone(), old), new);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn bundle_rename_from_pencraft_app() {
        let applications = Path::new("/Applications");
        let exe = applications.join(OLD_BUNDLE).join("Contents/MacOS/quill");
        let renamed = Some(BundleStep::Rename(applications.join(OLD_BUNDLE), applications.join("Quill.app")));
        assert_eq!(bundle_step(&exe, &|_| false), renamed);
        // Human: the program inside still has its old name until the new one's first update.
        let older = applications.join(OLD_BUNDLE).join("Contents/MacOS/pencraft");
        assert_eq!(bundle_step(&older, &|_| false), renamed);
    }

    #[test]
    fn bundle_rename_skipped_when_target_exists_or_not_pencraft() {
        let applications = Path::new("/Applications");
        let exe = applications.join(OLD_BUNDLE).join("Contents/MacOS/quill");
        // Human: with Quill.app there already, the running copy keeps its name and is only shown in the Finder.
        assert_eq!(bundle_step(&exe, &|path| path == applications.join("Quill.app")), Some(BundleStep::Show(applications.join(OLD_BUNDLE))));
        assert_eq!(bundle_step(&applications.join("Quill.app/Contents/MacOS/quill"), &|_| false), None);
        assert_eq!(bundle_step(Path::new("/Users/me/quill/app/target/release/quill"), &|_| false), None);
        assert_eq!(bundle_step(&applications.join("Other.app/Contents/MacOS/quill"), &|_| false), None);
    }

    #[test]
    fn the_old_app_ids_window_state_and_preferences_are_removed() {
        let home = folder("app-id");
        let state = home.join("Library/Saved Application State").join(format!("{OLD_APP_ID}.savedState"));
        let preferences = home.join("Library/Preferences").join(format!("{OLD_APP_ID}.plist"));
        let kept = home.join("Library/Preferences/dev.quill.desktop.plist");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(home.join("Library/Preferences")).unwrap();
        std::fs::write(state.join("windows.plist"), "x").unwrap();
        std::fs::write(&preferences, "x").unwrap();
        std::fs::write(&kept, "x").unwrap();
        forget_old_app_id(&home);
        assert!(!state.exists() && !preferences.exists());
        assert!(kept.exists());
        // Human: with nothing left to remove, nothing happens.
        forget_old_app_id(&home);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn own_program_is_quill_beside_the_alias() {
        let folder = Path::new("/pf/Quill");
        let quill = |path: &Path| path == folder.join("quill.exe");
        assert_eq!(program_beside(folder.join("pencraft.exe"), &quill), folder.join("quill.exe"));
        assert_eq!(program_beside(folder.join("PENCRAFT.EXE"), &quill), folder.join("quill.exe"));
        assert_eq!(program_beside(folder.join("quill.exe"), &quill), folder.join("quill.exe"));
        // Human: an older version's program with no Quill beside it is what runs; nothing else is made up.
        assert_eq!(program_beside(PathBuf::from("/tools/pencraft.exe"), &quill), PathBuf::from("/tools/pencraft.exe"));
        let mac = Path::new("/Applications/Quill.app/Contents/MacOS");
        assert_eq!(program_beside(mac.join("pencraft"), &|path| path == mac.join("quill")), mac.join("quill"));
        assert_eq!(program_beside(mac.join("quill"), &|_| false), mac.join("quill"));
    }

    fn variables(set: &[(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
        let set = set.to_vec();
        move |name| set.iter().find(|(key, _)| *key == name).map(|(_, value)| OsString::from(*value))
    }

    #[test]
    fn old_config_variable_is_still_followed() {
        let old = (OLD_CONFIG_VARIABLE, "/x");
        assert_eq!(settings_location(&variables(&[old])), Some(Location::Dir(PathBuf::from("/x"))));
        assert_eq!(settings_location(&variables(&[old, (NEW_CONFIG_VARIABLE, "/y")])), None);
        assert_eq!(settings_location(&variables(&[(OLD_CONFIG_VARIABLE, "")])), Some(Location::Memory));
        assert_eq!(settings_location(&variables(&[(NEW_CONFIG_VARIABLE, "")])), None);
        assert_eq!(settings_location(&variables(&[])), None);
    }
}
