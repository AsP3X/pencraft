//! Transition (old name): remove in the cleanup release.
//!
//! The files of older versions in a folder: finding them and writing them anew as Quill writes files now.
// Human: an old bundle (`.pencraft`) is written as a `.quill` file beside it, and the old one stays. A `.quill`
// or `.pen` file that is stamped with the old key is written again in place, atomically. Nothing here is
// deleted, and what can't be updated is said with a reason: a document that is open, a `.quill` file that is
// there already, a file that can't be read.
// Agent: READS and WRITES files under the folder given; BLOCKS: call it off the main thread, and never from
// tests with a folder that isn't temporary.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::bundle::{self, Opened};

use super::OLD_ENDING;

/// The deepest folder [`find`] goes into.
const DEEPEST: usize = 32;
/// The largest `.pen` file [`find`] reads to look at its stamp.
const MOST_READ: u64 = 64 * 1024 * 1024;
/// The folder pictures are kept in: nothing in it is a document of its own.
const PICTURES: &str = "images";

/// What is old about a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A bundle of an older version: written as a `.quill` file beside it.
    Bundle,
    /// A `.quill` or `.pen` file whose stamp has the old key: written again in place.
    Stamped,
}

/// A file of an older version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Old {
    /// Where it is.
    pub path: PathBuf,
    /// What is old about it.
    pub kind: Kind,
}

/// What [`sweep`] did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Swept {
    /// The files that are written now: a `.quill` file beside an old bundle, or the file itself.
    pub updated: Vec<PathBuf>,
    /// The old files that were left as they are, each with the reason.
    pub skipped: Vec<(PathBuf, String)>,
}

impl Swept {
    /// What to tell the user: how many files were updated and, when some weren't, the first three reasons.
    #[must_use]
    pub fn sentence(&self) -> String {
        let plural = |count: usize| if count == 1 { "file" } else { "files" };
        let said = format!("Updated {} {}.", self.updated.len(), plural(self.updated.len()));
        if self.skipped.is_empty() {
            return said;
        }
        let name = |path: &Path| path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let reasons: Vec<String> = self.skipped.iter().take(3).map(|(path, why)| format!("{}: {why}", name(path))).collect();
        let more = if self.skipped.len() > 3 { format!(" and {} more", self.skipped.len() - 3) } else { String::new() };
        let (count, were) = (self.skipped.len(), if self.skipped.len() == 1 { "was" } else { "were" });
        format!("{said} {count} {were} skipped: {}{more}.", reasons.join("; "))
    }
}

fn ends(path: &Path, ending: &str) -> bool {
    path.extension().is_some_and(|has| has.eq_ignore_ascii_case(ending))
}

/// The old files in `folder` and the folders in it, by path.
// Human: symlinks are not followed (a loop can't trap the search), folders that start with a dot are left
// alone, and so are the pictures' folders. Only the document of a file is read to tell.
// Agent: READS directories, and the document of each `.quill` and `.pen` file; BLOCKS on it.
#[must_use]
pub fn find(folder: &Path) -> Vec<Old> {
    let mut found = Vec::new();
    look(folder, 0, &mut found);
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

fn look(folder: &Path, depth: usize, found: &mut Vec<Old>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.filter_map(Result::ok) {
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if kind.is_dir() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if depth < DEEPEST && !name.starts_with('.') && name != PICTURES {
                look(&path, depth + 1, found);
            }
        } else if kind.is_file()
            && let Some(kind) = classify(&path)
        {
            found.push(Old { path, kind });
        }
    }
}

/// What is old about the file at `path`, if anything.
fn classify(path: &Path) -> Option<Kind> {
    if ends(path, OLD_ENDING) {
        return Some(Kind::Bundle);
    }
    let old_stamp = if ends(path, bundle::ENDING) {
        bundle::peek(path)?.old_stamp
    } else if ends(path, bundle::PLAIN) {
        read_plain(path)?.old_stamp
    } else {
        return None;
    };
    old_stamp.then_some(Kind::Stamped)
}

fn read_plain(path: &Path) -> Option<pen_doc::Document> {
    let mut text = String::new();
    File::open(path).ok()?.take(MOST_READ + 1).read_to_string(&mut text).ok()?;
    if u64::try_from(text.len()).ok()? > MOST_READ {
        return None;
    }
    pen_doc::read(&text).ok()
}

fn same(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Writes the file `old` as Quill writes files now, and gives where the new file is.
///
/// # Errors
/// A sentence saying why the file was left as it is: it is open (in `open`), a `.quill` file of its name is
/// there already, it can't be read, or the new file can't be written.
// Human: a document that is open is not touched: its tab saves it as it likes. An old bundle stays, as it does
// when it is saved from a tab; a stamped file is written again where it is.
// Agent: READS `old`; WRITES one file, atomically; BLOCKS on both.
pub fn update(old: &Old, open: &[PathBuf]) -> Result<PathBuf, String> {
    if open.iter().any(|path| same(path, &old.path)) {
        return Err("it is open: close it first".to_owned());
    }
    match old.kind {
        Kind::Bundle => {
            let target = bundle::successor(&old.path).ok_or("it has no file to be written beside it")?;
            if target.exists() || open.iter().any(|path| same(path, &target)) {
                let name = target.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                return Err(format!("{name} is there already"));
            }
            write_bundle(bundle::open(&old.path)?, &target, false)?;
            Ok(target)
        }
        Kind::Stamped if ends(&old.path, bundle::PLAIN) => {
            let text = std::fs::read_to_string(&old.path).map_err(|error| error.to_string())?;
            let mut doc = pen_doc::read(&text).map_err(|error| error.to_string())?;
            if !doc.old_stamp {
                return Err("it isn't stamped by an older version".to_owned());
            }
            pen_doc::stamp::apply(&mut doc);
            let written = pen_doc::write(&doc).map_err(|error| error.to_string())?;
            craft_atomic::atomic_write(&old.path, written.as_bytes()).map_err(|error| error.to_string())?;
            Ok(old.path.clone())
        }
        Kind::Stamped => {
            let opened = bundle::open(&old.path)?;
            // Human: the file stays as it is when writing it here could lose something: a part of a later
            // version that only it knows, or a file in it that was damaged.
            if opened.later || !opened.told.is_empty() {
                opened.work.discard();
                return Err("it was written by a later version, or holds a damaged file".to_owned());
            }
            if !opened.doc.old_stamp {
                opened.work.discard();
                return Err("it isn't stamped by an older version".to_owned());
            }
            write_bundle(opened, &old.path, true)?;
            Ok(old.path.clone())
        }
    }
}

/// Packs the bundle that was opened and writes it to `to`; its working folder is removed in any case. A new
/// file ([`publish`]) must not be there; with `replace` the file is the one that was opened, written anew, and
/// nothing of what was unpacked may be left out: packing keeps only the files the document names, so a file it
/// doesn't name makes this refuse and leaves `to` as it is.
fn write_bundle(opened: Opened, to: &Path, replace: bool) -> Result<(), String> {
    let Opened { mut doc, work, kept, .. } = opened;
    pen_doc::stamp::apply(&mut doc);
    let written = bundle::pack(&doc, work.folder(), &kept).and_then(|packed| {
        if replace {
            let packed_names = bundle::quill::read(&packed.bytes, u64::MAX)?.entries.into_iter().map(|entry| entry.name).collect::<Vec<_>>();
            if let Some(left) = unpacked_files(work.folder()).into_iter().find(|name| !packed_names.contains(name)) {
                return Err(format!("it holds {left}, which its document doesn't name and a new file would leave out"));
            }
        }
        if replace {
            craft_atomic::atomic_write(to, &packed.bytes).map_err(|error| format!("{}: {error}", to.display()))
        } else {
            publish(&packed.bytes, to)
        }
    });
    work.discard();
    written
}

/// The files lying in the working folder `folder`, by their path inside it.
fn unpacked_files(folder: &Path) -> Vec<String> {
    fn walk(folder: &Path, prefix: &str, found: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(folder) else { return };
        for entry in entries.filter_map(Result::ok) {
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => walk(&entry.path(), &format!("{name}/"), found),
                Ok(kind) if kind.is_file() && name != ".held" => found.push(name),
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    walk(folder, "", &mut found);
    found
}

/// Writes `bytes` as the new file `to`, which is left alone when it is there.
///
/// # Errors
/// A sentence when `to` is there (also when it came while this ran) or can't be written.
// Human: the bytes are written beside `to` first and linked into place, which fails when `to` is there: a file
// that came while the bundle was being packed (a save, a sync) is never written over. Where links aren't
// possible the bytes are written to `to` itself, which is opened only when it isn't there.
fn publish(bytes: &[u8], to: &Path) -> Result<(), String> {
    use std::io::Write;
    let name = to.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let there = || format!("{name} is there already");
    if to.exists() {
        return Err(there());
    }
    let staged = to.with_file_name(format!(".{name}.{}.staged", std::process::id()));
    craft_atomic::atomic_write(&staged, bytes).map_err(|error| format!("{}: {error}", staged.display()))?;
    let linked = std::fs::hard_link(&staged, to);
    let _ = std::fs::remove_file(&staged);
    match linked {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Err(there()),
        Err(_) => {
            let mut file =
                std::fs::OpenOptions::new().write(true).create_new(true).open(to).map_err(|error| {
                    if error.kind() == std::io::ErrorKind::AlreadyExists { there() } else { format!("{}: {error}", to.display()) }
                })?;
            file.write_all(bytes).and_then(|()| file.sync_all()).map_err(|error| format!("{}: {error}", to.display()))
        }
    }
}

/// Updates every old file in `folder` ([`find`], [`update`]); `open` are the documents that are open.
// Agent: as [`find`] and [`update`]; BLOCKS: call it off the main thread.
#[must_use]
pub fn sweep(folder: &Path, open: &[PathBuf]) -> Swept {
    let mut swept = Swept::default();
    for old in find(folder) {
        match update(&old, open) {
            Ok(new) => swept.updated.push(new),
            Err(why) => swept.skipped.push((old.path, why)),
        }
    }
    swept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::zip;
    use pen_doc::stamp::OLD_KEY;
    use serde_json::json;

    const DESIGN: &str =
        r##"{"version":"2.22","children":[{"type":"rectangle","id":"a","fill":"#ff0000"},{"type":"text","id":"t","content":"hi"}]}"##;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("quill-files-{name}-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn old_doc() -> pen_doc::Document {
        let mut doc = pen_doc::read(DESIGN).unwrap();
        doc.extra.insert(OLD_KEY.to_owned(), json!({"format": 1}));
        doc
    }

    fn old_bundle(path: &Path) {
        let text = pen_doc::write(&old_doc()).unwrap();
        let entries = [zip::Entry { name: bundle::DOCUMENT.to_owned(), bytes: text.into_bytes() }];
        std::fs::write(path, zip::write(&entries).unwrap()).unwrap();
    }

    fn stamped_quill(path: &Path, doc: &pen_doc::Document) {
        std::fs::write(path, bundle::pack(doc, path.parent().unwrap(), &[]).unwrap().bytes).unwrap();
    }

    fn stamped_pen(path: &Path) {
        std::fs::write(path, pen_doc::write(&old_doc()).unwrap()).unwrap();
    }

    fn names(found: &[Old], root: &Path) -> Vec<String> {
        // Human: the names are compared with `/` between folders on every system.
        found.iter().map(|old| old.path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/")).collect()
    }

    #[test]
    fn find_lists_old_bundles_and_old_stamps_only() {
        let root = folder("find");
        old_bundle(&root.join(format!("a.{OLD_ENDING}")));
        stamped_quill(&root.join("b.quill"), &old_doc());
        stamped_quill(&root.join("c.quill"), &pen_doc::read(DESIGN).unwrap());
        stamped_pen(&root.join("d.pen"));
        std::fs::write(root.join("e.pen"), DESIGN).unwrap();
        // Left alone: hidden folders, pictures' folders, and folders that only a link leads to.
        for skipped in [".hidden", "images"] {
            std::fs::create_dir_all(root.join(skipped)).unwrap();
            stamped_pen(&root.join(skipped).join("x.pen"));
        }
        std::fs::create_dir_all(root.join("deeper")).unwrap();
        stamped_pen(&root.join("deeper/f.pen"));
        #[cfg(unix)]
        std::os::unix::fs::symlink(&root, root.join("loop")).unwrap();
        let found = find(&root);
        assert_eq!(names(&found, &root), ["a.pencraft", "b.quill", "d.pen", "deeper/f.pen"]);
        assert_eq!(found[0].kind, Kind::Bundle);
        assert!(found[1..].iter().all(|old| old.kind == Kind::Stamped));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn update_bundle_writes_quill_beside_and_keeps_old() {
        let root = folder("bundle");
        let old = root.join(format!("a.{OLD_ENDING}"));
        old_bundle(&old);
        let new = update(&Old { path: old.clone(), kind: Kind::Bundle }, &[]).unwrap();
        assert_eq!(new, root.join("a.quill"));
        assert!(old.exists());
        let opened = bundle::open(&new).unwrap();
        let before = bundle::open(&old).unwrap();
        assert_eq!(opened.doc.children, before.doc.children);
        assert_eq!(opened.doc.children.len(), 2);
        assert!(!opened.doc.old_stamp && opened.doc.quill.is_some());
        opened.work.discard();
        before.work.discard();
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn update_stamped_rewrites_in_place() {
        let root = folder("stamped");
        let (pen, quill) = (root.join("d.pen"), root.join("b.quill"));
        stamped_pen(&pen);
        stamped_quill(&quill, &old_doc());
        for (path, plain) in [(&pen, true), (&quill, false)] {
            let before = if plain { pen_doc::read(&std::fs::read_to_string(path).unwrap()).unwrap() } else { bundle::peek(path).unwrap() };
            assert!(before.old_stamp);
            assert_eq!(update(&Old { path: path.clone(), kind: Kind::Stamped }, &[]), Ok(path.clone()));
            let after = if plain { pen_doc::read(&std::fs::read_to_string(path).unwrap()).unwrap() } else { bundle::peek(path).unwrap() };
            assert!(!after.old_stamp && after.quill.is_some() && !after.extra.contains_key(OLD_KEY));
            assert_eq!(after.children, before.children);
            assert_eq!(after.version, before.version);
        }
        assert!(!std::fs::read_to_string(&pen).unwrap().contains(OLD_KEY));
        assert!(!std::fs::read_dir(&root).unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().contains("tmp")));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn sweep_skips_open_existing_and_unreadable() {
        let root = folder("sweep");
        let (open, taken, broken) = (root.join("open.pen"), root.join(format!("x.{OLD_ENDING}")), root.join(format!("y.{OLD_ENDING}")));
        stamped_pen(&open);
        old_bundle(&taken);
        std::fs::write(root.join("x.quill"), b"somebody else's").unwrap();
        std::fs::write(&broken, b"garbage bytes").unwrap();
        // A `.quill` file that can't be read isn't found as an old one, and isn't touched.
        std::fs::write(root.join("z.quill"), b"garbage bytes").unwrap();
        let (before_open, before_taken, before_broken) =
            (std::fs::read(&open).unwrap(), std::fs::read(&taken).unwrap(), std::fs::read(&broken).unwrap());
        let swept = sweep(&root, std::slice::from_ref(&open));
        assert!(swept.updated.is_empty(), "{swept:?}");
        let skipped: Vec<&PathBuf> = swept.skipped.iter().map(|(path, _)| path).collect();
        assert_eq!(skipped, [&open, &taken, &broken]);
        assert!(swept.skipped.iter().all(|(_, why)| !why.is_empty()));
        assert_eq!(std::fs::read(&open).unwrap(), before_open);
        assert_eq!(std::fs::read(&taken).unwrap(), before_taken);
        assert_eq!(std::fs::read(&broken).unwrap(), before_broken);
        assert_eq!(std::fs::read(root.join("x.quill")).unwrap(), b"somebody else's");
        assert_eq!(std::fs::read(root.join("z.quill")).unwrap(), b"garbage bytes");
        assert!(swept.sentence().starts_with("Updated 0 files. 3 were skipped: "), "{}", swept.sentence());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn publish_never_writes_over_a_file_that_came_meanwhile() {
        let root = folder("publish");
        let target = root.join("a.quill");
        std::fs::write(&target, b"saved by the user meanwhile").unwrap();
        assert_eq!(publish(b"new bytes", &target), Err("a.quill is there already".to_owned()));
        assert_eq!(std::fs::read(&target).unwrap(), b"saved by the user meanwhile");
        let free = root.join("b.quill");
        assert_eq!(publish(b"new bytes", &free), Ok(()));
        assert_eq!(std::fs::read(&free).unwrap(), b"new bytes");
        // Nothing staged is left behind.
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_stamped_quill_with_a_file_its_document_does_not_name_is_skipped() {
        let root = folder("extra");
        let path = root.join("b.quill");
        let doc = old_doc();
        let packed = bundle::pack(&doc, &root, &[]).unwrap();
        let mut entries = bundle::quill::read(&packed.bytes, u64::MAX).unwrap().entries;
        entries.push(bundle::quill::Entry { kind: bundle::quill::FILE, name: "notes/extra.txt".to_owned(), bytes: b"keep me".to_vec() });
        std::fs::write(&path, bundle::quill::write(&entries).unwrap()).unwrap();
        let before = std::fs::read(&path).unwrap();
        let said = update(&Old { path: path.clone(), kind: Kind::Stamped }, &[]).unwrap_err();
        assert!(said.contains("notes/extra.txt"), "{said}");
        assert_eq!(std::fs::read(&path).unwrap(), before);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn sweep_updates_and_tells() {
        let root = folder("tells");
        stamped_pen(&root.join("a.pen"));
        let swept = sweep(&root, &[]);
        assert_eq!(swept.sentence(), "Updated 1 file.");
        assert_eq!(sweep(&root, &[]), Swept::default());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
