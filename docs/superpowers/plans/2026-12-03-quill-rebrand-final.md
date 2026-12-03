# Quill Rebrand, Final Step: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** No `pencraft` remains anywhere: not in the code, identifiers, installers, file names, docs, history documents, design files or repositories. The rebranding release (0.5.0 here) renames everything to `quill`. It also migrates what users already have (folders, settings, keys, files, AI-app connections) to the new names. It is the last release published in `AsP3X/pencraft`. Every later release is published in the new, separate repository `AsP3X/quill`.

**Architecture:** New names everywhere. The only code that may still spell the old name is the code that finds and migrates old things. It lives in one transition module (`app/src/legacy.rs` and its children), plus marked lines in the installers and the build script. Every such place carries the marker `Transition (old name): remove in the cleanup release.`

- **After the rebranding release:** `git grep -i pencraft` finds only marked transition lines.
- **After the later cleanup release:** it finds nothing.

Migration is either automatic and lossless (folders, settings, keychain, app ID, a document's stamp on save) or the user runs it (sweeping a folder of old files, updating AI-app configurations).

**Tech Stack:** Rust (egui/eframe app, `pen-doc` crate), `keyring`, `toml_edit`, `serde_json`, craft-libs (`craft-settings`, `craft-dialogs`, `craft-atomic`), Inno Setup, WiX, bash and PowerShell build scripts, GitHub Actions.

**Spec:** The decisions made in the conversation of 2026-12-03, written out under *Decisions* below.

## Decisions

- The rebranding release (0.5.0) is published in `AsP3X/pencraft`. Every release after it is published in the new repository `AsP3X/quill`, which starts fresh: one commit holding the 0.5.0 tree, with no old history (the archived `AsP3X/pencraft` keeps it).
- The rebranding release can migrate everything that still uses old names: files, folders, settings, keychain entries, AI integrations. Reading the old names stays in the app *for a long transition*, and a separate cleanup release removes it later. That cleanup is not part of this plan (see *Later*).
- AI integrations get the same treatment: the old MCP server name and the `pencraft` command keep working during the transition, and the app can rewrite the configurations of the AI apps it knows.
- **Every part changes; no `pencraft` may remain.** That includes:
  - the app ID: `dev.pencraft.desktop` → `dev.quill.desktop` (Task 6);
  - the Windows install folder: `…\Pencraft` → `…\Quill` (Task 7);
  - opening `.pencraft` files: this becomes transition code, so it goes away in the cleanup release, and users convert their old files with the folder sweep (Task 5) before then;
  - history documents: CHANGELOG, plans, specs, research notes, reports, test material and design files are reworded, and files and folders named after the old name are renamed (Task 9);
  - everything outside the code: the checkout folder, branches, remotes, the Forgejo repository and the local signing folder (Task 11).
- The Inno `AppId` and the WiX `UpgradeCode` stay as they are. They are GUIDs that contain no name, and changing them would make Windows treat Quill as a second, separate program.
- No user-visible text says "Pencraft", not even in migration UI: it says "older versions" or "the old name".

## Global Constraints

- New names: Cargo package and program `quill` / `quill.exe`; app ID `dev.quill.desktop`; bundle `Quill.app`; Windows install folder `Quill`; data folder `~/.quill`; settings app ID `quill` (environment variable `QUILL_CONFIG_DIR`); keychain service `Quill`; MCP server name `quill`; document stamp key `"quill"`; Windows ProgID `Quill.Design`; registry key `Software\Quill`; release files `quill-<version>-setup.exe`, `quill-<version>-x64.msi`, `quill-<version>-x64.exe`, `quill-<version>-macos-universal.dmg`; build variables `QUILL_SIGN_IDENTITY`, `QUILL_NOTARY_PROFILE`, `QUILL_NOTARY_KEY`, `QUILL_NOTARY_KEY_ID`, `QUILL_NOTARY_ISSUER`, `QUILL_BLESS`, `QUILL_REQUIRE_GPU`.
- Old names, and only inside transition code: `pencraft`, `Pencraft.app`, `~/.pencraft`, `.pencraft` files, app ID `dev.pencraft.desktop`, settings app ID `pencraft` (`PENCRAFT_CONFIG_DIR`), keychain service `Pencraft`, MCP name `pencraft`, stamp key `"pencraft"`, ProgID `Pencraft.Design`, registry key `Software\Pencraft`, install folder `Pencraft`.
- Transition code is `app/src/legacy.rs` and `app/src/legacy/` as a whole (the marker once, at the top of each file), plus single lines elsewhere. Each single line carries, on that same line, `// Transition (old name): remove in the cleanup release.` (`#` in scripts, `;` in `.iss`, `<!-- -->` in `.wxs`). The one exception is a `#define` in `.iss`: Inno's preprocessor takes no comment after it, so its marker is a `;` comment on the line directly above.
- Code outside `legacy` never spells the old name: it uses the `legacy` constants. That includes identifiers such as variables named `pencraft` (`settings.rs:2160-2167`, `:2209`), `was_pencraft`, and test fixture names.
- **Acceptance check for the rebranding release:**
  ```sh
  git grep -n -i pencraft -- ':!app/src/legacy.rs' ':!app/src/legacy' ':!docs/superpowers/plans/2026-12-03-quill-rebrand-final.md' | grep -v 'Transition (old name)' | grep -v -E '^installer/quill\.iss:[0-9]+:#define Old(Name|Exe|Ext) '
  ```
  The last filter lets through the three `#define` lines in `installer/quill.iss`, whose marker stands on the line above (check that it does).
  It must print nothing. This plan is the one document allowed to name the old name; the cleanup release deletes it.
- Migration never deletes user data that hasn't been copied successfully first. Each move is either a single rename, or a copy followed by a check that the copy is there, followed by removing the old one.
- `update.rs:39` `REPOSITORIES` stays `["AsP3X/quill", "AsP3X/pencraft"]` for the transition.
- Comments and wording follow the surrounding code: `// Human:` / `// Agent:` comments and plain sentences addressed to the user.

## Review Focus

1. **Two Quill processes start at the same moment on first launch.** For example, an AI app runs `quill mcp`, which starts the app in the background while the user opens it too. The folder move is one rename. The process that loses the race sees `~/.quill` already there and uses it. Nothing is merged and nothing is lost. *Test: `move_folder_leaves_both_when_new_exists` (Task 1).*
2. **On Windows, `~/.pencraft` can't be renamed** because a file in it is open. The app then uses the old folder for this run and tries the move again at the next start. *Test: `pick_uses_old_folder_when_only_it_exists` (Task 1).*
3. **On macOS, the bundle rename isn't possible:** `Quill.app` already sits next to `Pencraft.app` (the user dragged in the new DMG), or the folder can't be written to. Then nothing is renamed and nothing is relaunched, so there is no relaunch loop. *Test: `bundle_rename_skipped_when_target_exists_or_not_pencraft` (Task 6).*
4. **An AI app's config file is broken, or already has a `quill` entry.** The config is left exactly as it is, and the reason is reported in the row. *Tests: `codex_config_with_quill_entry_is_left_alone`, `broken_json_config_is_reported_not_written` (Task 8).*
5. **The folder sweep meets** a document open in a tab, a `.pencraft` file that already has a `.quill` file beside it, an unreadable file, or a symlink loop. Each of these is skipped with a reason, and nothing is deleted. *Test: `sweep_skips_open_existing_and_unreadable` (Task 5).*
6. **Removing an old copy needs rights the user doesn't have:** an MSI installed for all users by an administrator, or a bundle in a folder the user can't write to. Quill stays blocked, as decided, and the prompt says so plainly ("An administrator has to remove it") with **Check again** and **Quit Quill**. *Test: `admin_install_says_who_can_remove_it` (Task 12).*

---

### Task 1: The transition module and the data folder `~/.quill`

**Files:**
- Create: `app/src/legacy.rs` (old names and moving folders; transition code as a whole)
- Modify: `app/src/main.rs` (declare `mod legacy;`; move the folders at the start of a window run)
- Modify: `app/src/link.rs:93-103` (`own_folder`)
- Modify: `app/src/bundle.rs:194`, `app/src/chat/history.rs:58`, `app/src/chat/pasted.rs:30`, `app/src/chat/prices.rs:177`, `app/src/recover.rs:40`, `app/src/imagery/store.rs:61-64`, `app/src/chat/code.rs:128` (comment), `app/src/update/install.rs:128,454`: build the path through `link::own_folder()`, and use temporary folder names `quill-open`, `quill-chats`, `quill-recovery`, `quill-update`

**Interfaces:**
- Produces:
  - `legacy::OLD_FOLDER: &str = ".pencraft"`, `legacy::NEW_FOLDER: &str = ".quill"`
  - `legacy::Moved` enum: `Nothing` (no old folder), `Moved`, `Kept(String)` (the old one stays; the string is the reason)
  - `legacy::move_folder(old: &Path, new: &Path) -> Moved`: one `std::fs::rename`, attempted only when `old` exists and `new` doesn't
  - `legacy::pick(new: PathBuf, old: PathBuf) -> PathBuf`: gives `new` unless only `old` exists
  - `legacy::settle_home()`: runs `move_folder` for the home data folder and logs `Kept`. Task 2 adds the settings folder to it.
  - `link::own_folder() -> Option<PathBuf>` now gives `pick(home/.quill, home/.pencraft)`. Everything else gets the folder from this function.

- [ ] **Step 1: Write the failing tests** in `app/src/legacy.rs` (temporary folders, named as the existing `pencraft-*-test-` folders are, but `quill-*-test-`):
  - `move_folder_moves_old_when_new_missing`: old has `chats/a.json` → `Moved`; `new/chats/a.json` exists and `old` doesn't.
  - `move_folder_leaves_both_when_new_exists`: both exist → `Kept(_)`; both are unchanged.
  - `move_folder_without_old_is_nothing` → `Nothing`.
  - `pick_uses_old_folder_when_only_it_exists`, `pick_prefers_new_when_both_exist`, `pick_new_when_neither_exists`.
- [ ] **Step 2:** `cargo test -p pencraft legacy::` → FAIL (module missing). The package is still called `pencraft` until Task 6.
- [ ] **Step 3:** Implement the module. Make `link::own_folder` use `pick`. Replace each `home.join(".pencraft")` above with `own_folder()`. Call `legacy::settle_home()` in `main()` before the check for a running Quill, only for runs that open a window: not for `mcp`, `--screenshot` or `--private`. Update the doc comments that name `~/.pencraft` (`link.rs:93,98,461`, `history.rs:3,11`, `pasted.rs:3`, `recover.rs:4,83`, `bundle.rs:147`, `prices.rs:208`, `code.rs:128`) to `~/.quill`.
- [ ] **Step 4:** `cargo test -p pencraft` → PASS. Also `cargo clippy --all-targets -- -D warnings`.
- [ ] **Step 5:** Commit: `Quill keeps its things in ~/.quill, and moves ~/.pencraft there at its first start`.

### Task 2: Settings under the app ID `quill`

**Files:**
- Modify: `app/src/prefs.rs:347-355` (`APP_ID = "quill"`, `SCHEMA_VERSION = 2`, `migrate`), `app/src/prefs.rs:122` (`svg_provider: "Quill"`)
- Modify: `app/src/app.rs:384-386` (`open_settings`)
- Modify: `app/src/legacy.rs` (settings folder and variable)
- Modify: `app/Cargo.toml` (add `dirs`, at the same version `craft-settings` uses, from `Cargo.lock`)

**Interfaces:**
- Consumes: `legacy::move_folder` (Task 1)
- Produces:
  - `legacy::settings_location(var: &dyn Fn(&str) -> Option<OsString>) -> Option<Location>`: `Some(Location::Dir(..))` when `QUILL_CONFIG_DIR` isn't set but `PENCRAFT_CONFIG_DIR` is (an empty value gives `Location::Memory`, as the library treats it); otherwise `None`
  - `settle_home()` also moves `dirs::config_dir()/pencraft` to `dirs::config_dir()/quill`. On a Mac that is `~/Library/Application Support/pencraft`, which exists on the user's machine with `config.toml` in it.

- [ ] **Step 1: Write the failing tests:**
  - `old_config_variable_is_still_followed`: only `PENCRAFT_CONFIG_DIR=/x` → `Some(Location::Dir("/x"))`; both set → `None`; empty old one → `Some(Location::Memory)`.
  - In `prefs.rs`: `version_1_svg_provider_pencraft_becomes_quill`. A `DocumentMut` with `svg_provider = "Pencraft"` in the generation section, after `migrate(1, ..)`, says `"Quill"`. Any other value is left alone.
- [ ] **Step 2:** Run them → FAIL.
- [ ] **Step 3:** Implement. In `open_settings`, use `legacy::settings_location` before `Location::Auto`. Search for other places that compare `svg_provider` with `"Pencraft"`. There were none when this plan was written.
- [ ] **Step 4:** `cargo test -p pencraft prefs:: legacy::` → PASS.
- [ ] **Step 5:** Commit: `Settings are kept under quill, and the pencraft settings folder moves there`.

### Task 3: Keys in the keychain under `Quill`

**Files:**
- Modify: `app/src/secrets.rs:12-13,38-56`
- Modify: `app/src/legacy.rs`

**Interfaces:**
- Produces:
  - `secrets::SERVICE = "Quill"`; `legacy::OLD_SERVICE = "Pencraft"`
  - `legacy::get_moving(new: &dyn Fn() -> Result<Option<String>, String>, old: &dyn Fn() -> Result<Option<String>, String>, put_new: &dyn Fn(&str) -> Result<(), String>, forget_old: &dyn Fn() -> Result<(), String>) -> Result<Option<String>, String>`. `Ok(None)` means there is no key under either name.
  - `Keychain::get` goes through `get_moving`. `Keychain::forget` removes the key under both names.

- [ ] **Step 1: Write the failing tests** with closures over a `RefCell<HashMap>`:
  - `key_under_new_name_is_read_and_old_untouched`
  - `key_only_under_old_name_is_copied_then_old_forgotten`
  - `old_key_kept_when_copy_fails`: `put_new` errs → the key is still returned and `forget_old` was never called
  - `no_key_anywhere_is_none`
- [ ] **Step 2:** Run → FAIL.
- [ ] **Step 3:** Implement. Map `keyring::Error::NoEntry` to `Ok(None)`. Keep the user-facing sentence of `get` the same when there is no key under either name.
- [ ] **Step 4:** `cargo test -p pencraft secrets:: legacy::` → PASS. Run once by hand on a Mac with a key stored as `Pencraft`: `cargo test -- --ignored keychain`, then check in Keychain Access that it moved to `Quill`. Because the app ID changes (Task 6), macOS asks once per old key whether Quill may read it; after "Always Allow" there is no further prompt, and the new entry belongs to Quill.
- [ ] **Step 5:** Commit: `API keys are kept in the keychain under Quill, and moved there from the old name the first time they are read`.

### Task 4: The document's stamp key `"quill"`

**Files:**
- Modify: `app/crates/pen-doc/src/model.rs:20-23,44` (field `quill`, plus `#[serde(skip)] pub old_stamp: bool`)
- Modify: `app/crates/pen-doc/src/stamp.rs` (module doc, `listed`, `format_of`, `apply`, `OLD_KEY`, `settle`)
- Modify: `app/crates/pen-doc/src/lib.rs:51-60` and the reader in `binary.rs`: call `stamp::settle` after reading
- Modify tests: `stamp.rs:188,195,200,207`, `binary.rs:340`, `app/src/app/pictures.rs:1772`

**Interfaces:**
- Produces:
  - `Document.quill: Option<Value>`, which replaces `Document.pencraft`
  - `Document.old_stamp: bool`: true when the file was read with the old key
  - `stamp::OLD_KEY: &str = "pencraft"`, the one line of `pen-doc` with the transition marker; `settle` is marked the same way
  - `stamp::settle(doc: &mut Document)`: when `doc.extra` has `OLD_KEY`, it is removed. It becomes `doc.quill` if that is `None`, and `old_stamp = true` is set either way.

- [ ] **Step 1: Write the failing tests** in `stamp.rs`:
  - `old_key_is_read_as_the_stamp`: `{"version":"2.22","pencraft":{"format":1,"features":["mask"]},"children":[]}` → `doc.quill.is_some()`, `doc.old_stamp`, `newer(&doc).is_none()`
  - `written_stamp_uses_new_key_only`: the existing expected strings at `:188` and `:195` with `"quill"` in place of `"pencraft"`; `!written.contains("pencraft")`
  - `both_keys_new_one_wins`: `"quill":{"format":1},"pencraft":{"format":9}` → `format_of == Some(1)`, and the written text has no `"pencraft"`
  - `newer_format_under_old_key_is_still_noticed`: `"pencraft":{"format":3}` → `newer(..).unwrap().format == Some(3)`
  - The same round trip through `binary::write` / `binary::read`
- [ ] **Step 2:** `cargo test -p pen-doc` → FAIL.
- [ ] **Step 3:** Implement. Saving an opened document already calls `stamp::apply` (`editor.rs:1281`), so any document the user saves is migrated without anything else.
- [ ] **Step 4:** `cargo test --workspace` → PASS.
- [ ] **Step 5:** Commit: `A document says it is Quill's under the key quill; one stamped with the old key is read and written anew`.

### Task 5: Updating old files in a folder

**Files:**
- Create: `app/src/legacy/files.rs`
- Modify: `app/src/app.rs` (a command in the list of things the app can be told to do, near `app.rs:1083`; `Then::Sweep` for the folder dialog; a background thread, and its result told with `self.say`)
- Modify: `app/src/settings.rs` General page: an "Older files" row with a button that runs the same command
- Modify: `app/src/bundle.rs:29` and the file dialog at `app.rs:850`: `bundle::OLD` moves to `legacy::OLD_ENDING`. Opening a `.pencraft` file becomes transition code, which goes away in the cleanup release. The test strings at `bundle.rs:704-772`, `tools.rs:1042-1050` and `pictures.rs:1786-1847` move into `legacy` tests, or use `legacy::OLD_ENDING`.

**Interfaces:**
- Consumes: `bundle::open`, `bundle::pack`, `bundle::successor`, `bundle::is_old`, `stamp::apply`, `Document.old_stamp` (Task 4), `craft_atomic` for writing
- Produces:
  - `files::Old { path: PathBuf, kind: Kind }`, where `Kind::Bundle` is a `.pencraft` file and `Kind::Stamped` is a `.quill` or `.pen` file whose stamp has the old key
  - `files::find(folder: &Path) -> Vec<Old>`: searches recursively; doesn't follow symlinks; skips hidden folders and `images/`. Detection only reads the document part (`bundle::peek` / `pen_doc::read`).
  - `files::update(old: &Old, open: &[PathBuf]) -> Result<PathBuf, String>`:
    - `Bundle`: writes a `.quill` file beside it under `successor`'s name and leaves the `.pencraft` as it is. This matches what saving does at `app.rs:868`.
    - `Stamped`: rewrites that file in place, atomically.
    - A path in `open`, or a `.quill` file that already exists, is refused with a reason.
  - `files::Swept { updated: Vec<PathBuf>, skipped: Vec<(PathBuf, String)> }` and `files::sweep(folder: &Path, open: &[PathBuf]) -> Swept`
  - Command name "Update files from older versions…"; it opens `FileDialog::folder()`. What the user is told: `"Updated N files. M were skipped: …"` (the first three, with their reasons)

- [ ] **Step 1: Write the failing tests** (temporary folder with fixtures made by the existing test helpers):
  - `find_lists_old_bundles_and_old_stamps_only`: `a.pencraft`, `b.quill` (old key), `c.quill` (new key), `d.pen` (old key), `e.pen` (no stamp, as Pencil writes it) → finds a, b, d
  - `update_bundle_writes_quill_beside_and_keeps_old`: `a.quill` opens with the same layers as `a.pencraft`, and `a.pencraft` still exists
  - `update_stamped_rewrites_in_place`: afterwards the file has no `"pencraft"` key, and everything else reads back equal
  - `sweep_skips_open_existing_and_unreadable`: an open path, `x.pencraft` with `x.quill` already present, and a file of garbage bytes named `.quill` → all three in `skipped`, and no file changed
- [ ] **Step 2:** Run → FAIL.
- [ ] **Step 3:** Implement. Then add the command and settings button, and run `sweep` off the UI thread as the other background jobs in `app.rs` do.
- [ ] **Step 4:** `cargo test -p pencraft legacy::files` → PASS. Run it by hand on a copy of a folder of real old files.
- [ ] **Step 5:** Commit: `Files from older versions in a folder can be updated in one go`.

### Task 6: The program `quill`, `Quill.app`, and the Mac update path

**Files:**
- Modify: `app/Cargo.toml:3,81,108` (`name = "quill"`, `version = "0.5.0"`), `app/Cargo.lock`, `app/build.rs:1,10`
- Rename: `installer/pencraft.ico` → `installer/quill.ico`, `installer/Pencraft.icns` → `installer/Quill.icns`
- Modify: `installer/Info.plist:3-17` (`CFBundleIdentifier` `dev.quill.desktop`, `CFBundleExecutable` `quill`, `CFBundleIconFile` `Quill`; the comment says the bundle is `Quill.app` and drops "must never change")
- Modify: `app/src/main.rs:1-4,86,88,123` (usage `quill …`; `.with_app_id("dev.quill.desktop")`)
- Modify: `app/src/update/install.rs:36,52-57,98,211,405-414,454-458` and its tests at `:507-523,776-803`
- Modify: `app/src/legacy.rs` (bundle rename on a Mac)

**Interfaces:**
- Produces:
  - `install::BUNDLE = "Quill.app"`; `legacy::OLD_BUNDLE = "Pencraft.app"`
  - Staging an update takes `Quill.app` from the disk image, and `Pencraft.app` when the image has no `Quill.app` (a transition fallback). It stages to `.Quill-update.app`.
  - `Prepared::Bundle { staged, bundle, target }`, where `target` is `bundle.with_file_name(BUNDLE)` when that doesn't exist yet, and `bundle` otherwise
  - `SWAP` takes a fourth argument, the target:
    ```sh
    while kill -0 "$1" 2>/dev/null; do sleep 0.2; done
    rm -rf "$2.old"
    if mv "$2" "$2.old"; then
      if mv "$3" "$4"; then rm -rf "$2.old"; else mv "$2.old" "$2"; fi
    fi
    if [ -d "$4" ]; then /usr/bin/open "$4"; else /usr/bin/open "$2"; fi
    ```
  - `legacy::bundle_rename(exe: &Path, exists: &dyn Fn(&Path) -> bool) -> Option<(PathBuf, PathBuf)>`: gives `(Pencraft.app, Quill.app)` when the program runs from `…/Pencraft.app/Contents/MacOS/*` and `Quill.app` beside it doesn't exist
  - The app ID change, Mac only: `settle_home()` also removes `~/Library/Saved Application State/dev.pencraft.desktop.savedState` and `~/Library/Preferences/dev.pencraft.desktop.plist` when they exist. Window size and position are kept by the app's own settings, which Task 2 moves. Keychain items made under the old ID: see Task 3 Step 4. Linux and Windows read nothing under the app ID.
  - `legacy::settle_bundle(args: &[OsString]) -> bool`, Mac only. When `bundle_rename` says so and the folder is writable (`install::writable`), it renames the bundle, runs `chflags nohidden` on it, starts `/usr/bin/open -n <Quill.app> --args <args>` and returns `true`; `main` then exits. It is called right after `settle_home()`, for the same runs.

- [ ] **Step 1: Write the failing tests:**
  - `bundle_rename_from_pencraft_app`: `/Applications/Pencraft.app/Contents/MacOS/quill`, no Quill.app → `Some((…/Pencraft.app, …/Quill.app))`
  - `bundle_rename_skipped_when_target_exists_or_not_pencraft`: Quill.app exists → `None`; running from `Quill.app` → `None`; a development build path → `None`
  - Update the `install.rs` tests: the argument list becomes `["-c", SWAP, "sh", "7", "/Applications/Pencraft.app", "/Applications/.Quill-update.app", "/Applications/Quill.app"]`. The swap test at `:792` ends with `Quill.app` in place of `Pencraft.app`, and with no `Pencraft.app` or `Pencraft.app.old` left. A second swap test checks that when the target is the bundle itself, it behaves as before.
- [ ] **Step 2:** `cargo test` → FAIL.
- [ ] **Step 3:** Implement. Rename the test folder prefixes `pencraft-*-test-` to `quill-*-test-` throughout the crate, and the old-name tests at `install.rs:518-523,776-803` use `legacy::OLD_BUNDLE`. Change the User-Agent at `install.rs:307` to `quill/`.
- [ ] **Step 4:** `cargo test` → PASS. `cargo build --release` produces `target/release/quill`.
- [ ] **Step 5:** Commit: `The program is quill, its app ID dev.quill.desktop, and the Mac app Quill.app, which takes that name at its first start`.

### Task 7: Installers, build scripts and CI

**Files:**
- Rename: `installer/pencraft.iss` → `installer/quill.iss`, `installer/pencraft.wxs` → `installer/quill.wxs`
- Modify: `installer/quill.iss`, `installer/quill.wxs`, `installer/build.ps1`, `installer/build-macos.sh`, `.github/workflows/release.yml:160-175`

**Interfaces:**
- Consumes: the `quill` program (Task 6)
- Produces the release files named in *Global Constraints*, plus:
  - **The Mac disk image** has `Quill.app`, and a copy of the same signed bundle named `Pencraft.app` with the hidden flag (`ditto`, then `chflags hidden`). Transition reason: pre-0.5 copies take `Pencraft.app` from the image when they update. `ditto` keeps the hidden flag on the installed copy, and `settle_bundle` (Task 6) clears it.
  - **Inno:**
    - `AppExe=quill.exe`, `DefaultDirName={autopf}\Quill`, `UsePreviousAppDir=no`, so an update moves an existing install into `Quill`. `[InstallDelete]` removes the old folder (`{autopf}\Pencraft`, `filesandordirs`). `[Code]` takes the old folder out of PATH when the `addtopath` task puts the new one in. `[Registry]` deletes `Software\Pencraft`. These lines are transition.
    - It also installs the same program as `pencraft.exe` in the new folder (transition): a `pencraft mcp` line found through PATH keeps working. A line with the full old path is fixed by Task 8.
    - The `OldName` shortcut cleanup that is already in the script is marked transition.
    - ProgID `Quill.Design` for `.quill`, `.pen` and `.pencraft`. The old `Pencraft.Design` values are deleted at install time (a `deletevalue` entry with the transition comment).
    - `/RELAUNCH` starts `quill.exe`. `AppId` is unchanged.
  - **WiX:** `quill.exe` plus a `pencraft.exe` copy (transition); `INSTALLFOLDER` `Quill`; registry `Software\Quill`; icon `QuillIcon.ico`; `UpgradeCode` unchanged. `MajorUpgrade` removes the old install, folder included.
  - **Build variables** are `QUILL_*`. `release.yml` sets them from the same repository secrets, and the secrets keep their names.

- [ ] **Step 1:** Edit the scripts. Then run `bash -n installer/build-macos.sh`, and `installer/build-macos.sh` locally without a signing identity. Expected: `out/quill-0.5.0-macos-universal.dmg`. After `hdiutil attach`, `ls -lO` shows `Quill.app` and `Pencraft.app` with the `hidden` flag, and `codesign --verify --strict` passes on both.
- [ ] **Step 2:** Push a branch tag of the form the workflow accepts for test builds, or run the workflow manually on the branch. Expected: the Windows job produces `quill-0.5.0-setup.exe`, `quill-0.5.0-x64.msi` and `quill-0.5.0-x64.exe`.
- [ ] **Step 3:** On a Windows machine with Pencraft 0.4.2 installed, run the new setup. Expected:
  - one Start-menu entry, "Quill";
  - Quill is installed in `…\Quill` with both `quill.exe` and `pencraft.exe`; the old `…\Pencraft` folder is gone, and PATH has the new folder and not the old one;
  - one entry, Quill, in Installed apps, and its Uninstall removes `…\Quill`;
  - `pencraft mcp` and `quill mcp` both answer `initialize`;
  - double-clicking a `.quill` file opens Quill;
  - no `Pencraft.Design` value is left under `HKCU\Software\Classes\.pen\OpenWithProgids`.
- [ ] **Step 4:** Commit: `Installers and builds make quill, and move an installed copy from its old name`.

### Task 8: The MCP name `quill`, and updating AI apps

**Files:**
- Modify: `app/src/chat/code.rs:23-24,199-205,607` (`SERVER = "quill"`; Grok also allows `MCPTool(pencraft__*)` during the transition)
- Modify: `app/src/settings.rs:1858-1870` (`client_setups`), `:2159-2175` (`hook_line`, `hook`: `mcp add quill`), `:1949,2199-2215` (text), and the MCP page: an "Older setups" part
- Create: `app/src/legacy/clients.rs`
- Modify: `app/src/app.rs`: a notice, once, at the first start that finds old entries
- Modify: `app/src/prefs.rs`: `old_clients_told: bool` in the general section, default `false`

**Interfaces:**
- Produces:
  - `clients::App` enum: `ClaudeCode`, `Grok`, `Codex`, `ClaudeDesktop`, `Cursor`
  - `clients::Old { app: App, at: Where, command: Option<String> }`, where `Where::File(PathBuf)` (Codex: `~/.codex/config.toml`; Claude Desktop: the platform's `Claude/claude_desktop_config.json` under the config folder; Cursor: `~/.cursor/mcp.json`) or `Where::Program(PathBuf)` (Claude Code / Grok, found through `<program> mcp get pencraft`; the programs are the ones in the settings, else `claude` / `grok` on PATH)
  - `clients::find(home: &Path, programs: &[(App, PathBuf)]) -> Vec<Old>`
  - `clients::update(old: &Old, exe: &Path) -> Result<(), String>`:
    - files: the `pencraft` entry becomes `quill` (TOML with `toml_edit`, JSON with key order kept). Its command becomes `exe` when the old command's file name is `pencraft` or `pencraft.exe`, or lies inside `Pencraft.app`; any other command is kept. A copy `<file>.before-quill` is written first.
    - programs: `mcp remove pencraft`, then `mcp add quill -- <exe> mcp`; if the add fails, the old one is added back.
    - An existing `quill` entry or a file that can't be read → `Err` with a sentence, and nothing written.
  - The MCP settings page lists `find`'s rows with "Update" on each, and "Update all".
  - First-start notice, shown once (`old_clients_told`): `"Some AI apps still reach Quill under its old name. Update them in Settings → MCP."`

- [ ] **Step 1: Write the failing tests** (temporary home folder; fake programs as small shell scripts, as `code.rs` tests do):
  - `codex_pencraft_entry_becomes_quill_with_new_command`
  - `codex_config_with_quill_entry_is_left_alone`
  - `claude_desktop_entry_renamed_and_other_servers_untouched` (key order of the other servers kept)
  - `broken_json_config_is_reported_not_written`
  - `custom_command_is_kept` (`"command": "/opt/wrap.sh"` stays)
  - `cli_client_re_added_under_quill`; `cli_client_restored_when_add_fails`
  - `grok_allows_both_names` on `grok()`'s arguments
  - Update `code.rs:607` to `servers["mcpServers"]["quill"]`.
- [ ] **Step 2:** Run → FAIL.
- [ ] **Step 3:** Implement `clients.rs`, then the settings part and the notice.
- [ ] **Step 4:** `cargo test` → PASS. By hand: with `claude mcp add pencraft -- /Applications/Pencraft.app/Contents/MacOS/pencraft mcp` set up, "Update" leaves `claude mcp get quill` pointing at `Quill.app`, and `pencraft` is gone.
- [ ] **Step 5:** Commit: `Quill's tool server is called quill, and AI apps set up under the old name can be updated from Settings`.

### Task 9: Every other file in the repository

**Files:**
- **Code and docs:** `app/src/link.rs:520` (MCP `instructions`), `app/AI.md`, `app/README.md`, `app/MECHANICS.md`, `app/mechanics.json`, `app/skills/*/SKILL.md` (`product: quill`, `mcp__quill__*`), `README.md`, `CONTRIBUTING.md`, `SECURITY.md`, `LICENSE`, `.github/ISSUE_TEMPLATE/*`, `.github/PULL_REQUEST_TEMPLATE.md` (`quill …`, `AsP3X/quill`), `docs/BUILDING.md` (including `:113` on the app ID), `docs/RELEASING.md`
- **Build helpers:** `design/build_design.py`, `design/icon/build.py`, `design/icon/build.sh`, `docs/liquid-glass/tests/pc.py`, `docs/liquid-glass/tests/start.sh`, `docs/liquid-glass/tests/stop.sh`
- **Variables in code:** `PENCRAFT_TEST_NO_SUCH_KEY` → `QUILL_TEST_NO_SUCH_KEY`, `PENCRAFT_BLESS` → `QUILL_BLESS`, `PENCRAFT_REQUIRE_GPU` → `QUILL_REQUIRE_GPU`; fixture names `pencraft-9.1.0-*` → `quill-9.1.0-*`; identifiers named after the old name
- **History documents, reworded to Quill:**
  - `CHANGELOG.md`: every entry. The entry for the rename says "The app is now called Quill, with a new icon".
  - every file in `docs/superpowers/plans` and `docs/superpowers/specs` except this plan;
  - `docs/liquid-glass/**`, `docs/ui-components/**`, `reports/**`, `research_notes/**`.
- **Renamed:**
  - `reports/Design skills to add to Pencraft.md` → `… to Quill.md`, and the same folder name under `research_notes/`;
  - `research_notes/Design skills to add to Pencraft/pencraft_library_today.md` → `quill_library_today.md`;
  - `research_notes/UI component library lessons/pencraft_current_state.md` → `quill_current_state.md`;
  - links to any of these are updated.
- **Design files**, through the pencil MCP tools only (`.pen` files are encrypted; never Read or Grep them):
  - `design/pencraft.pen` → `design/quill.pen`, `design/pencraft-website.pen` → `design/quill-website.pen`;
  - text layers in those, in `design/settings-redesign.pen` and in `docs/liquid-glass/tests/out/lp1/design.pen`.
  - Afterwards, check with the pencil tool's own search that no layer text or name says the old name.

**Interfaces:**
- Produces: a section in `docs/RELEASING.md` called "Moving to the quill repository" that states the order in *Release order* below.

- [ ] **Step 1:** Make the text edits and renames with `git mv`.
- [ ] **Step 2:** Edit the four `.pen` files with the pencil tools, and save each one.
- [ ] **Step 3:** Run the acceptance check from *Global Constraints*, plus `git ls-files | grep -i pencraft` (expected: nothing outside `app/src/legacy`). Both must print nothing else.
- [ ] **Step 4:** `cargo test --workspace` and `cargo clippy --all-targets -- -D warnings` → PASS.
- [ ] **Step 5:** Commit: `Everything else says Quill`.

### Task 10: Checking the whole update on real machines

- [ ] **Step 1 (Mac):**
  1. Install Pencraft 0.4.2 from its release, with a key stored, a chat, a recovery folder, and `claude mcp add pencraft …`.
  2. Install the 0.5.0 image the way 0.4.2's updater would: `ditto` its hidden `Pencraft.app` over `/Applications/Pencraft.app`.
  3. Start it. Expected:
     - it relaunches as `/Applications/Quill.app`, which is visible in Finder, and `/Applications/Pencraft.app` is gone;
     - `~/.quill` holds the chats and `~/Library/Application Support/quill/config.toml` the settings;
     - the AI provider still answers, with the key now under `Quill` in Keychain Access;
     - the notice about AI apps shows once; after "Update all", `claude mcp get quill` works.
- [ ] **Step 2 (Windows):** as Task 7 Step 3, plus the same data checks under `%USERPROFILE%\.quill` and `%APPDATA%\quill`.
- [ ] **Step 3:** Sweep a folder with `.pencraft`, `.quill` and `.pen` files from 0.4.2. Expected: what Task 5 says, and each updated file opens in 0.5.0.
- [ ] **Step 4:** Write down the results in the PR.

### Task 11: Outside the code

Nothing to test here; each step has a check.

- [ ] **Step 1:** Delete the local branch `pencraft-bundle-format` (it is merged, or its work is in the old repository). Check: `git branch -a | grep -i pencraft` prints only `remotes/origin/…`, which goes away in Step 3.
- [ ] **Step 2:** After 0.5.0 is published (*Release order* 1), fill `https://github.com/AsP3X/quill.git` (created 2026-12-03, public, empty) with **one commit** that holds the 0.5.0 tree, message `Quill 0.5.0`, **without a tag**. The first tag and release there is `v0.5.1`. A `v0.5.0` tag would start the release workflow and publish a second 0.5.0. The full history stays readable in the archived `AsP3X/pencraft`.
  - Copy the release workflow's repository secrets into `AsP3X/quill` first, so that its first release later can be signed and notarised.
  - `git init` a new folder `~/Documents/Quill`;
  - copy the tree in with `git archive v0.5.0 | tar -x -C ~/Documents/Quill`;
  - commit on `master`, add `origin https://github.com/AsP3X/quill.git`, and push.
  - Check: `git log --all --format=%B | grep -ci pencraft` prints `0` in the new clone.
- [ ] **Step 3:** Work from `~/Documents/Quill` from now on; `~/Documents/Pencraft` stays as the old history, or is deleted.
  - Create the Forgejo repository `asp3x/quill` and push to it; archive `asp3x/pencraft` there.
  - Move Claude's project memory from `~/.claude/projects/-Users-niklas-Documents-Pencraft/memory/` to the folder for the new path.
- [ ] **Step 4:** Rename the signing material folder `~/Library/Application Support/Pencraft-signing` to `Quill-signing`. Update any path to it in `docs/RELEASING.md` or the user's shell profile. Check: `installer/sign-release.sh` still finds the minisign key.
- [ ] **Step 5:** In your own AI apps, run the "Update all" from Task 8, so that this machine's Claude Code reaches Quill as `quill` (its tools become `mcp__quill__*`).

### Task 12: Quill won't continue while an older version is installed

At every start, Quill looks for installed copies of the older version. While it finds one, the window shows only a prompt to remove it. The prompt has no way past it: no close, no "Not now", no Esc. The user can only remove the copies, check again, or quit Quill.

**Files:**
- Create: `app/src/legacy/leftovers.rs` (finding and removing old copies)
- Modify: `app/src/app.rs` (the gate: while it is closed, `update` draws only the prompt)
- Modify: `app/src/link.rs` (tool calls answer with an error while the gate is closed)
- Modify: `app/src/main.rs` (files handed to Quill at start wait until the gate opens)

**Interfaces:**
- Consumes: `legacy::OLD_BUNDLE` (Task 6). The old app ID `dev.pencraft.desktop` and the MSI `UpgradeCode` `8F4CDB5D-7FC3-4DF3-8A5D-7F5815112903` become constants in `legacy`.
- Produces:
  - `leftovers::Copy { at: PathBuf, how: How, running: bool }`, where `How` is one of:
    - `Bundle`: a Mac app;
    - `Uninstall { command: Vec<OsString>, admin: bool }`: a Windows install, with its own uninstaller command line;
    - `Program`: a plain program, which Quill doesn't delete.
  - `leftovers::find() -> Vec<Copy>`, which uses the pure checks below.
    - **Mac:** `mdfind "kMDItemCFBundleIdentifier == 'dev.pencraft.desktop'"`, plus `/Applications` and `~/Applications` read directly.
    - **Windows:** the uninstall entries under `HKLM` and `HKCU` (both registry views).
    - **All systems:** every PATH folder.
  - The pure checks:
    - `leftovers::is_old_bundle(info_plist: &str) -> bool`: the bundle identifier is the old app ID. The hidden `Pencraft.app` in Quill's own disk image has the new ID, so it is never counted.
    - `leftovers::counts(path: &Path, own: &Path, trash: &[PathBuf], read_only: &dyn Fn(&Path) -> bool) -> bool`: false for Quill's own bundle or program, for anything in the Trash or Recycle Bin, and for anything on a read-only volume (a mounted disk image, a Time Machine backup).
    - `leftovers::is_old_install(entry: &Entry) -> bool`, with `Entry { display_name, install_location, upgrade_code, uninstall_string }`: true for the old MSI `UpgradeCode`, or for an entry whose name or folder still has the old name. Quill's own wizard entry (same `AppId`, now named Quill) is false.
    - `leftovers::is_old_program(path: &Path) -> bool`: true when the file is called `pencraft` or `pencraft.exe` and has no `quill` / `quill.exe` beside it. That excludes Quill's own alias from Task 7.
  - `leftovers::remove(copy: &Copy) -> Result<(), String>`:
    - **Mac bundle:** first moves it into the Trash (`~/.Trash`, renamed when a file of that name is already there). If the Trash is on another volume or permission is missing, Finder deletes it instead (`osascript -e 'tell application "Finder" to delete POSIX file "…"'`), and Finder asks for an administrator's password when one is needed. Afterwards it runs `lsregister -u <old path>`, then `lsregister -f <own bundle>`, so `.quill` and `.pen` files open in Quill.
    - **Windows:** runs the entry's uninstaller and waits for it (`msiexec /x {ProductCode}`, or `unins000.exe /SILENT`); an install with `admin` brings up the system's own administrator prompt.
    - **Plain program:** `Err`, with the sentence "Delete this file yourself, then choose Check again."
    - **Running copy:** `Err("Quit the older version first.")`. Nothing is removed while it runs.
  - `app::Gate` enum: `Checking`, `Blocked(Vec<Copy>)` or `Open`.
    - `Checking` lasts until the first `find()` returns, on a thread, so the window never shows a document before the check is done.
    - `Blocked` draws only the prompt:
      - title "Remove the older version of Quill", and the sentence "Quill continues once the older version is gone. Your designs, settings and keys are already in Quill.";
      - one row per copy: its path, then **Remove** (bundle, install), or **Show in Finder** / **Show in Explorer** (plain program);
      - and, below the rows, **Check again** and **Quit Quill**.
      - No other part of the window, menu item, shortcut or command works.
      - Closing the window quits Quill. Escape does nothing.
      - After each Remove, and each time the window gets focus, `find()` runs again.
      - Removing a copy never ends the gate by itself: only a `find()` that comes back empty opens it.
  - **Tool calls** that arrive while the gate isn't `Open` answer `"Quill is waiting for an older version to be removed; the Quill window says how."`
  - **Runs that show no window** (`mcp`, `--screenshot`, `--private`) don't check, so scripts and the tool bridge keep working. A `--background` run checks when its window is first shown.

- [ ] **Step 1: Write the failing tests:**
  - `old_bundle_by_identifier`: an `Info.plist` with `dev.pencraft.desktop` → true; one with `dev.quill.desktop`, named `Pencraft.app` → false.
  - `own_trash_and_read_only_copies_do_not_count`: Quill's own bundle, `~/.Trash/Pencraft.app` and a path on a read-only volume → false; `/Applications/Pencraft.app` → true.
  - `windows_entry_old_by_upgrade_code_or_name`: the MSI `UpgradeCode` → true; `DisplayName` "Pencraft" → true; the wizard entry now named "Quill" in `…\Quill` → false.
  - `alias_beside_quill_is_not_old_program`: `C:\Q\pencraft.exe` with `C:\Q\quill.exe` → false; `C:\tools\pencraft.exe` alone → true.
  - `running_copy_is_not_removed`: `remove` on a `Copy { running: true, .. }` → `Err("Quit the older version first.")`, and the bundle is untouched.
  - `gate_opens_only_on_an_empty_find`: `Blocked` with one copy → after a `remove` that returns `Ok`, still `Blocked` until `find` returns empty, then `Open`.
  - `admin_install_says_who_can_remove_it`: a `Copy` with `Uninstall { admin: true, .. }` whose uninstaller ends with "access denied" (exit code 1603 or 5) → `Err` containing "An administrator has to remove it".
  - `tool_call_refused_while_gate_closed`: the message above, with `isError: true`.
- [ ] **Step 2:** Run → FAIL.
- [ ] **Step 3:** Implement `leftovers.rs`, then the gate in `app.rs` and the refusal in `link.rs`.
- [ ] **Step 4:** `cargo test` → PASS. Then by hand:
  - **Mac:** `Pencraft.app` 0.4.2 in `/Applications` beside `Quill.app` → the prompt appears. **Remove** puts it in the Trash and the prompt goes away. With 0.4.2 running, Remove says to quit it first.
  - **Windows:** with the 0.4.2 MSI installed, run the new setup wizard and start Quill → the prompt appears. **Remove** brings up the administrator prompt, then the MSI is gone and Quill continues.
- [ ] **Step 5:** Commit: `Quill doesn't continue until the older version is removed`.

## Release order

0. `AsP3X/quill` exists already (created 2026-12-03, empty). **No release may be published in it before step 1 is done.** Installed copies ask it first and fall back to `AsP3X/pencraft` only while it answers 404 for its latest release (`update.rs:300-309`). An earlier release there would make them skip 0.5.0.
1. Merge this work into `master` and tag `v0.5.0` in `AsP3X/pencraft`. Its workflow builds and publishes the release there, and `installer/sign-release.sh` signs it.
   - Every installed copy finds it: `AsP3X/quill` has no release, so the old repository is asked next.
2. Fill `AsP3X/quill` as a fresh start (Task 11 Step 2): one commit, no tag.
3. Every later release (0.5.1 and on) is tagged and published in `AsP3X/quill`.
   - Copies on 0.5.0 or later ask `AsP3X/quill` first and find them.
   - So do pre-0.5 copies that never installed 0.5.0. They get the hidden `Pencraft.app` from the image on a Mac, and an installer with the same `AppId` on Windows. On first start they migrate just as 0.5.0 would, because the transition code is still in those releases.
4. Give `AsP3X/pencraft`'s README one line pointing to `AsP3X/quill`, then archive the repository. Its releases stay downloadable, and the GitHub API keeps answering for them.
   - That README is in the old repository and is not part of Quill.

## Later: the cleanup release (not part of this plan)

When the transition is over, published in `AsP3X/quill`:
- `git grep "Transition (old name)"` and remove each piece;
- remove `app/src/legacy.rs` and `app/src/legacy/`, which also ends opening `.pencraft` files;
- remove `"AsP3X/pencraft"` from `REPOSITORIES`;
- remove the hidden `Pencraft.app` from the image and `pencraft.exe` from the installers;
- remove the gate of Task 12 with the rest of `legacy`;
- then follow the compiler, ISCC and WiX to what used the removed pieces, and also remove what would still
  compile without them: `Document.old_stamp` in pen-doc, the `old_clients_told` setting, the "Update files from
  older versions…" command and `Then::Sweep`, the setup wizard's task text about "older design files" (`installer/quill.iss`), and the
  transition paragraphs in `docs/RELEASING.md` and the comments about the hidden bundle in
  `installer/build-macos.sh`;
- delete this plan.

Then `git grep -i pencraft` and `git ls-files | grep -i pencraft` both print nothing.
