//! Transition (old name): remove in the cleanup release.
//!
//! Installed copies of older versions: finding them, and removing them.

// Human: Quill doesn't continue while an older version is installed beside it (`app::gate`). An older version
// is found by what it is, not by where it is: a Mac app by its app ID, a Windows install by its uninstall
// entry, and a plain program on PATH by its file name. Quill's own copies never count, nor anything in the
// Trash or the Recycle Bin, nor a copy on a volume that can't be written to (a mounted disk image, a Time
// Machine backup), since none of those starts by itself.
// Agent: `find` READS the disk and the registry and RUNS `mdfind`, `plutil`, `mount`, `ps`, `reg` and
// `powershell`; `remove` MOVES a bundle into the Trash or RUNS the Finder, `lsregister`, or an uninstaller and
// waits for it. Both BLOCK: call them on a thread of their own, and never from tests (they would find and
// remove the user's real copies). Tests use the pure functions below.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::clients::OLD_PROGRAMS;
use super::{OLD_APP_ID, OLD_ENDING, OLD_UPGRADE_CODE};

/// What is said when a copy is removed while it runs.
const QUIT_FIRST: &str = "Quit the older version first.";
/// What is said of a plain program, which Quill leaves to the user.
const DELETE_YOURSELF: &str = "Delete this file yourself, then choose Check again.";
/// What is said when only an administrator can remove a copy.
const ADMIN: &str = "An administrator has to remove it. Ask one to, then choose Check again.";
/// What is said when the user cancelled a removal.
const CANCELLED: &str = "The removal was cancelled.";
/// The program that keeps the Mac's list of which app opens which files.
const LSREGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";
/// Where the uninstall entries are, under `HKLM` and `HKCU`.
const UNINSTALL_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
/// Where Windows lists the products of an `UpgradeCode`, under `HKLM` for installs for everyone and under
/// `HKCU` for one user's.
const UPGRADE_KEYS: [&str; 2] = [r"HKLM\SOFTWARE\Classes\Installer\UpgradeCodes", r"HKCU\Software\Microsoft\Installer\UpgradeCodes"];
/// What Windows says when a program can only start with an administrator's consent (`ERROR_ELEVATION_REQUIRED`).
const ELEVATION_REQUIRED: i32 = 740;
/// Windows' "access denied", from a program or from starting one.
const ACCESS_DENIED: i32 = 5;
/// What an MSI says when the install failed, which for an install for everyone means its rights were missing.
const MSI_FAILED: i32 = 1603;
/// What an MSI says when the user cancelled it.
const MSI_CANCELLED: i32 = 1602;
/// What an MSI says when it worked and Windows has to restart to finish.
const MSI_RESTART: i32 = 3010;
/// The highest number a name in the Trash gets; past it the rename fails, and the Finder takes over.
const MOST_NUMBERED: u32 = 999;

/// An installed copy of an older version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copy {
    /// Where it is: the bundle, the install's folder, or the program.
    pub at: PathBuf,
    /// How it is removed.
    pub how: How,
    /// Whether it was running when it was found.
    pub running: bool,
}

/// How a [`Copy`] is removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// A Mac app, which goes into the Trash.
    Bundle,
    /// A Windows install, removed by its own uninstaller: `command`, which needs an administrator when `admin`.
    Uninstall {
        /// The uninstaller and what it is given.
        command: Vec<OsString>,
        /// Whether it was installed for everyone, so that removing it needs an administrator.
        admin: bool,
    },
    /// A plain program, which Quill doesn't delete.
    Program,
}

/// A Windows uninstall entry, as far as Quill reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// The name the entry is shown with (`DisplayName`).
    pub display_name: String,
    /// Where it was installed (`InstallLocation`); empty when the entry doesn't say.
    pub install_location: String,
    /// The MSI's `UpgradeCode`, when it is one; empty otherwise.
    pub upgrade_code: String,
    /// The command that removes it (`UninstallString`).
    pub uninstall_string: String,
}

/// Whether the text of an `Info.plist` (XML) is an older version's: its bundle identifier is the old app ID.
// Human: the name doesn't count. The hidden bundle of the old name in Quill's own disk image has the new ID.
#[must_use]
pub fn is_old_bundle(info_plist: &str) -> bool {
    let Some((_, after)) = info_plist.split_once("<key>CFBundleIdentifier</key>") else { return false };
    let Some((_, value)) = after.split_once("<string>") else { return false };
    value.split_once("</string>").is_some_and(|(id, _)| id.trim() == OLD_APP_ID)
}

/// Whether a copy at `path` counts: not Quill's own (`own`, its bundle or program), not in the Trash or the
/// Recycle Bin (`trash`, and any `.Trashes` or `$Recycle.Bin` folder), and not on a volume that can't be written
/// to (`read_only` says).
#[must_use]
pub fn counts(path: &Path, own: &Path, trash: &[PathBuf], read_only: &dyn Fn(&Path) -> bool) -> bool {
    let thrown = |name: &OsStr| [".Trash", ".Trashes", "$Recycle.Bin"].iter().any(|bin| name.eq_ignore_ascii_case(bin));
    !path.starts_with(own)
        && !trash.iter().any(|bin| path.starts_with(bin))
        && !path.components().any(|part| thrown(part.as_os_str()))
        && !read_only(path)
}

/// Whether a Windows uninstall entry is an older version's: an MSI of the old `UpgradeCode` that isn't Quill's
/// own, or an entry whose name or folder still has the old name. Quill's own entries, the setup wizard's (the
/// same `AppId`, now named Quill) and the MSI's (the same `UpgradeCode`), are not.
#[must_use]
pub fn is_old_install(entry: &Entry) -> bool {
    let old_named = |text: &str| text.to_ascii_lowercase().contains(OLD_ENDING);
    let folder = entry.install_location.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or_default();
    let old_code = entry.upgrade_code.trim_matches(['{', '}']).eq_ignore_ascii_case(OLD_UPGRADE_CODE);
    let own = entry.display_name.trim().eq_ignore_ascii_case("Quill") && !old_named(folder);
    (old_code && !own) || old_named(&entry.display_name) || old_named(folder)
}

/// Whether the file at `path` is the program of an older version: it has the old program's name, and no Quill
/// program lies beside it (the setup wizard and the MSI put the old name beside Quill's own program, as an alias).
#[must_use]
pub fn is_old_program(path: &Path) -> bool {
    let Some(name) = path.file_name() else { return false };
    let old = OLD_PROGRAMS.iter().any(|program| name.eq_ignore_ascii_case(program));
    old && !["quill", "quill.exe"].iter().any(|own| path.with_file_name(own).is_file())
}

/// Finds the installed copies of older versions.
// Agent: READS and RUNS programs (see the top of the file); BLOCKS for up to a few seconds.
#[must_use]
pub fn find() -> Vec<Copy> {
    let home = crate::imagery::store::home();
    let own = own_place().unwrap_or_default();
    let trash: Vec<PathBuf> = home.iter().map(|home| home.join(".Trash")).collect();
    let mounts = if cfg!(target_os = "macos") { read_only_mounts(&printed("/sbin/mount", &[]).unwrap_or_default()) } else { Vec::new() };
    let read_only = |path: &Path| mounts.iter().any(|mount| path.starts_with(mount));
    let mut found: Vec<(PathBuf, How)> = Vec::new();
    if cfg!(target_os = "macos") {
        for bundle in mac_bundles(home.as_deref()) {
            if counts(&bundle, &own, &trash, &read_only) && read_plist(&bundle).is_some_and(|plist| is_old_bundle(&plist)) {
                found.push((bundle, How::Bundle));
            }
        }
    }
    if cfg!(windows) {
        for (entry, admin) in windows_entries() {
            if is_old_install(&entry)
                && let Some(command) = uninstall_command(&entry)
            {
                found.push((install_place(&entry), How::Uninstall { command, admin }));
            }
        }
    }
    for folder in crate::settings::program_folders() {
        for name in OLD_PROGRAMS {
            let path = folder.join(name);
            let real = path.canonicalize().unwrap_or_else(|_| path.clone());
            let inside = |at: &PathBuf| path.starts_with(at) || real.starts_with(at);
            if path.is_file() && is_old_program(&path) && counts(&real, &own, &trash, &read_only) && !found.iter().any(|(at, _)| inside(at)) {
                found.push((path, How::Program));
            }
        }
    }
    let processes = process_paths();
    let mut copies: Vec<Copy> = Vec::new();
    for (at, how) in found {
        if !copies.iter().any(|copy| copy.at == at) {
            copies.push(Copy { running: runs_inside(&processes, &at), at, how });
        }
    }
    copies
}

/// Removes `copy`: a Mac app goes into the Trash, a Windows install is uninstalled by its own uninstaller, and a
/// plain program is left to the user. Nothing is removed while the copy runs.
///
/// # Errors
/// What the user is told: why the copy is still there, and what to do.
// Agent: MOVES or DELETES the bundle, or RUNS the uninstaller and WAITS for it; see the top of the file.
pub fn remove(copy: &Copy) -> Result<(), String> {
    let running = copy.running || runs_inside(&process_paths(), &copy.at);
    remove_with(&Copy { running, ..copy.clone() }, &run_waiting)
}

/// [`remove`], with `run` running an uninstaller and giving its exit code (`None` when it had none).
fn remove_with(copy: &Copy, run: &dyn Fn(&[OsString]) -> std::io::Result<Option<i32>>) -> Result<(), String> {
    if copy.running {
        return Err(QUIT_FIRST.to_owned());
    }
    match &copy.how {
        How::Program => Err(DELETE_YOURSELF.to_owned()),
        How::Bundle => throw_away(&copy.at),
        How::Uninstall { command, admin } => match run(command) {
            Ok(Some(0 | MSI_RESTART)) => Ok(()),
            Ok(Some(MSI_CANCELLED)) => Err(CANCELLED.to_owned()),
            Ok(Some(MSI_FAILED | ACCESS_DENIED)) if *admin => Err(ADMIN.to_owned()),
            Ok(Some(code)) => Err(format!("The uninstaller stopped with code {code}. Choose Check again to see whether it is gone.")),
            Ok(None) => Err("The uninstaller stopped before it was done.".to_owned()),
            Err(error) if *admin && error.raw_os_error() == Some(ACCESS_DENIED) => Err(ADMIN.to_owned()),
            Err(error) => Err(format!("The uninstaller couldn't be started: {error}")),
        },
    }
}

/// Shows `path` in the Finder or the Explorer, selected.
// Agent: SPAWNS `open -R` or `explorer /select,`; elsewhere the folder's own program (`xdg-open`).
pub fn show(path: &Path) {
    let mut command = if cfg!(target_os = "macos") {
        let mut command = Command::new("/usr/bin/open");
        command.arg("-R").arg(path);
        command
    } else if cfg!(windows) {
        let mut command = Command::new("explorer");
        // Human: the Explorer reads `/select,` and the path as one argument, the path in quotes of its own.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::raw_arg(&mut command, format!("/select,\"{}\"", path.display()));
        #[cfg(not(windows))]
        command.arg(path);
        command
    } else {
        let mut command = Command::new("xdg-open");
        command.arg(path.parent().unwrap_or(path));
        command
    };
    if let Err(error) = command.stdin(Stdio::null()).spawn() {
        log::warn!("couldn't show {} in its folder: {error}", path.display());
    }
}

/// Quill's own place: its bundle on a Mac, its program elsewhere.
fn own_place() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    let program = program.canonicalize().unwrap_or(program);
    Some(crate::update::install::bundle_of(&program).unwrap_or(program))
}

/// The Mac apps that may be older versions: those Spotlight knows by the old app ID, and every app in the
/// Applications folders (Spotlight may not have looked there yet), each once.
fn mac_bundles(home: Option<&Path>) -> Vec<PathBuf> {
    let query = format!("kMDItemCFBundleIdentifier == '{OLD_APP_ID}'");
    let mut bundles: Vec<PathBuf> =
        printed("/usr/bin/mdfind", &[&query]).unwrap_or_default().lines().map(str::trim).filter(|line| !line.is_empty()).map(PathBuf::from).collect();
    let folders = std::iter::once(PathBuf::from("/Applications")).chain(home.map(|home| home.join("Applications")));
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        bundles.extend(entries.flatten().map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|ending| ending == "app")));
    }
    let mut seen: Vec<PathBuf> = Vec::new();
    bundles.retain(|bundle| {
        let real = bundle.canonicalize().unwrap_or_else(|_| bundle.clone());
        let new = !seen.contains(&real);
        seen.push(real);
        new
    });
    bundles
}

/// The text of a bundle's `Info.plist` as XML, also when it is kept in the binary form.
fn read_plist(bundle: &Path) -> Option<String> {
    let path = bundle.join("Contents/Info.plist");
    let bytes = std::fs::read(&path).ok()?;
    if bytes.starts_with(b"bplist") {
        let path = path.to_str()?;
        return printed("/usr/bin/plutil", &["-convert", "xml1", "-o", "-", path]);
    }
    String::from_utf8(bytes).ok()
}

/// The mount points `mount` printed that can't be written to, but the system's own volume (`/`): on a Mac it
/// can't be written to either, and the Applications folder only seems to lie on it.
#[must_use]
fn read_only_mounts(printed: &str) -> Vec<PathBuf> {
    printed
        .lines()
        .filter_map(|line| {
            let (_, rest) = line.split_once(" on ")?;
            let (point, options) = rest.rsplit_once(" (")?;
            (point != "/" && options.split(", ").any(|option| option.trim_end_matches(')') == "read-only")).then(|| PathBuf::from(point))
        })
        .collect()
}

/// The uninstall entries under `HKLM` and `HKCU`, in both registry views, each with whether it is for everyone
/// (and needs an administrator), and an MSI's `UpgradeCode` when it is the old one.
fn windows_entries() -> Vec<(Entry, bool)> {
    let mut old_products: Vec<String> = Vec::new();
    for key in UPGRADE_KEYS {
        let key = format!(r"{key}\{}", packed(OLD_UPGRADE_CODE));
        old_products.extend(printed("reg", &["query", &key]).map(|text| products(&text)).unwrap_or_default());
    }
    let mut found: Vec<(String, Entry, bool)> = Vec::new();
    for (hive, admin) in [("HKLM", true), ("HKCU", false)] {
        for view in ["/reg:64", "/reg:32"] {
            let key = format!(r"{hive}\{UNINSTALL_KEY}");
            for (name, mut entry) in printed("reg", &["query", &key, "/s", view]).map(|text| uninstall_entries(&text)).unwrap_or_default() {
                if old_products.iter().any(|product| product.eq_ignore_ascii_case(&name)) {
                    OLD_UPGRADE_CODE.clone_into(&mut entry.upgrade_code);
                }
                if !found.iter().any(|(seen, _, was)| seen.eq_ignore_ascii_case(&name) && *was == admin) {
                    found.push((name, entry, admin));
                }
            }
        }
    }
    found.into_iter().map(|(_, entry, admin)| (entry, admin)).collect()
}

/// The uninstall entries in what `reg query <Uninstall> /s` printed: each key's last name, with its entry.
#[must_use]
fn uninstall_entries(printed: &str) -> Vec<(String, Entry)> {
    let mut entries: Vec<(String, Entry)> = Vec::new();
    for line in printed.lines() {
        if line.starts_with("HKEY_") {
            let name = line.trim().rsplit('\\').next().unwrap_or_default().to_owned();
            entries.push((name, Entry::default()));
            continue;
        }
        let Some((_, entry)) = entries.last_mut() else { continue };
        let mut parts = line.trim().splitn(3, "    ");
        let (Some(name), Some(_kind)) = (parts.next(), parts.next()) else { continue };
        let value = parts.next().unwrap_or_default().trim().to_owned();
        match name {
            "DisplayName" => entry.display_name = value,
            "InstallLocation" => entry.install_location = value,
            "UninstallString" => entry.uninstall_string = value,
            _ => {}
        }
    }
    entries.retain(|(_, entry)| !entry.display_name.is_empty() || !entry.uninstall_string.is_empty());
    entries
}

/// The command that removes `entry`: `msiexec /x {ProductCode}` for an MSI, and the setup wizard's uninstaller
/// with `/SILENT`; `None` when the entry says nothing that can be run.
#[must_use]
fn uninstall_command(entry: &Entry) -> Option<Vec<OsString>> {
    let said = entry.uninstall_string.trim();
    if said.to_ascii_lowercase().contains("msiexec") {
        let (_, after) = said.split_once('{')?;
        let (code, _) = after.split_once('}')?;
        return Some(vec!["msiexec".into(), "/x".into(), format!("{{{code}}}").into()]);
    }
    let program = if let Some(quoted) = said.strip_prefix('"') {
        quoted.split_once('"')?.0
    } else {
        let end = said.to_ascii_lowercase().find(".exe")? + ".exe".len();
        &said[..end]
    };
    (!program.is_empty()).then(|| vec![program.into(), "/SILENT".into()])
}

/// Where an install is: its folder, or, when the entry doesn't say, its name.
fn install_place(entry: &Entry) -> PathBuf {
    let folder = entry.install_location.trim().trim_end_matches(['\\', '/']);
    PathBuf::from(if folder.is_empty() { entry.display_name.trim() } else { folder })
}

/// A GUID as Windows keeps it under `UpgradeCodes`: each of the first three parts backwards, and each byte of
/// the rest with its two halves swapped.
#[must_use]
fn packed(guid: &str) -> String {
    let hex: Vec<char> = guid.chars().filter(char::is_ascii_hexdigit).map(|digit| digit.to_ascii_uppercase()).collect();
    if hex.len() != 32 {
        return String::new();
    }
    let mut out: String = hex[0..8].iter().rev().chain(hex[8..12].iter().rev()).chain(hex[12..16].iter().rev()).collect();
    for pair in hex[16..].chunks(2) {
        out.extend([pair[1], pair[0]]);
    }
    out
}

/// The GUID, in braces, of a value name [`packed`] made; `None` for any other text.
#[must_use]
fn unpacked(packed_guid: &str) -> Option<String> {
    let text = packed_guid.trim();
    if text.len() != 32 || !text.chars().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    // Human: packing is its own undoing: each part is turned back the way it was turned.
    let plain = packed(text);
    Some(format!("{{{}-{}-{}-{}-{}}}", &plain[0..8], &plain[8..12], &plain[12..16], &plain[16..20], &plain[20..32]))
}

/// The product codes, in braces, that what `reg query <UpgradeCodes\code>` printed lists as its value names.
#[must_use]
fn products(printed: &str) -> Vec<String> {
    printed.lines().filter(|line| line.starts_with(' ')).filter_map(|line| unpacked(line.split_whitespace().next()?)).collect()
}

/// The paths of the programs that are running, one a line, as `ps` (Mac, Linux) or `PowerShell` (Windows)
/// prints them; empty when they couldn't be asked.
fn process_paths() -> String {
    if cfg!(windows) {
        printed("powershell", &["-NoProfile", "-NonInteractive", "-Command", "Get-Process | ForEach-Object { $_.Path }"])
    } else {
        printed("/bin/ps", &["-axo", "comm="])
    }
    .unwrap_or_default()
}

/// Whether a program in `listing` ([`process_paths`]) runs from `at`, the copy's bundle, folder or program.
// Human: Windows doesn't tell paths by their capitals, so neither does this there.
#[must_use]
fn runs_inside(listing: &str, at: &Path) -> bool {
    let fold = |text: &str| if cfg!(windows) { text.to_lowercase() } else { text.to_owned() };
    let at = PathBuf::from(fold(&at.to_string_lossy()));
    !at.as_os_str().is_empty() && listing.lines().map(str::trim).filter(|line| !line.is_empty()).any(|line| Path::new(&fold(line)).starts_with(&at))
}

/// Puts a Mac app into the Trash, or has the Finder delete it, and tells the Mac which app opens Quill's files.
fn throw_away(bundle: &Path) -> Result<(), String> {
    let Some(name) = bundle.file_name() else { return Err("This copy has no name to remove it by.".to_owned()) };
    let moved = crate::imagery::store::home().map(|home| home.join(".Trash")).map(|trash| {
        let to = trash_place(&trash, name, &|path| path.symlink_metadata().is_ok());
        std::fs::rename(bundle, to)
    });
    // Human: the Trash is on another volume, or the folder can't be written to: the Finder deletes it, and asks
    // for an administrator's password when one is needed.
    if !matches!(moved, Some(Ok(()))) {
        finder_delete(bundle)?;
    }
    // Human: the Mac forgets the old app, and remembers that Quill opens `.quill` and `.pen` files.
    let _ = printed(LSREGISTER, &["-u", &bundle.to_string_lossy()]);
    if let Some(own) = own_place().filter(|own| own.extension().is_some_and(|ending| ending == "app")) {
        let _ = printed(LSREGISTER, &["-f", &own.to_string_lossy()]);
    }
    Ok(())
}

/// Where `name` goes in the folder `trash`: under its own name, or with a number after it when that is taken
/// (`exists` says), as the Finder does.
#[must_use]
fn trash_place(trash: &Path, name: &OsStr, exists: &dyn Fn(&Path) -> bool) -> PathBuf {
    let first = trash.join(name);
    if !exists(&first) {
        return first;
    }
    let named = Path::new(name);
    let stem = named.file_stem().unwrap_or(name).to_string_lossy();
    let ending = named.extension().map(|ending| format!(".{}", ending.to_string_lossy())).unwrap_or_default();
    (2..=MOST_NUMBERED).map(|number| trash.join(format!("{stem} {number}{ending}"))).find(|place| !exists(place)).unwrap_or(first)
}

/// Has the Finder delete `bundle` (it goes into the Trash of its volume).
fn finder_delete(bundle: &Path) -> Result<(), String> {
    let quoted = bundle.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
    let script = format!("tell application \"Finder\" to delete POSIX file \"{quoted}\"");
    let ran = Command::new("/usr/bin/osascript").arg("-e").arg(script).stdin(Stdio::null()).output();
    let done = ran.map_err(|error| format!("The Finder couldn't be asked to remove it: {error}"))?;
    if done.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&done.stderr);
    // Human: -128 is the user cancelling the password; -1743 is Quill not being allowed to ask the Finder.
    if said.contains("-128") {
        Err(CANCELLED.to_owned())
    } else if said.contains("-1743") {
        Err("Quill may not ask the Finder to remove it. Allow it in System Settings, Privacy & Security, Automation, then choose Remove again."
            .to_owned())
    } else {
        Err(ADMIN.to_owned())
    }
}

/// Runs an uninstaller and waits for it; its exit code.
// Human: a program that has to run as an administrator can't simply be started: Windows says so (740), and it is
// started again through PowerShell, which brings up the system's own administrator prompt.
fn run_waiting(command: &[OsString]) -> std::io::Result<Option<i32>> {
    let Some((program, arguments)) = command.split_first() else { return Ok(None) };
    match Command::new(program).args(arguments).stdin(Stdio::null()).status() {
        Err(error) if error.raw_os_error() == Some(ELEVATION_REQUIRED) => {
            let quote = |text: &OsString| format!("'{}'", text.to_string_lossy().replace('\'', "''"));
            let list = arguments.iter().map(quote).collect::<Vec<_>>().join(",");
            let list = if list.is_empty() { String::new() } else { format!(" -ArgumentList {list}") };
            let script = format!("$p = Start-Process -FilePath {}{list} -Verb RunAs -Wait -PassThru; exit $p.ExitCode", quote(program));
            hidden("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &script]).status().map(|status| status.code())
        }
        ran => ran.map(|status| status.code()),
    }
}

/// What `program` prints when run with `arguments`, when it ran and said it worked.
// Agent: RUNS a program and waits for it.
fn printed(program: &str, arguments: &[&str]) -> Option<String> {
    let done = hidden(program).args(arguments).stderr(Stdio::null()).output().ok()?;
    done.status.success().then(|| String::from_utf8_lossy(&done.stdout).into_owned())
}

/// A command for `program` with no input, which on Windows opens no console window.
fn hidden(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, crate::link::CREATE_NO_WINDOW);
    command
}

#[cfg(test)]
mod tests {
    use super::super::OLD_BUNDLE;
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("quill-leftovers-{name}-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn plist(id: &str, name: &str) -> String {
        format!(
            "<?xml version=\"1.0\"?>\n<plist version=\"1.0\"><dict>\n\t<key>CFBundleName</key>\n\t<string>{name}</string>\n\t<key>CFBundleIdentifier</key>\n\t<string>{id}</string>\n</dict></plist>\n"
        )
    }

    #[test]
    fn old_bundle_by_identifier() {
        assert!(is_old_bundle(&plist(OLD_APP_ID, "Pencraft")));
        // Human: the hidden bundle in Quill's own disk image still has the old name, and the new ID.
        assert!(!is_old_bundle(&plist("dev.quill.desktop", OLD_BUNDLE)));
        assert!(!is_old_bundle("not a plist"));
    }

    #[test]
    fn own_trash_and_read_only_copies_do_not_count() {
        let home = Path::new("/Users/me");
        let own = Path::new("/Applications/Quill.app");
        let trash = [home.join(".Trash")];
        let read_only = |path: &Path| path.starts_with("/Volumes/Quill");
        let counts = |path: &Path| counts(path, own, &trash, &read_only);
        assert!(!counts(own));
        assert!(!counts(&own.join("Contents/MacOS/quill")));
        assert!(!counts(&home.join(".Trash").join(OLD_BUNDLE)));
        assert!(!counts(&Path::new("/Volumes/Data/.Trashes/501").join(OLD_BUNDLE)));
        assert!(!counts(&Path::new("/Volumes/Quill").join(OLD_BUNDLE)));
        assert!(counts(&Path::new("/Applications").join(OLD_BUNDLE)));
    }

    #[test]
    fn windows_entry_old_by_upgrade_code_or_name() {
        let msi = Entry {
            display_name: String::new(),
            install_location: String::new(),
            upgrade_code: format!("{{{OLD_UPGRADE_CODE}}}"),
            uninstall_string: "MsiExec.exe /X{0A1B2C3D-0000-1111-2222-333344445555}".to_owned(),
        };
        assert!(is_old_install(&msi));
        let named = Entry {
            display_name: "Pencraft".to_owned(),
            install_location: String::new(),
            upgrade_code: String::new(),
            uninstall_string: r#""C:\Program Files\Pencraft\unins000.exe""#.to_owned(),
        };
        assert!(is_old_install(&named));
        let in_old_folder =
            Entry { display_name: "Something".to_owned(), install_location: r"C:\Program Files\Pencraft\".to_owned(), ..Entry::default() };
        assert!(is_old_install(&in_old_folder));
        let wizard = Entry {
            display_name: "Quill".to_owned(),
            install_location: r"C:\Users\me\AppData\Local\Programs\Quill\".to_owned(),
            upgrade_code: String::new(),
            uninstall_string: r#""C:\Users\me\AppData\Local\Programs\Quill\unins000.exe""#.to_owned(),
        };
        assert!(!is_old_install(&wizard));
        // Human: Quill's own MSI keeps the UpgradeCode, so that it replaces an older one; it is not old.
        let own_msi = Entry { display_name: "Quill".to_owned(), install_location: r"C:\Program Files\Quill\".to_owned(), ..msi };
        assert!(!is_old_install(&own_msi));
    }

    #[test]
    fn alias_beside_quill_is_not_old_program() {
        let root = folder("alias");
        let (q, tools) = (root.join("Q"), root.join("tools"));
        std::fs::create_dir_all(&q).unwrap();
        std::fs::create_dir_all(&tools).unwrap();
        std::fs::write(q.join("pencraft.exe"), "x").unwrap();
        std::fs::write(q.join("quill.exe"), "x").unwrap();
        std::fs::write(tools.join("pencraft.exe"), "x").unwrap();
        std::fs::write(tools.join("pencraft"), "x").unwrap();
        std::fs::write(tools.join("other.exe"), "x").unwrap();
        assert!(!is_old_program(&q.join("pencraft.exe")));
        assert!(is_old_program(&tools.join("pencraft.exe")));
        assert!(is_old_program(&tools.join("pencraft")));
        assert!(!is_old_program(&tools.join("other.exe")));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn running_copy_is_not_removed() {
        let root = folder("running");
        let bundle = root.join(OLD_BUNDLE);
        std::fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        std::fs::write(bundle.join("Contents/MacOS/pencraft"), "x").unwrap();
        let copy = Copy { at: bundle.clone(), how: How::Bundle, running: true };
        let ran = std::cell::Cell::new(false);
        assert_eq!(
            remove_with(&copy, &|_| {
                ran.set(true);
                Ok(Some(0))
            }),
            Err("Quit the older version first.".to_owned())
        );
        assert!(bundle.join("Contents/MacOS/pencraft").is_file());
        let install = Copy { at: root.clone(), how: How::Uninstall { command: vec!["msiexec".into()], admin: false }, running: true };
        assert!(
            remove_with(&install, &|_| {
                ran.set(true);
                Ok(Some(0))
            })
            .is_err()
        );
        assert!(!ran.get());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn plain_program_is_left_to_the_user() {
        let copy = Copy { at: PathBuf::from("/usr/local/bin/pencraft"), how: How::Program, running: false };
        assert_eq!(remove_with(&copy, &|_| Ok(Some(0))), Err("Delete this file yourself, then choose Check again.".to_owned()));
    }

    #[test]
    fn admin_install_says_who_can_remove_it() {
        let command: Vec<OsString> = vec!["msiexec".into(), "/x".into(), "{0A1B2C3D-0000-1111-2222-333344445555}".into()];
        let copy =
            Copy { at: PathBuf::from(r"C:\Program Files\Pencraft"), how: How::Uninstall { command: command.clone(), admin: true }, running: false };
        for code in [1603, 5] {
            let said = remove_with(&copy, &|ran| {
                assert_eq!(ran, command.as_slice());
                Ok(Some(code))
            });
            assert!(said.as_ref().is_err_and(|said| said.contains("An administrator has to remove it")), "{said:?}");
        }
        assert_eq!(remove_with(&copy, &|_| Ok(Some(0))), Ok(()));
        let own = Copy { how: How::Uninstall { command, admin: false }, ..copy };
        assert!(remove_with(&own, &|_| Ok(Some(1603))).is_err_and(|said| !said.contains("administrator")));
    }

    #[test]
    fn uninstall_entries_are_read_from_what_reg_prints() {
        let printed = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{0A1B2C3D-0000-1111-2222-333344445555}\r\n    DisplayName    REG_SZ    Pencraft\r\n    UninstallString    REG_EXPAND_SZ    MsiExec.exe /X{0A1B2C3D-0000-1111-2222-333344445555}\r\n\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{CB9CA395-8DE1-4D17-BAC5-AFF90EBE0DC9}_is1\r\n    DisplayName    REG_SZ    Quill\r\n    InstallLocation    REG_SZ    C:\\Program Files\\Quill\\\r\n    UninstallString    REG_SZ    \"C:\\Program Files\\Quill\\unins000.exe\"\r\n";
        let entries = uninstall_entries(printed);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, "{0A1B2C3D-0000-1111-2222-333344445555}");
        assert_eq!(entries[0].1.display_name, "Pencraft");
        assert_eq!(entries[1].1.install_location, r"C:\Program Files\Quill\");
        assert_eq!(entries[1].1.uninstall_string, r#""C:\Program Files\Quill\unins000.exe""#);
        let msi: Vec<OsString> = vec!["msiexec".into(), "/x".into(), "{0A1B2C3D-0000-1111-2222-333344445555}".into()];
        assert_eq!(uninstall_command(&entries[0].1), Some(msi));
        let wizard: Vec<OsString> = vec![r"C:\Program Files\Quill\unins000.exe".into(), "/SILENT".into()];
        assert_eq!(uninstall_command(&entries[1].1), Some(wizard));
    }

    #[test]
    fn product_codes_of_the_old_upgrade_code() {
        assert_eq!(packed(OLD_UPGRADE_CODE), "D5BDC4F83CF73FD4A8D5F78551119230");
        assert_eq!(unpacked("D5BDC4F83CF73FD4A8D5F78551119230").as_deref(), Some(format!("{{{OLD_UPGRADE_CODE}}}").as_str()));
        let printed = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Classes\\Installer\\UpgradeCodes\\D5BDC4F83CF73FD4A8D5F78551119230\r\n    D3C2B1A0000011112222333344445555    REG_SZ    \r\n";
        assert_eq!(products(printed), vec!["{0A1B2C3D-0000-1111-2222-333344445555}".to_owned()]);
    }

    #[test]
    fn read_only_volumes_but_not_the_system_one() {
        let printed = "/dev/disk3s1s1 on / (apfs, sealed, local, read-only, journaled)\n/dev/disk3s5 on /System/Volumes/Data (apfs, local, journaled, nobrowse)\n/dev/disk5s1 on /Volumes/Quill 0.5.0 (hfs, local, nodev, nosuid, read-only, noowners, quarantine, mounted by me)\n";
        assert_eq!(read_only_mounts(printed), vec![PathBuf::from("/Volumes/Quill 0.5.0")]);
    }

    #[test]
    fn a_copy_runs_when_a_process_comes_from_it() {
        let listing = "/sbin/launchd\n/Applications/Pencraft.app/Contents/MacOS/pencraft\n";
        assert!(runs_inside(listing, &Path::new("/Applications").join(OLD_BUNDLE)));
        assert!(!runs_inside(listing, Path::new("/Applications/Quill.app")));
        assert_eq!(runs_inside("C:\\PROGRAM FILES\\PENCRAFT\\PENCRAFT.EXE\r\n", Path::new(r"C:\Program Files\Pencraft")), cfg!(windows));
    }

    #[test]
    fn a_bundle_goes_into_the_trash_under_a_free_name() {
        let trash = Path::new("/Users/me/.Trash");
        let taken = |path: &Path| path == trash.join(OLD_BUNDLE) || path == trash.join("Pencraft 2.app");
        assert_eq!(trash_place(trash, OsStr::new(OLD_BUNDLE), &|_| false), trash.join(OLD_BUNDLE));
        assert_eq!(trash_place(trash, OsStr::new(OLD_BUNDLE), &taken), trash.join("Pencraft 3.app"));
    }
}
