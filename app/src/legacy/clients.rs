//! Transition (old name): remove in the cleanup release.
//!
//! AI apps that were set up to reach Quill under its old name: finding them, and setting them up under the
//! new one.
// Human: older versions told users to add Quill's tool server to their AI apps under the old name, running the
// old program. An entry that runs the old program by its name keeps working for a while (the old program is there
// as an alias, and Grok's chat approves both names), and is offered an update: the entry is renamed, and its
// command becomes this program when it ran the old one. An entry that ran the old program by its full path is
// broken once the older version is gone, so the first start updates it by itself (`settle`). A command of the
// user's own is kept. A settings file is copied beside itself first; one that is broken, or already has an entry
// under the new name, is left exactly as it is.
// Agent: READS settings files under the home folder given and RUNS the programs given (`mcp get`, and on
// `update` `mcp remove` and `mcp add`); WRITES a settings file and its copy on `update` only. BLOCKS: call it off
// the main thread, and never from tests with the real home folder or a real AI program.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use toml_edit::{DocumentMut, Item};

use super::OLD_BUNDLE;

/// The name Quill's tool server had in the AI apps' settings in older versions.
pub const OLD_SERVER: &str = "pencraft";
/// The program of older versions, by its file names.
pub const OLD_PROGRAMS: [&str; 2] = ["pencraft", "pencraft.exe"];
/// Quill's own program, by its file names.
pub const NEW_PROGRAMS: [&str; 2] = ["quill", "quill.exe"];
/// The name Quill's tool server has now.
const NEW_SERVER: &str = "quill";
/// What the copy of a settings file is called: the file's own name with this after it.
const BACKUP_ENDING: &str = ".before-quill";
/// How much of what a program wrote to its error output a sentence says.
const MOST_SAID: usize = 300;

/// An AI app Quill knows how to set up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App {
    /// Anthropic's Claude Code, set up through its program.
    ClaudeCode,
    /// xAI's Grok, set up through its program.
    Grok,
    /// `OpenAI`'s Codex, set up in `~/.codex/config.toml`.
    Codex,
    /// The Claude app, set up in its `claude_desktop_config.json`.
    ClaudeDesktop,
    /// Cursor, set up in `~/.cursor/mcp.json`.
    Cursor,
}

impl App {
    /// What the app is called in a sentence.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            App::ClaudeCode => "Claude Code",
            App::Grok => "Grok",
            App::Codex => "Codex",
            App::ClaudeDesktop => "Claude Desktop",
            App::Cursor => "Cursor",
        }
    }
}

/// Where an AI app keeps its MCP servers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Where {
    /// In this settings file.
    File(PathBuf),
    /// Behind this program's `mcp` commands.
    Program(PathBuf),
}

/// An AI app that still reaches Quill under the old name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Old {
    /// Which app it is.
    pub app: App,
    /// Where its entry is.
    pub at: Where,
    /// What its entry runs, when that could be read.
    pub command: Option<String>,
}

/// The AI apps under the home folder `home`, and those of the programs `programs`, that still have an entry
/// under the old name.
// Human: a settings file that can't be read as JSON or TOML is listed when its text names the old server, so
// its row can say why it isn't updated.
#[must_use]
pub fn find(home: &Path, programs: &[(App, PathBuf)]) -> Vec<Old> {
    let files = [App::Codex, App::ClaudeDesktop, App::Cursor].into_iter().filter_map(|app| {
        let path = config_file(app, home)?;
        let text = std::fs::read_to_string(&path).ok()?;
        let command = match Parsed::of(app, &text) {
            Ok(parsed) if parsed.has(OLD_SERVER) => parsed.command(),
            Err(_) if text.contains(OLD_SERVER) => None,
            Ok(_) | Err(_) => return None,
        };
        Some(Old { app, at: Where::File(path), command })
    });
    let programs = programs.iter().filter_map(|(app, program)| {
        let said = said(run(program, &mcp("get", None, OLD_SERVER, &[])))?;
        Some(Old { app: *app, at: Where::Program(program.clone()), command: field(&said, "Command") })
    });
    files.chain(programs).collect()
}

/// What the first start did with the AI apps that still reach Quill under the old name.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Settled {
    /// The apps whose entry ran an older version's program that is gone, and which were updated.
    pub updated: Vec<App>,
    /// The apps left for the user to update in Settings → MCP.
    pub left: Vec<Old>,
}

/// Whether `old`'s entry runs an older version's program by a full path that is gone (`exists` says), so that it
/// can't work any more and nothing is lost by updating it.
#[must_use]
pub fn stranded(old: &Old, exists: &dyn Fn(&Path) -> bool) -> bool {
    old.command.as_deref().is_some_and(|command| {
        let program = Path::new(command.trim());
        program.is_absolute() && runs_old_program(command) && !exists(program)
    })
}

/// Finds the AI apps under `home` and of `programs` that still reach Quill under the old name (as [`find`]), and
/// updates those that are [`stranded`] to Quill's program at `exe`; the others are left for the user.
// Agent: READS and WRITES the AI apps' settings and RUNS their programs, as `find` and `update` do; BLOCKS.
#[must_use]
pub fn settle(home: &Path, programs: &[(App, PathBuf)], exe: &Path, exists: &dyn Fn(&Path) -> bool) -> Settled {
    let mut settled = Settled::default();
    for old in find(home, programs) {
        if !stranded(&old, exists) {
            settled.left.push(old);
            continue;
        }
        match update(&old, exe) {
            Ok(()) => settled.updated.push(old.app),
            Err(why) => {
                log::warn!("{} couldn't be updated at the start: {why}", old.app.name());
                settled.left.push(old);
            }
        }
    }
    settled
}

/// What the user is told of what the first start did with the AI apps (`settled`); `None` when it found none.
#[must_use]
pub fn told(settled: &Settled) -> Option<String> {
    let mut said = Vec::new();
    if let Some((last, before)) = settled.updated.split_last() {
        let names: Vec<&str> = before.iter().map(|app| app.name()).collect();
        said.push(if names.is_empty() {
            format!("{} now reaches Quill under its new name: the program its setup ran is gone, so Quill updated it.", last.name())
        } else {
            format!(
                "{} and {} now reach Quill under its new name: the programs their setups ran are gone, so Quill updated them.",
                names.join(", "),
                last.name()
            )
        });
    }
    if !settled.left.is_empty() {
        said.push("Some AI apps still reach Quill under its old name. Update them in Settings → MCP.".to_owned());
    }
    (!said.is_empty()).then(|| said.join(" "))
}

/// Sets `old` up under the new name, with Quill's program at `exe`.
///
/// # Errors
/// A sentence saying why it wasn't. A settings file is then as it was, and a program has its old entry back
/// (the sentence says when that couldn't be done).
pub fn update(old: &Old, exe: &Path) -> Result<(), String> {
    let exe = exe.to_str().ok_or_else(|| "Quill's own path can't be written into another app's settings.".to_owned())?;
    match &old.at {
        Where::File(path) => update_file(old.app, path, exe),
        Where::Program(program) => update_program(old.app, program, exe),
    }
}

/// Renames the entry in `app`'s settings file at `path`, after copying the file beside itself.
// Agent: WRITES `<path>.before-quill` and then `path` (through a link, the file it leads to), each atomically.
fn update_file(app: App, path: &Path, exe: &str) -> Result<(), String> {
    let name = app.name();
    let text = std::fs::read_to_string(path).map_err(|error| format!("{name}'s settings file can't be read ({error}), so it was left as it is."))?;
    let mut parsed = Parsed::of(app, &text).map_err(|why| format!("{name}'s settings file {why}, so it was left as it is."))?;
    if parsed.has(NEW_SERVER) {
        return Err(format!("{name}'s settings file has an entry called {NEW_SERVER} already, so it was left as it is."));
    }
    if !parsed.has(OLD_SERVER) {
        return Err(format!("{name}'s settings file has no entry under the old name any more."));
    }
    parsed.rename(exe);
    let mut renamed = parsed.text();
    if text.ends_with('\n') && !renamed.ends_with('\n') {
        renamed.push('\n');
    }
    craft_atomic::WriteOptions::default()
        .with_new_file_permissions(craft_atomic::NewFilePermissions::Private)
        .atomic_write(&backup(path), text.as_bytes())
        .map_err(|error| format!("{name}'s settings file couldn't be copied first ({error}), so it was left as it is."))?;
    // Human: a settings file that is a link (to a folder of dotfiles, say) stays one; the file it leads to is
    // written.
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    craft_atomic::atomic_write(&target, renamed.as_bytes())
        .map_err(|error| format!("{name}'s settings file couldn't be written ({error}); it is as it was."))
}

/// Takes the program's entry out under the old name and adds Quill under the new one; puts the old entry back
/// when the new one isn't taken.
// Human: Claude Code keeps an entry for the user, a project or one folder; the new entry goes where the old one
// was, as its `mcp get` says.
// Agent: RUNS the program up to five times; BLOCKS until each run ends.
fn update_program(app: App, program: &Path, exe: &str) -> Result<(), String> {
    let name = app.name();
    if said(run(program, &mcp("get", None, NEW_SERVER, &[]))).is_some() {
        return Err(format!("{name} has an entry called {NEW_SERVER} already, so it was left as it is."));
    }
    let said = said(run(program, &mcp("get", None, OLD_SERVER, &[]))).ok_or_else(|| format!("{name} has no entry under the old name any more."))?;
    let command =
        field(&said, "Command").ok_or_else(|| format!("{name} didn't say what its entry under the old name runs, so it was left as it is."))?;
    let scope = scope(&said);
    ended(run(program, &mcp("remove", scope, OLD_SERVER, &[])))
        .map_err(|why| format!("{name} couldn't take out its entry under the old name: {why}"))?;
    let Err(why) = ended(run(program, &mcp("add", scope, NEW_SERVER, &["--", exe, "mcp"]))) else { return Ok(()) };
    match ended(run(program, &mcp("add", scope, OLD_SERVER, &["--", &command, "mcp"]))) {
        Ok(()) => Err(format!("{name} didn't take the new entry ({why}); the old one was put back.")),
        Err(also) => Err(format!(
            "{name} didn't take the new entry ({why}), and the old one couldn't be put back ({also}). Add Quill to it again with the lines on this page."
        )),
    }
}

/// The arguments of the program's `mcp <verb>` for the entry `name`, in `scope` when one is known, with `then`
/// after them.
fn mcp(verb: &str, scope: Option<&str>, name: &str, then: &[&str]) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["mcp".into(), verb.into()];
    if let Some(scope) = scope {
        args.extend(["-s".into(), scope.into()]);
    }
    args.push(name.into());
    args.extend(then.iter().map(OsString::from));
    args
}

/// Runs `program` with `args`, without input and without a window of its own, and waits for it.
fn run(program: &Path, args: &[OsString]) -> std::io::Result<Output> {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(crate::link::CREATE_NO_WINDOW);
    }
    command.output()
}

/// What a run that went well wrote; `None` for one that didn't.
fn said(ran: std::io::Result<Output>) -> Option<String> {
    ran.ok().filter(|output| output.status.success()).map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Whether a run went well; if not, why, as the program said it.
fn ended(ran: std::io::Result<Output>) -> Result<(), String> {
    match ran {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => {
            let said = String::from_utf8_lossy(&output.stderr);
            let said = said.trim();
            Err(if said.is_empty() { "it ended with an error".to_owned() } else { said.chars().take(MOST_SAID).collect() })
        }
        Err(error) => Err(format!("it couldn't be run: {error}")),
    }
}

/// The value of the line `<name>: <value>` in what a program's `mcp get` said.
fn field(said: &str, name: &str) -> Option<String> {
    said.lines()
        .find_map(|line| line.trim().strip_prefix(name)?.strip_prefix(':'))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// The scope an entry is kept in, as `mcp get` says it (Claude Code: "User config (…)"), by the name `mcp add`
/// takes it under.
fn scope(said: &str) -> Option<&'static str> {
    let scope = field(said, "Scope")?.to_lowercase();
    ["local", "project", "user"].into_iter().find(|known| scope.starts_with(known))
}

/// Whether `command` runs the program of an older version: by its file name, or from inside its Mac app.
fn runs_old_program(command: &str) -> bool {
    let parts: Vec<&str> = command.trim().split(['/', '\\']).collect();
    parts.last().is_some_and(|file| OLD_PROGRAMS.iter().any(|old| file.eq_ignore_ascii_case(old))) || parts.contains(&OLD_BUNDLE)
}

/// Where the copy of the settings file at `path` is kept.
fn backup(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(BACKUP_ENDING);
    PathBuf::from(name)
}

/// A settings file, read.
enum Parsed {
    /// JSON, with the servers under `mcpServers`.
    Json(Value),
    /// Codex's TOML, with the servers under `mcp_servers`.
    Toml(DocumentMut),
}

impl Parsed {
    /// Reads `text` as `app`'s settings file.
    ///
    /// # Errors
    /// The end of a sentence saying why it can't be.
    fn of(app: App, text: &str) -> Result<Parsed, String> {
        if app == App::Codex {
            text.parse()
                .map(Parsed::Toml)
                .map_err(|error| format!("isn't valid TOML ({})", error.to_string().lines().next().unwrap_or_default().trim()))
        } else {
            serde_json::from_str(text).map(Parsed::Json).map_err(|error| format!("isn't valid JSON ({error})"))
        }
    }

    /// Whether it has an MCP server called `name`.
    fn has(&self, name: &str) -> bool {
        match self {
            Parsed::Json(value) => value.get("mcpServers").and_then(|servers| servers.get(name)).is_some(),
            Parsed::Toml(doc) => doc.get("mcp_servers").and_then(|servers| servers.get(name)).is_some(),
        }
    }

    /// What its entry under the old name runs.
    fn command(&self) -> Option<String> {
        match self {
            Parsed::Json(value) => value["mcpServers"][OLD_SERVER]["command"].as_str().map(str::to_owned),
            Parsed::Toml(doc) => doc.get("mcp_servers")?.get(OLD_SERVER)?.get("command").and_then(Item::as_str).map(str::to_owned),
        }
    }

    /// Renames the entry under the old name, where it stands among the others, and has it run `exe` when it
    /// ran the old program.
    fn rename(&mut self, exe: &str) {
        match self {
            Parsed::Json(value) => {
                let Some(servers) = value.get_mut("mcpServers").and_then(Value::as_object_mut) else { return };
                let kept = std::mem::take(servers);
                *servers = kept
                    .into_iter()
                    .map(|(key, mut entry)| {
                        if key != OLD_SERVER {
                            return (key, entry);
                        }
                        if let Some(command) = entry.get_mut("command")
                            && command.as_str().is_some_and(runs_old_program)
                        {
                            *command = exe.into();
                        }
                        (NEW_SERVER.to_owned(), entry)
                    })
                    .collect();
            }
            Parsed::Toml(doc) => {
                let Some(servers) = doc.get_mut("mcp_servers").and_then(Item::as_table_like_mut) else { return };
                let Some(mut entry) = servers.remove(OLD_SERVER) else { return };
                if let Some(command) = entry.get_mut("command").and_then(Item::as_value_mut)
                    && command.as_str().is_some_and(runs_old_program)
                {
                    // Human: a comment after the command stays after the new one.
                    let decor = command.decor().clone();
                    *command = exe.into();
                    *command.decor_mut() = decor;
                }
                servers.insert(NEW_SERVER, entry);
            }
        }
    }

    /// The file's text.
    fn text(&self) -> String {
        match self {
            Parsed::Json(value) => serde_json::to_string_pretty(value).unwrap_or_default(),
            Parsed::Toml(doc) => doc.to_string(),
        }
    }
}

/// The settings file `app` keeps its MCP servers in, under the home folder `home`; `None` for an app that is
/// set up through its program.
fn config_file(app: App, home: &Path) -> Option<PathBuf> {
    match app {
        App::Codex => Some(home.join(".codex").join("config.toml")),
        App::Cursor => Some(home.join(".cursor").join("mcp.json")),
        App::ClaudeDesktop => Some(config_folder(home).join("Claude").join("claude_desktop_config.json")),
        App::ClaudeCode | App::Grok => None,
    }
}

/// The platform's folder for app settings under the home folder `home`.
fn config_folder(home: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library").join("Application Support")
    } else if cfg!(windows) {
        home.join("AppData").join("Roaming")
    } else {
        home.join(".config")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where Quill's program is in the tests.
    const EXE: &str = "/Applications/Quill.app/Contents/MacOS/quill";
    /// Where the program of an older version was.
    const OLD_EXE: &str = "/Applications/Pencraft.app/Contents/MacOS/pencraft";
    /// A full path to the old program as this system writes one; only a path like that counts as stranded.
    const GONE_EXE: &str =
        if cfg!(windows) { r"C:\Program Files\Pencraft\pencraft.exe" } else { "/Applications/Pencraft.app/Contents/MacOS/pencraft" };

    fn home(name: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("quill-clients-{name}-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        home
    }

    /// Writes `text` as `app`'s settings file under `home`, and gives its path.
    fn config(home: &Path, app: App, text: &str) -> PathBuf {
        let path = config_file(app, home).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn codex_pencraft_entry_becomes_quill_with_new_command() {
        let home = home("codex");
        let before = format!(
            "# mine\nmodel = \"o5\"\n\n[mcp_servers.other]\ncommand = \"other\"\n\n[mcp_servers.pencraft]\ncommand = \"{OLD_EXE}\" # the app\nargs = [\"mcp\"]\n\n[profiles.fast]\nmodel = \"mini\"\n"
        );
        let path = config(&home, App::Codex, &before);
        let found = find(&home, &[]);
        assert_eq!(found, [Old { app: App::Codex, at: Where::File(path.clone()), command: Some(OLD_EXE.to_owned()) }]);
        update(&found[0], Path::new(EXE)).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            format!(
                "# mine\nmodel = \"o5\"\n\n[mcp_servers.other]\ncommand = \"other\"\n\n[mcp_servers.quill]\ncommand = \"{EXE}\" # the app\nargs = [\"mcp\"]\n\n[profiles.fast]\nmodel = \"mini\"\n"
            )
        );
        assert_eq!(std::fs::read_to_string(backup(&path)).unwrap(), before);
        assert_eq!(find(&home, &[]), []);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn codex_config_with_quill_entry_is_left_alone() {
        let home = home("codex-both");
        let before = "[mcp_servers.pencraft]\ncommand = \"pencraft\"\n\n[mcp_servers.quill]\ncommand = \"quill\"\n";
        let path = config(&home, App::Codex, before);
        let found = find(&home, &[]);
        assert_eq!(found.len(), 1);
        let said = update(&found[0], Path::new(EXE)).unwrap_err();
        assert!(said.contains("quill") && !said.to_lowercase().contains(OLD_SERVER), "{said}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        assert!(!backup(&path).exists());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn claude_desktop_entry_renamed_and_other_servers_untouched() {
        let home = home("desktop");
        let before = r#"{
  "mcpServers": {
    "zeta": { "command": "z", "args": ["1"], "env": { "B": "2", "A": "1" } },
    "pencraft": { "command": "pencraft", "args": ["mcp"] },
    "alpha": { "url": "http://localhost:9" }
  },
  "globalShortcut": "Cmd+Space",
  "a": 1
}
"#;
        let path = config(&home, App::ClaudeDesktop, before);
        let found = find(&home, &[]);
        assert_eq!(found, [Old { app: App::ClaudeDesktop, at: Where::File(path.clone()), command: Some("pencraft".to_owned()) }]);
        update(&found[0], Path::new(EXE)).unwrap();
        let after = std::fs::read_to_string(&path).unwrap();
        let value: serde_json::Value = serde_json::from_str(&after).unwrap();
        let servers = value["mcpServers"].as_object().unwrap();
        assert_eq!(servers.keys().collect::<Vec<_>>(), ["zeta", "quill", "alpha"]);
        assert_eq!(value.as_object().unwrap().keys().collect::<Vec<_>>(), ["mcpServers", "globalShortcut", "a"]);
        assert_eq!(servers["quill"], serde_json::json!({ "command": EXE, "args": ["mcp"] }));
        let old: serde_json::Value = serde_json::from_str(before).unwrap();
        assert_eq!((&servers["zeta"], &servers["alpha"]), (&old["mcpServers"]["zeta"], &old["mcpServers"]["alpha"]));
        assert_eq!(servers["zeta"]["env"].as_object().unwrap().keys().collect::<Vec<_>>(), ["B", "A"]);
        assert!(after.ends_with("}\n"));
        assert_eq!(std::fs::read_to_string(backup(&path)).unwrap(), before);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn broken_json_config_is_reported_not_written() {
        let home = home("broken");
        let before = r#"{ "mcpServers": { "pencraft": { "command": "pencraft", } "#;
        let path = config(&home, App::Cursor, before);
        let found = find(&home, &[]);
        assert_eq!(found, [Old { app: App::Cursor, at: Where::File(path.clone()), command: None }]);
        let said = update(&found[0], Path::new(EXE)).unwrap_err();
        assert!(said.contains("left as it is") && !said.to_lowercase().contains(OLD_SERVER), "{said}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        assert!(!backup(&path).exists());
        // A broken file that never named Quill isn't listed.
        std::fs::write(&path, "{ nothing").unwrap();
        assert_eq!(find(&home, &[]), []);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn custom_command_is_kept() {
        let home = home("custom");
        let path = config(&home, App::Cursor, r#"{"mcpServers":{"pencraft":{"command":"/opt/wrap.sh","args":["mcp"]}}}"#);
        let found = find(&home, &[]);
        update(&found[0], Path::new(EXE)).unwrap();
        let value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(value["mcpServers"]["quill"]["command"], "/opt/wrap.sh");
        assert!(value["mcpServers"].get(OLD_SERVER).is_none());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn only_the_old_program_is_replaced() {
        for (command, replaced) in [
            ("pencraft", true),
            (OLD_EXE, true),
            (r"C:\Program Files\Pencraft\Pencraft.exe", true),
            ("/Applications/Pencraft.app/Contents/MacOS/other", true),
            ("/opt/wrap.sh", false),
            ("/usr/bin/pencraft-wrapper", false),
            (EXE, false),
        ] {
            assert_eq!(runs_old_program(command), replaced, "{command}");
        }
    }

    #[test]
    fn only_a_full_path_that_is_gone_is_stranded() {
        let old = |command: Option<&str>| Old { app: App::Cursor, at: Where::File(PathBuf::from("/x")), command: command.map(str::to_owned) };
        let gone = |_: &Path| false;
        assert!(stranded(&old(Some(GONE_EXE)), &gone));
        assert!(!stranded(&old(Some(GONE_EXE)), &|path| path == Path::new(GONE_EXE)));
        // Human: by its name the old program is the alias beside Quill, which works; a command of the user's own and
        // an entry whose command couldn't be read are the user's to update.
        assert!(!stranded(&old(Some("pencraft")), &gone));
        assert!(!stranded(&old(Some("/opt/wrap.sh")), &gone));
        assert!(!stranded(&old(None), &gone));
    }

    #[test]
    fn the_start_updates_only_entries_whose_program_is_gone() {
        let home = home("settle");
        let kept_exe = home.join("tools").join("pencraft");
        let gone_text = serde_json::json!({ "mcpServers": { "pencraft": { "command": GONE_EXE, "args": ["mcp"] } } }).to_string();
        let gone = config(&home, App::Cursor, &gone_text);
        let by_name = config(&home, App::ClaudeDesktop, r#"{"mcpServers":{"pencraft":{"command":"pencraft","args":["mcp"]}}}"#);
        let there = format!("[mcp_servers.pencraft]\ncommand = \"{}\"\n", kept_exe.display());
        let still = config(&home, App::Codex, &there);
        let by_name_before = std::fs::read_to_string(&by_name).unwrap();
        let settled = settle(&home, &[], Path::new(EXE), &|path| path == kept_exe);
        assert_eq!(settled.updated, [App::Cursor]);
        assert_eq!(settled.left.iter().map(|old| old.app).collect::<Vec<_>>(), [App::Codex, App::ClaudeDesktop]);
        let value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&gone).unwrap()).unwrap();
        assert_eq!(value["mcpServers"]["quill"]["command"], EXE);
        assert_eq!(std::fs::read_to_string(&by_name).unwrap(), by_name_before);
        assert_eq!(std::fs::read_to_string(&still).unwrap(), there);
        let said = told(&settled).unwrap();
        assert!(
            said.starts_with("Cursor now reaches Quill") && said.contains("Settings → MCP") && !said.to_lowercase().contains(OLD_SERVER),
            "{said}"
        );
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn what_the_start_tells() {
        let left = Old { app: App::Codex, at: Where::File(PathBuf::from("/x")), command: None };
        assert_eq!(told(&Settled::default()), None);
        let both = Settled { updated: vec![App::ClaudeDesktop, App::Cursor, App::Grok], left: Vec::new() };
        assert_eq!(
            told(&both).as_deref(),
            Some(
                "Claude Desktop, Cursor and Grok now reach Quill under its new name: the programs their setups ran are gone, so Quill updated them."
            )
        );
        assert_eq!(
            told(&Settled { updated: Vec::new(), left: vec![left] }).as_deref(),
            Some("Some AI apps still reach Quill under its old name. Update them in Settings → MCP.")
        );
    }

    /// A fake AI program at `home/bin/claude` that keeps its MCP servers as files beside it and writes each
    /// command line it is run with into `claude.log`. Adding the new entry fails unless `add_works`.
    #[cfg(unix)]
    fn fake_program(home: &Path, add_works: bool) -> PathBuf {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = home.join("bin");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("claude");
        let add = if add_works { "touch \"$0.quill\"" } else { "echo 'no room' >&2; exit 1" };
        let script = format!(
            "#!/bin/sh\necho \"$*\" >> \"$0.log\"\ncase \"$*\" in\n\
             'mcp get pencraft') [ -f \"$0.old\" ] || exit 1; printf 'pencraft:\\n  Scope: User config (available in all your projects)\\n  Type: stdio\\n  Command: {OLD_EXE}\\n  Args: mcp\\n';;\n\
             'mcp get quill') [ -f \"$0.quill\" ] || exit 1; echo quill:;;\n\
             'mcp remove -s user pencraft') rm \"$0.old\";;\n\
             'mcp add -s user quill -- '*) {add};;\n\
             'mcp add -s user pencraft -- '*) touch \"$0.old\";;\n\
             *) exit 2;;\nesac\n"
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(folder.join("claude.old"), "").unwrap();
        path
    }

    #[cfg(unix)]
    fn runs(program: &Path) -> Vec<String> {
        let mut log = program.as_os_str().to_owned();
        log.push(".log");
        std::fs::read_to_string(PathBuf::from(log)).unwrap_or_default().lines().map(str::to_owned).collect()
    }

    #[cfg(unix)]
    #[test]
    fn cli_client_re_added_under_quill() {
        let home = home("cli");
        let program = fake_program(&home, true);
        let found = find(&home, &[(App::ClaudeCode, program.clone()), (App::Grok, home.join("bin").join("no-grok"))]);
        assert_eq!(found, [Old { app: App::ClaudeCode, at: Where::Program(program.clone()), command: Some(OLD_EXE.to_owned()) }]);
        update(&found[0], Path::new(EXE)).unwrap();
        assert_eq!(
            runs(&program),
            [
                "mcp get pencraft".to_owned(),
                "mcp get quill".to_owned(),
                "mcp get pencraft".to_owned(),
                "mcp remove -s user pencraft".to_owned(),
                format!("mcp add -s user quill -- {EXE} mcp"),
            ]
        );
        assert_eq!(find(&home, &[(App::ClaudeCode, program.clone())]), []);
        // Now that it has an entry under the new name, it is left as it is.
        std::fs::write(home.join("bin").join("claude.old"), "").unwrap();
        let again = find(&home, &[(App::ClaudeCode, program.clone())]);
        assert!(update(&again[0], Path::new(EXE)).is_err());
        assert!(home.join("bin").join("claude.old").exists());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn cli_client_whose_program_is_gone_is_updated_at_the_start() {
        let home = home("cli-settle");
        let program = fake_program(&home, true);
        let settled = settle(&home, &[(App::ClaudeCode, program.clone())], Path::new(EXE), &|_| false);
        assert_eq!(settled, Settled { updated: vec![App::ClaudeCode], left: Vec::new() });
        assert_eq!(runs(&program).last().unwrap(), &format!("mcp add -s user quill -- {EXE} mcp"));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn cli_client_restored_when_add_fails() {
        let home = home("cli-fails");
        let program = fake_program(&home, false);
        let found = find(&home, &[(App::ClaudeCode, program.clone())]);
        let said = update(&found[0], Path::new(EXE)).unwrap_err();
        assert!(said.contains("no room") && said.contains("put back"), "{said}");
        assert_eq!(runs(&program).last().unwrap(), &format!("mcp add -s user pencraft -- {OLD_EXE} mcp"));
        assert!(home.join("bin").join("claude.old").exists() && !home.join("bin").join("claude.quill").exists());
        std::fs::remove_dir_all(home).unwrap();
    }
}
