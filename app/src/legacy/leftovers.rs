//! Transition (old name): remove in the cleanup release.
//!
//! Installed copies of older versions: finding them, and removing them.

// Human: Quill doesn't continue while an older version is installed beside it (`app::gate`). An older version
// is found by what it is, not by where it is: a Mac app by its app ID, a Windows install by its uninstall
// entry, and a plain program by its file name: on PATH, and on Windows also in the old install folders and among
// the running programs (a program an AI app holds open outlives its uninstaller, and would start the older version
// again). Quill's own copies never count, nor anything in the
// Trash or the Recycle Bin, nor a copy on a volume that can't be written to (a mounted disk image, a Time
// Machine backup), since none of those starts by itself.
// Agent: `find` READS the disk and the registry and RUNS `mdfind`, `plutil`, `mount`, `ps`, `reg` and
// `powershell`; `remove` MOVES a bundle into the Trash or RUNS the Finder, `lsregister`, or an uninstaller and
// waits for it. Both BLOCK: call them on a thread of their own, and never from tests (they would find and
// remove the user's real copies). Tests use the pure functions below.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::clients::{NEW_PROGRAMS, OLD_PROGRAMS};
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
/// The uninstall entry of the setup wizard, the same for Quill and older versions: its `AppId` and `_is1`.
const WIZARD_KEY: &str = "{CB9CA395-8DE1-4D17-BAC5-AFF90EBE0DC9}_is1";
/// The folder older versions were installed in on Windows, in Program Files or wherever the user chose.
const OLD_INSTALL_FOLDER: &str = "Pencraft";
/// The first version with the new name; any version before it is an older version.
const FIRST_NEW: (u32, u32, u32) = (0, 5, 0);
/// The PowerShell script that prints the uninstall entries, as UTF-8 so that any user's name comes through
/// unchanged ([`registry_entries`] reads it). `PACKED` stands for the old `UpgradeCode`, packed.
// Human: `reg.exe` prints in the console's code page, which would garble a folder under a user name that isn't
// plain ASCII; PowerShell reads the registry itself and is told to write UTF-8.
const REGISTRY_SCRIPT: &str = r"[Console]::OutputEncoding = [Text.Encoding]::UTF8
$codes = @()
foreach ($key in 'HKLM:\SOFTWARE\Classes\Installer\UpgradeCodes\PACKED', 'HKCU:\Software\Microsoft\Installer\UpgradeCodes\PACKED') {
  if (Test-Path $key) { $codes += (Get-Item $key).Property }
}
'codes' + [char]9 + ($codes -join ',')
foreach ($hive in @(@('LocalMachine', '1'), @('CurrentUser', '0'))) {
  foreach ($view in 'Registry64', 'Registry32') {
    $root = [Microsoft.Win32.RegistryKey]::OpenBaseKey($hive[0], $view).OpenSubKey('SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall')
    if ($root) {
      foreach ($name in $root.GetSubKeyNames()) {
        try {
          $entry = $root.OpenSubKey($name)
          if ($entry) {
            $fields = @($hive[1], $name) + ('DisplayName', 'DisplayVersion', 'InstallLocation', 'UninstallString' | ForEach-Object { ([string]$entry.GetValue($_)) -replace '[\t\r\n]', ' ' })
            $fields -join [char]9
          }
        } catch { }
      }
    }
  }
}
exit 0";
/// What PowerShell is told first, so that what it prints is UTF-8.
const UTF8_OUTPUT: &str = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; ";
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
    /// The entry's key under `Uninstall`: an MSI's product code, or the setup wizard's [`WIZARD_KEY`].
    pub key: String,
    /// The name the entry is shown with (`DisplayName`).
    pub display_name: String,
    /// The version it installed (`DisplayVersion`); empty when the entry doesn't say.
    pub display_version: String,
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

/// Whether a Windows uninstall entry is an older version's.
///
/// Quill's own installers use the same entry as older versions did (the setup wizard's `AppId`) or the same
/// `UpgradeCode` (the MSI), so for those the version decides: one before 0.5.0 is old, whatever it is named.
/// Without a version, the old name decides: the entry's name, or the name of its folder. Any other program is
/// old only when it is named exactly as older versions were ("Pencraft", or that and a version).
#[must_use]
pub fn is_old_install(entry: &Entry) -> bool {
    let named_old = |text: &str| {
        let text = text.trim();
        text.eq_ignore_ascii_case(OLD_ENDING)
            || text.get(..OLD_ENDING.len()).is_some_and(|start| start.eq_ignore_ascii_case(OLD_ENDING))
                && text.get(OLD_ENDING.len()..).and_then(|rest| rest.strip_prefix(' ')).and_then(version).is_some()
    };
    let ours = entry.key.eq_ignore_ascii_case(WIZARD_KEY) || entry.upgrade_code.trim_matches(['{', '}']).eq_ignore_ascii_case(OLD_UPGRADE_CODE);
    if !ours {
        return named_old(&entry.display_name);
    }
    if let Some(installed) = version(&entry.display_version) {
        return installed < FIRST_NEW;
    }
    let folder = entry.install_location.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or_default();
    named_old(&entry.display_name) || folder.eq_ignore_ascii_case(OLD_INSTALL_FOLDER)
}

/// The first three numbers of a version ("0.4.2", "0.4.2.0"); `None` for anything else.
#[must_use]
fn version(text: &str) -> Option<(u32, u32, u32)> {
    let mut numbers = text.trim().split('.').map(str::parse::<u32>);
    let (Some(Ok(major)), Some(Ok(minor))) = (numbers.next(), numbers.next()) else { return None };
    let patch = match numbers.next() {
        Some(Ok(patch)) => patch,
        Some(Err(_)) => return None,
        None => 0,
    };
    Some((major, minor, patch))
}

/// Whether the folder an install entry names (`location`) holds Quill's own program or bundle (`own`).
// Human: Windows doesn't tell paths by their capitals, so neither does this.
#[must_use]
fn holds(location: &str, own: &Path) -> bool {
    let folder = plain(location.trim().trim_end_matches(['\\', '/'])).to_lowercase();
    !folder.is_empty() && Path::new(&plain(&own.to_string_lossy()).to_lowercase()).starts_with(&folder)
}

/// A Windows path without the extended-length prefix that `canonicalize` gives it (`\\?\C:\…` becomes `C:\…`,
/// `\\?\UNC\server\…` becomes `\\server\…`), so that it compares with what the registry and the process list say.
#[must_use]
fn plain(path: &str) -> String {
    if let Some(share) = path.strip_prefix(r"\\?\UNC\") { format!(r"\\{share}") } else { path.strip_prefix(r"\\?\").unwrap_or(path).to_owned() }
}

/// [`plain`], for a path.
fn plain_path(path: PathBuf) -> PathBuf {
    match path.to_str() {
        Some(text) if text.starts_with(r"\\?\") => PathBuf::from(plain(text)),
        _ => path,
    }
}

/// Whether the file at `path` is the program of an older version: it has the old program's name, and no Quill
/// program lies beside it (the setup wizard and the MSI put the old name beside Quill's own program, as an alias).
#[must_use]
pub fn is_old_program(path: &Path) -> bool {
    let Some(name) = path.file_name() else { return false };
    let old = OLD_PROGRAMS.iter().any(|program| name.eq_ignore_ascii_case(program));
    old && !NEW_PROGRAMS.iter().any(|own| path.with_file_name(own).is_file())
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
    let processes = process_paths();
    let mut found: Vec<(PathBuf, How)> = Vec::new();
    // Human: the programs of older versions on PATH; one in an install's folder is removed with that install.
    // On Windows also the program left in an old install folder, and one that runs, when its install is gone.
    let mut candidates: Vec<PathBuf> =
        crate::settings::program_folders().iter().flat_map(|folder| OLD_PROGRAMS.map(|name| folder.join(name))).collect();
    if cfg!(windows) {
        candidates.extend(left_places(&|name| std::env::var_os(name)));
        candidates.extend(running_old_programs(&processes, &is_old_program));
    }
    let mut programs: Vec<PathBuf> = Vec::new();
    for path in candidates {
        let real = path.canonicalize().map_or_else(|_| path.clone(), plain_path);
        let known = programs.iter().any(|program| same_place(program, &path));
        if !known && path.is_file() && is_old_program(&path) && counts(&real, &own, &trash, &read_only) {
            programs.push(path);
        }
    }
    if cfg!(target_os = "macos") {
        for bundle in mac_bundles(home.as_deref()) {
            if counts(&bundle, &own, &trash, &read_only) && read_plist(&bundle).is_some_and(|plist| is_old_bundle(&plist)) {
                found.push((bundle, How::Bundle));
            }
        }
    }
    if cfg!(windows) {
        let program_files = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles")).map(PathBuf::from);
        let script = REGISTRY_SCRIPT.replace("PACKED", &packed(OLD_UPGRADE_CODE));
        let printed = printed("powershell", &["-NoProfile", "-NonInteractive", "-Command", &script]).unwrap_or_default();
        for (entry, admin) in registry_entries(&printed) {
            if is_old_install(&entry)
                && !holds(&entry.install_location, &own)
                && let Some(command) = uninstall_command(&entry)
            {
                let at = install_place(&entry, &programs, program_files.as_deref(), &|path| path.is_dir());
                found.push((at, How::Uninstall { command, admin }));
            }
        }
    }
    for path in programs {
        let real = path.canonicalize().map_or_else(|_| path.clone(), plain_path);
        let inside = |at: &PathBuf| holds(&at.to_string_lossy(), &path) || holds(&at.to_string_lossy(), &real);
        if !found.iter().any(|(at, _)| inside(at)) {
            found.push((path, How::Program));
        }
    }
    let mut copies: Vec<Copy> = Vec::new();
    for (at, how) in found {
        if !copies.iter().any(|copy| copy.at == at) {
            copies.push(Copy { running: runs_inside(&processes, &at), at, how });
        }
    }
    copies
}

/// Whether a program of an older version runs now, other than this one.
// Agent: RUNS `ps` or `powershell` and waits for it (on Windows up to a second or so).
#[must_use]
pub fn old_version_runs() -> bool {
    let own = std::env::current_exe().ok();
    running_old_programs(&process_paths(), &is_old_program).iter().any(|program| own.as_ref() != Some(program))
}

/// The places on Windows where an older version's program may be left once its install is gone: the old install
/// folder in Program Files (in either of its views) and in the user's own programs, as the variables (`var`)
/// name them.
#[must_use]
fn left_places(var: &dyn Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let mut places: Vec<PathBuf> = Vec::new();
    for (variable, below) in [("ProgramFiles", None), ("ProgramW6432", None), ("LOCALAPPDATA", Some("Programs"))] {
        let Some(root) = var(variable).filter(|root| !root.is_empty()) else { continue };
        let folder = below.map_or_else(|| PathBuf::from(&root), |below| Path::new(&root).join(below));
        let program = folder.join(OLD_INSTALL_FOLDER).join(OLD_PROGRAMS[1]);
        if !places.iter().any(|place| same_place(place, &program)) {
            places.push(program);
        }
    }
    places
}

/// The running programs in `listing` ([`process_paths`]) that are an older version's, each once: they have the
/// old program's name and no Quill program beside them (`is_old` says, as [`is_old_program`] does).
#[must_use]
fn running_old_programs(listing: &str, is_old: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for line in listing.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let path = PathBuf::from(line);
        let named_old = path.file_name().is_some_and(|name| OLD_PROGRAMS.iter().any(|old| name.eq_ignore_ascii_case(old)));
        if named_old && is_old(&path) && !found.iter().any(|known| same_place(known, &path)) {
            found.push(path);
        }
    }
    found
}

/// Whether `a` and `b` are the same place; on Windows, whatever their capitals.
fn same_place(a: &Path, b: &Path) -> bool {
    if cfg!(windows) { a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase() } else { a == b }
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
    let program = program.canonicalize().map_or(program, plain_path);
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

/// The uninstall entries in what [`REGISTRY_SCRIPT`] printed, each with whether it is for everyone (and needs an
/// administrator), and the old `UpgradeCode` on an MSI's entry that has it. An entry seen in both registry
/// views is taken once.
#[must_use]
fn registry_entries(printed: &str) -> Vec<(Entry, bool)> {
    let mut old_products: Vec<String> = Vec::new();
    let mut found: Vec<(Entry, bool)> = Vec::new();
    // Human: a byte order mark before the first line would hide the line of the product codes.
    for line in printed.trim_start_matches('\u{feff}').lines() {
        let fields: Vec<&str> = line.trim_end_matches('\r').split('\t').collect();
        match fields.as_slice() {
            ["codes", codes] => old_products.extend(codes.split(',').filter_map(unpacked)),
            [hive, key, name, version, location, uninstall] => {
                let admin = *hive == "1";
                let mut entry = Entry {
                    key: (*key).to_owned(),
                    display_name: name.trim().to_owned(),
                    display_version: version.trim().to_owned(),
                    install_location: location.trim().to_owned(),
                    upgrade_code: String::new(),
                    uninstall_string: uninstall.trim().to_owned(),
                };
                if old_products.iter().any(|product| product.eq_ignore_ascii_case(key)) {
                    OLD_UPGRADE_CODE.clone_into(&mut entry.upgrade_code);
                }
                let seen = found.iter().any(|(was, for_all)| was.key.eq_ignore_ascii_case(key) && *for_all == admin);
                if !seen && (!entry.display_name.is_empty() || !entry.uninstall_string.is_empty()) {
                    found.push((entry, admin));
                }
            }
            _ => {}
        }
    }
    found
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

/// Where an install is: the folder its entry names. The MSI of older versions names none: then its own folder in
/// Program Files (`program_files`) when that is there (`is_folder` says), or else the folder of an older
/// version's program found on PATH (`programs`) when that folder has the old install folder's name; the
/// entry's name only when none of those is known.
// Human: a stray copy of the old program somewhere else on PATH (`C:\tools`) is not the MSI's folder.
#[must_use]
fn install_place(entry: &Entry, programs: &[PathBuf], program_files: Option<&Path>, is_folder: &dyn Fn(&Path) -> bool) -> PathBuf {
    let folder = entry.install_location.trim().trim_end_matches(['\\', '/']);
    if !folder.is_empty() {
        return PathBuf::from(folder);
    }
    let own_folder = program_files.map(|folder| folder.join(OLD_INSTALL_FOLDER)).filter(|folder| is_folder(folder));
    let named = |folder: &&Path| folder.file_name().is_some_and(|name| name.eq_ignore_ascii_case(OLD_INSTALL_FOLDER));
    own_folder
        .or_else(|| programs.iter().filter_map(|program| program.parent()).find(named).map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from(entry.display_name.trim()))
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

/// The paths of the programs that are running, one a line, as `ps` (Mac, Linux) or `PowerShell` (Windows)
/// prints them; empty when they couldn't be asked.
fn process_paths() -> String {
    if cfg!(windows) {
        printed("powershell", &["-NoProfile", "-NonInteractive", "-Command", &format!("{UTF8_OUTPUT}Get-Process | ForEach-Object {{ $_.Path }}")])
    } else {
        printed("/bin/ps", &["-axo", "comm="])
    }
    .unwrap_or_default()
}

/// Whether a program in `listing` ([`process_paths`]) runs from `at`, the copy's bundle, folder or program.
// Human: Windows doesn't tell paths by their capitals, so neither does this there.
#[must_use]
fn runs_inside(listing: &str, at: &Path) -> bool {
    let fold = |text: &str| if cfg!(windows) { plain(text).to_lowercase() } else { text.to_owned() };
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
        // Human: the MSI of older versions, as Windows lists it: named Quill, with no folder, the old UpgradeCode.
        let msi = Entry {
            key: "{0A1B2C3D-0000-1111-2222-333344445555}".to_owned(),
            display_name: "Quill".to_owned(),
            display_version: "0.4.2".to_owned(),
            install_location: String::new(),
            upgrade_code: OLD_UPGRADE_CODE.to_owned(),
            uninstall_string: "MsiExec.exe /X{0A1B2C3D-0000-1111-2222-333344445555}".to_owned(),
        };
        assert!(is_old_install(&msi));
        // Human: Quill's own MSI keeps the UpgradeCode, so that it replaces an older one; it is not old.
        assert!(!is_old_install(&Entry { display_version: "0.5.0".to_owned(), ..msi.clone() }));
        assert!(!is_old_install(&Entry { display_version: "0.6.1.0".to_owned(), ..msi.clone() }));
        let named = Entry {
            key: "Something else".to_owned(),
            display_name: "Pencraft".to_owned(),
            uninstall_string: r#""C:\Program Files\Pencraft\unins000.exe""#.to_owned(),
            ..Entry::default()
        };
        assert!(is_old_install(&named));
        assert!(is_old_install(&Entry { display_name: "Pencraft 0.4.2".to_owned(), ..named.clone() }));
        let wizard = Entry {
            key: WIZARD_KEY.to_owned(),
            display_name: "Quill".to_owned(),
            display_version: "0.5.0".to_owned(),
            install_location: r"C:\Users\me\AppData\Local\Programs\Quill\".to_owned(),
            upgrade_code: String::new(),
            uninstall_string: r#""C:\Users\me\AppData\Local\Programs\Quill\unins000.exe""#.to_owned(),
        };
        assert!(!is_old_install(&wizard));
        // Human: the wizard's entry of an older version, and one that says no version but has the old folder.
        assert!(is_old_install(&Entry { display_version: "0.4.2".to_owned(), ..wizard.clone() }));
        let unversioned = Entry { display_version: String::new(), install_location: r"C:\Program Files\Pencraft\".to_owned(), ..wizard.clone() };
        assert!(is_old_install(&unversioned));
    }

    #[test]
    fn a_program_that_only_contains_the_old_name_is_not_old() {
        let other = Entry {
            key: "PencraftTools".to_owned(),
            display_name: "Pencraft Tools".to_owned(),
            install_location: r"C:\Program Files\Pencraft\".to_owned(),
            uninstall_string: r#""C:\Program Files\Pencraft Tools\uninstall.exe""#.to_owned(),
            ..Entry::default()
        };
        assert!(!is_old_install(&other));
        assert!(!is_old_install(&Entry { display_name: "MyPencraftHelper".to_owned(), ..other }));
    }

    #[test]
    fn quills_own_wizard_entry_in_an_old_named_folder_is_not_old() {
        let location = r"D:\Apps\pencraft-tools\";
        let own = Entry {
            key: WIZARD_KEY.to_owned(),
            display_name: "Quill".to_owned(),
            display_version: "0.5.0".to_owned(),
            install_location: location.to_owned(),
            upgrade_code: String::new(),
            uninstall_string: r#""D:\Apps\pencraft-tools\unins000.exe""#.to_owned(),
        };
        assert!(!is_old_install(&own));
        // Human: whatever an entry says, one whose folder holds the running Quill is never removed.
        assert_eq!(holds(location, Path::new(r"D:\APPS\Pencraft-Tools\quill.exe")), cfg!(windows));
        assert!(holds("/opt/pencraft-tools/", Path::new("/opt/pencraft-tools/quill")));
        assert!(!holds("/opt/pencraft-tools/", Path::new("/opt/quill/quill")));
        assert!(!holds("", Path::new("/opt/quill/quill")));
        // Human: Quill's own program as `canonicalize` gives it on Windows, with the extended-length prefix.
        assert_eq!(holds(location, Path::new(r"\\?\D:\Apps\pencraft-tools\quill.exe")), cfg!(windows));
        assert_eq!(plain(r"\\?\D:\Apps\quill.exe"), r"D:\Apps\quill.exe");
        assert_eq!(plain(r"\\?\UNC\server\share\quill.exe"), r"\\server\share\quill.exe");
        assert_eq!(plain("/opt/quill/quill"), "/opt/quill/quill");
        assert_eq!(plain_path(PathBuf::from(r"\\?\C:\Q\quill.exe")), PathBuf::from(r"C:\Q\quill.exe"));
    }

    #[test]
    fn the_old_msi_is_given_its_real_folder() {
        let msi = Entry { display_name: "Quill".to_owned(), ..Entry::default() };
        let on_path = [PathBuf::from("/pf/Pencraft/pencraft.exe")];
        let program_files = Path::new("/pf");
        let there = |folder: &Path| folder == Path::new("/pf/Pencraft");
        assert_eq!(install_place(&msi, &on_path, Some(program_files), &|_| false), PathBuf::from("/pf/Pencraft"));
        assert_eq!(install_place(&msi, &[], Some(program_files), &there), PathBuf::from("/pf/Pencraft"));
        assert_eq!(install_place(&msi, &[], Some(program_files), &|_| false), PathBuf::from("Quill"));
        // Human: a stray old program elsewhere on PATH is never the MSI's folder, also when it comes first.
        let stray = [PathBuf::from("/tools/pencraft.exe"), PathBuf::from("/other/Pencraft/pencraft.exe")];
        assert_eq!(install_place(&msi, &stray, Some(program_files), &there), PathBuf::from("/pf/Pencraft"));
        assert_eq!(install_place(&msi, &stray, Some(program_files), &|_| false), PathBuf::from("/other/Pencraft"));
        assert_eq!(install_place(&msi, &stray[..1], Some(program_files), &|_| false), PathBuf::from("Quill"));
        let named = Entry { install_location: "/somewhere/Pencraft/".to_owned(), ..msi };
        assert_eq!(install_place(&named, &on_path, Some(program_files), &|_| true), PathBuf::from("/somewhere/Pencraft"));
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
    fn uninstall_entries_are_read_from_what_powershell_prints() {
        let printed = "codes\tD3C2B1A0000011112222333344445555\r\n\
            1\t{0A1B2C3D-0000-1111-2222-333344445555}\tQuill\t0.4.2\t\tMsiExec.exe /X{0A1B2C3D-0000-1111-2222-333344445555}\r\n\
            0\t{CB9CA395-8DE1-4D17-BAC5-AFF90EBE0DC9}_is1\tQuill\t0.5.0\tC:\\Users\\Jörg\\AppData\\Local\\Programs\\Quill\\\t\"C:\\Users\\Jörg\\AppData\\Local\\Programs\\Quill\\unins000.exe\"\r\n\
            1\t{0A1B2C3D-0000-1111-2222-333344445555}\tQuill\t0.4.2\t\tMsiExec.exe /X{0A1B2C3D-0000-1111-2222-333344445555}\r\n\
            1\tEmpty\t\t\t\t\r\n";
        let entries = registry_entries(printed);
        assert_eq!(entries.len(), 2);
        // Human: a byte order mark before the output changes nothing.
        assert_eq!(registry_entries(&format!("\u{feff}{printed}")), entries);
        let (msi, for_all) = &entries[0];
        assert!(*for_all);
        assert_eq!((msi.upgrade_code.as_str(), msi.display_version.as_str()), (OLD_UPGRADE_CODE, "0.4.2"));
        assert!(is_old_install(msi));
        let (wizard, for_all) = &entries[1];
        assert!(!*for_all && wizard.upgrade_code.is_empty());
        assert_eq!(wizard.install_location, r"C:\Users\Jörg\AppData\Local\Programs\Quill\");
        assert!(!is_old_install(wizard));
        let msi_command: Vec<OsString> = vec!["msiexec".into(), "/x".into(), "{0A1B2C3D-0000-1111-2222-333344445555}".into()];
        assert_eq!(uninstall_command(msi), Some(msi_command));
        let wizard_command: Vec<OsString> = vec![r"C:\Users\Jörg\AppData\Local\Programs\Quill\unins000.exe".into(), "/SILENT".into()];
        assert_eq!(uninstall_command(wizard), Some(wizard_command));
    }

    #[test]
    fn product_codes_of_the_old_upgrade_code() {
        assert_eq!(packed(OLD_UPGRADE_CODE), "D5BDC4F83CF73FD4A8D5F78551119230");
        assert_eq!(unpacked("D5BDC4F83CF73FD4A8D5F78551119230").as_deref(), Some(format!("{{{OLD_UPGRADE_CODE}}}").as_str()));
        assert_eq!(unpacked("not packed"), None);
        assert!(REGISTRY_SCRIPT.contains("PACKED") && REGISTRY_SCRIPT.contains("catch") && REGISTRY_SCRIPT.trim_end().ends_with("exit 0"));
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
    fn the_old_install_folders_are_looked_in() {
        let set = |name: &str| match name {
            // Human: a 64-bit Quill sees the same folder under both names.
            "ProgramFiles" | "ProgramW6432" => Some(OsString::from("/pf")),
            "LOCALAPPDATA" => Some(OsString::from("/me/local")),
            _ => None,
        };
        assert_eq!(left_places(&set), [PathBuf::from("/pf/Pencraft/pencraft.exe"), PathBuf::from("/me/local/Programs/Pencraft/pencraft.exe")]);
        let only_32 = |name: &str| (name == "ProgramFiles").then(|| OsString::from("/pf86"));
        assert_eq!(left_places(&only_32), [PathBuf::from("/pf86/Pencraft/pencraft.exe")]);
        assert_eq!(left_places(&|_| Some(OsString::new())), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_running_old_program_is_found_but_not_the_alias() {
        // Human: an AI app holds the old program open, so it outlived its uninstaller; Quill's alias runs too.
        let listing =
            "/sbin/launchd\n\n/pf/Pencraft/pencraft.exe\n/pf/Quill/pencraft.exe\n/pf/Pencraft/pencraft.exe\n/pf/Quill/quill.exe\n/bin/pencrafty\n";
        let old = |path: &Path| !path.starts_with("/pf/Quill");
        assert_eq!(running_old_programs(listing, &old), [PathBuf::from("/pf/Pencraft/pencraft.exe")]);
        assert_eq!(running_old_programs("/pf/Quill/pencraft.exe\n/pf/Quill/quill.exe\n", &old), Vec::<PathBuf>::new());
        // Human: with the program found, the copy it is runs, and is not removed while it does.
        let copy = Copy {
            at: PathBuf::from("/pf/Pencraft/pencraft.exe"),
            how: How::Program,
            running: runs_inside(listing, Path::new("/pf/Pencraft/pencraft.exe")),
        };
        assert!(copy.running);
        assert_eq!(remove_with(&copy, &|_| Ok(Some(0))), Err("Quit the older version first.".to_owned()));
    }

    #[test]
    fn a_bundle_goes_into_the_trash_under_a_free_name() {
        let trash = Path::new("/Users/me/.Trash");
        let taken = |path: &Path| path == trash.join(OLD_BUNDLE) || path == trash.join("Pencraft 2.app");
        assert_eq!(trash_place(trash, OsStr::new(OLD_BUNDLE), &|_| false), trash.join(OLD_BUNDLE));
        assert_eq!(trash_place(trash, OsStr::new(OLD_BUNDLE), &taken), trash.join("Pencraft 3.app"));
    }
}
