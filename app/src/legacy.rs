//! Transition (old name): remove in the cleanup release.
//!
//! What Quill still knows of its old name: the folder of older versions, and moving it to where Quill keeps its
//! things now.
// Human: users of older versions have their chats, pictures and recovery files in the old folder. The first
// start of a window moves the whole folder with one rename; nothing is merged, so two Quills starting at the
// same moment can't lose anything: the one that finds the new folder already there uses it.
// Agent: READS and RENAMES folders in the home folder; call `settle_home` only from a run that opens a window,
// and never from tests (they give `move_folder` temporary folders).

use std::path::{Path, PathBuf};

/// The home folder's data folder in older versions.
pub const OLD_FOLDER: &str = ".pencraft";
/// The home folder's data folder now.
pub const NEW_FOLDER: &str = ".quill";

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

/// Moves the home folder's data folder to its new name, and says in the log when it stays.
// Agent: WRITES (renames) in the real home folder: only the start of a window run calls it.
pub fn settle_home() {
    let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from) else {
        return;
    };
    if let Moved::Kept(reason) = move_folder(&home.join(OLD_FOLDER), &home.join(NEW_FOLDER)) {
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
}
