//! Transition (old name): remove in the cleanup release.
//!
//! What Quill still knows of its old name: the folder of older versions, and moving it to where Quill keeps its
//! things now.
// Human: users of older versions have their chats, pictures and recovery files in the old folder. The first
// start of a window moves the whole folder with one rename; nothing is merged, so two Quills starting at the
// same moment can't lose anything: the one that finds the new folder already there uses it.
// Agent: READS and RENAMES folders in the home folder; call `settle_home` only from a run that opens a window,
// and never from tests (they give `move_folder` temporary folders).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use craft_settings::Location;

pub mod files;

/// The ending of the bundles older versions wrote.
pub const OLD_ENDING: &str = "pencraft";
/// The home folder's data folder in older versions.
pub const OLD_FOLDER: &str = ".pencraft";
/// The home folder's data folder now.
pub const NEW_FOLDER: &str = ".quill";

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
/// and says in the log when one stays.
// Agent: WRITES (renames) in the real home and config folders: only the start of a window run calls it.
pub fn settle_home() {
    if let Some(home) = crate::imagery::store::home() {
        settle(&home.join(OLD_FOLDER), &home.join(NEW_FOLDER));
    }
    if let Some(config) = dirs::config_dir() {
        settle(&config.join(OLD_SETTINGS_FOLDER), &config.join(NEW_SETTINGS_FOLDER));
    }
}

fn settle(old: &Path, new: &Path) {
    if let Moved::Kept(reason) = move_folder(old, new) {
        log::warn!("the folder of older versions stays: {reason}");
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
