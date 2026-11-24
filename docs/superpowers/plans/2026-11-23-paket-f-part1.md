# Пакет F, частина 1 — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Icon follows the Opti theme (tray, window, user shortcuts); «Живе» graph ≤ 3 % of a core; graph lines keep their pair across re-sorts; nav-rail tooltips; a lighter «Використати» button.

**Architecture:** Existing Rust + Slint 1.18 app (Opti 3). Windows calls in `opti-win` (new `shortcut.rs`, changes in `bg.rs`, `winicon.rs`), wiring in `opti-app` (`main.rs`, `ui.rs`, `netgraph.rs`), markup in `ui/*.slint`. One new `windows` crate feature (`Win32_UI_Shell`), no new crates.

**Tech Stack:** Rust (workspace `crates/opti-core`, `opti-win`, `opti-app`), Slint 1.18 software renderer, `windows` 0.62 (COM), `windows-sys` 0.61, GNU toolchain via `build3.ps1`.

**Spec:** `docs/superpowers/specs/2026-11-23-paket-f-part1-design.md`

Spec item 4 (TLS reuse test) needs no code: `opti-win/src/http.rs` test `one_client_reuses_one_connection` (commit `2d9ad35`) already proves one `Client` sends sequential requests over one connection; TLS rides on that connection. Task 5 only strikes the item in the plan.

## Global Constraints

- Build and verify with `pwsh -NoProfile -File .\build3.ps1` (tests, clippy `-D warnings`, release build; `CARGO_TARGET_DIR=%LOCALAPPDATA%\opti-build`). The repo path contains Cyrillic: use pwsh and the Edit tool, not sed.
- Live runs: fake `OPTI_DATA_DIR` and `OPTI_APO_DIR` in `%TEMP%`; close Opti only with `<worktree>\Opti3.exe --quit`; never kill processes; afterwards no `Opti*` process is left.
- Never touch: the real Equalizer APO config, the taskbar theme, this PC's network settings, **the user's real shortcuts** (tests use a temp dir with their own `.lnk`; the live check uses one test shortcut on the desktop that is deleted afterwards).
- Slint: no `opacity`; dim with `Theme` colours; `animation-tick()` only inside the Live `if`; no Timer that ticks while idle; button/tooltip widths do not depend on changing numbers.
- `app.settings()` returns a `MutexGuard`: read values into a separate `let`, never as a temporary inside a call that reaches the UI, state or `bg`.
- UI strings in both `data/locales/uk.json` and `en.json`. Code comments in English, even where existing comments are in Ukrainian.
- exe ≤ 14 MB (14 680 064 bytes). Report the size after each task that builds.
- Each finished item is struck in `docs/rewrite-plan.md` 8.1 (`~~…~~ — зроблено <date>`) in the same task.
- Commits: Ukrainian messages in repo style («Пакет F: …»), ending with the `Co-Authored-By` line; no push, no merge.

## Review Focus

1. **Shortcut that points elsewhere or is broken** (target missing, not a `.lnk`, unreadable): left untouched, no error to the user, scan continues. Test `retheme_skips_foreign_and_broken_links` (Task 2).
2. **Shortcut already right**: not rewritten (no file write, no shell notify) — otherwise every start rewrites every shortcut. Test `retheme_leaves_correct_links_alone` (Task 2).
3. **Theme toggled fast several times**: the last theme wins for tray, window and shortcuts; shortcut scans never run on the UI thread. Test `latest_request_wins` (Task 2).
4. **Graph: a server disappears from the middle of the list**: rows after it keep their pair (no 250 ms slide between different pairs). Test `arrange_drops_gone_rows_in_place` (Task 3).
5. **Off motion level** (`motion == 0`) and «Переходи»: unchanged behaviour after the Live optimisation; nothing ticks when Live is off or the window is hidden. Checked in Task 4 step 5.

---

### Task 1: Window and tray icon follow the Opti theme

**Files:**
- Modify: `crates/opti-win/src/winicon.rs` (`pick` → `for_theme`, remove `taskbar_light` and its test)
- Modify: `crates/opti-win/src/bg.rs` (initial theme in `spawn`, `Handle::set_light`, drop the `ImmersiveColorSet` branch and `Event::ThemeChanged`)
- Modify: `crates/opti-app/src/main.rs:147,200-202`, `crates/opti-app/src/ui.rs:247-249,350-352,708-711`
- Modify: `crates/opti-app/assets/opti.rc`, `crates/opti-app/build.rs` (copy both `.ico` into `OUT_DIR`)

**Interfaces:**
- Produces: `opti_win::winicon::for_theme(light: bool, icons: [&'static [u8]; 2]) -> &'static [u8]` — `icons` is `[light tile, dark tile]` (order of `ICONS` in `main.rs`); `light == true` → light tile.
- Produces: `opti_win::bg::spawn(icons, light: bool, tooltip, on_event, menu)`; `bg::Handle::set_light(&self, light: bool)` — swaps the tray icon from any thread (post a new `WM_SET_ICON = WM_APP + 6`; the service thread builds the `HICON`, `NIM_MODIFY`, destroys the old one).
- Produces: `opti_app::ui::apply_icon()` keeps its name and now reads the Opti theme; new `fn light_theme() -> bool` in `ui.rs` (`settings().theme == "light"`, separate `let`).
- Produces: exe resources `1 ICON eye-tile-dark.ico`, `2 ICON eye-tile-light.ico` — shortcut `IconLocation` index `-1` (dark) / `-2` (light), used by Task 2.

- [ ] **Step 1: Failing test** in `winicon.rs`, replacing `pick_takes_light_tile_for_dark_taskbar` and `taskbar_light_answers_quickly`:

```rust
#[test]
fn light_theme_takes_light_tile() {
    let icons: [&'static [u8]; 2] = [b"light", b"dark"];
    assert_eq!(for_theme(true, icons), b"light");
    assert_eq!(for_theme(false, icons), b"dark");
}
```

- [ ] **Step 2:** `cargo test -p opti-win light_theme_takes_light_tile` (with `CARGO_TARGET_DIR` set) → FAIL, `for_theme` not found.
- [ ] **Step 3:** Implement `for_theme`; delete `pick` and `taskbar_light` (no other users after this task). In `bg.rs`: `spawn` takes `light`, keeps it in `Shared` (`light: bool`); `tray_icon_for_theme` uses `for_theme(shared.light, icons)`; remove `is_immersive_color_set`, the `WM_SETTINGCHANGE` arm and `Event::ThemeChanged`; add `set_light` + `WM_SET_ICON` arm (same swap code as the removed arm). Update the `spawn` doc comment («значок у треї — за темою Opti»).
- [ ] **Step 4:** Wire it: `main.rs` reads `let light = app.settings().theme == "light";` before `bg::spawn(ICONS, light, …)`; remove the `Event::ThemeChanged` arm. `ui.rs`: `apply_icon` → `winicon::apply_to_ui_windows(winicon::for_theme(light_theme(), crate::ICONS))`; in `on_toggle_theme` after `update_settings`: read `let light = light_theme();`, call `apply_icon()`, then `app.bg()`-handle `.set_light(light)` (use the existing accessor for `self.bg`; add `pub fn set_tray_light(&self, light: bool)` on the app state if there is none). Resources: `opti.rc` gets `2 ICON "eye-tile-light.ico"`; `build.rs` copies both `.ico` and has `rerun-if-changed` for both.
- [ ] **Step 5:** `cargo test -p opti-win -p opti-app` → PASS; `build3.ps1` → green; report exe size (expected ≈ +64 KB).
- [ ] **Step 6: Live check:** start `Opti3.exe` with fake data dirs in dark theme → tray, window and taskbar button show the dark tile; click the theme button → all three switch to the light tile without restart; `--quit`, start again → light tile at once. Screenshot the tray area ×4 before/after (memory «Якість картинки UI»).
- [ ] **Step 7: Commit** «Пакет F: значок трею й вікна за темою Opti».

### Task 2: User shortcuts follow the Opti theme

**Files:**
- Create: `crates/opti-win/src/shortcut.rs` (+ `pub mod shortcut;` in `lib.rs`)
- Modify: `crates/opti-win/Cargo.toml` (`windows` features: add `Win32_UI_Shell`)
- Modify: `crates/opti-app/src/ui.rs` (theme toggle), `crates/opti-app/src/main.rs` (start)

**Interfaces:**
- Consumes: resource ids from Task 1 (`-1` dark, `-2` light); `ui::light_theme()`.
- Produces:
  - `pub fn user_dirs() -> Vec<PathBuf>` — Desktop (`SHGetKnownFolderPath(FOLDERID_Desktop)`), `%APPDATA%\Microsoft\Windows\Start Menu`, `%APPDATA%\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar`; missing dirs are skipped.
  - `pub fn retheme(dirs: &[PathBuf], exe: &Path, light: bool) -> usize` — walks each dir recursively, only `*.lnk` (case-insensitive extension); for links whose target equals `exe` (case-insensitive, after normalising `/`→`\`), sets `IconLocation` to `<exe>,-2` (light) or `<exe>,-1` (dark) and saves — only if the current location differs. After each saved link: `SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, path)`. Returns the number of links changed. Initialises COM (`CoInitializeEx`, apartment-threaded) for the calling thread and uninitialises if it did. All errors on one link are swallowed for that link.
  - `pub fn retheme_in_background(light: bool)` — runs `retheme(&user_dirs(), &current_exe, light)` on a worker thread named `opti-shortcuts`. Requests that arrive while one runs collapse: at most one run in flight plus one pending, and the pending one uses the latest `light` value (a `Mutex<Option<bool>>` slot + `AtomicBool` running flag).

- [ ] **Step 1: Failing tests** in `shortcut.rs` (`#[cfg(test)]` helper `make_link(path, target)` creates a `.lnk` via `IShellLinkW`/`IPersistFile`; helper `icon_of(path) -> (String, i32)` reads it back; all in a fresh `%TEMP%\opti-lnk-test-<pid>-<n>` dir removed at the end):
  - `retheme_sets_icon_for_links_to_exe`: dir with `a.lnk` → exe, `sub\b.lnk` → exe with upper-cased path; `retheme(&[dir], exe, true) == 2`; both `icon_of(..).1 == -2`; then `retheme(.., false) == 2`, both `-1`.
  - `retheme_leaves_correct_links_alone`: after one `retheme(.., true)`, record each file's modified time; second `retheme(.., true) == 0` and modified times unchanged.
  - `retheme_skips_foreign_and_broken_links`: `other.lnk` → `C:\Windows\notepad.exe`, `broken.lnk` containing the bytes `b"not a link"`, `note.txt`; `retheme(.., true) == 0`; `other.lnk` icon unchanged; no panic.
  - `latest_request_wins`: drive the collapse logic through a pure helper `fn next_request(slot: &Mutex<Option<bool>>) -> Option<bool>` + `fn put_request(slot, light)`; put `true`, `false`, `true` → `next_request == Some(true)` then `None`.
  - The exe in tests is a copy-free stand-in path: any existing file, e.g. `std::env::current_exe()`.
- [ ] **Step 2:** `cargo test -p opti-win shortcut` → FAIL (module missing).
- [ ] **Step 3:** Implement `shortcut.rs` with `windows` COM (`CoCreateInstance(&ShellLink, …)` → `IShellLinkW` `GetPath`/`GetIconLocation`/`SetIconLocation`, cast to `IPersistFile` `Load(STGM_READWRITE)`/`Save(None, true)`); `SHChangeNotify` from `windows-sys` `Win32_UI_Shell` (already enabled there).
- [ ] **Step 4:** `cargo test -p opti-win shortcut` → PASS.
- [ ] **Step 5:** Wire: `on_toggle_theme` calls `shortcut::retheme_in_background(light)` after Task 1's icon calls; `main.rs` calls it once at start with the current theme (separate `let`), also for `--tray` starts. `build3.ps1` → green; report exe size.
- [ ] **Step 6: Live check:** create `%USERPROFILE%\Desktop\Opti-test.lnk` → worktree `Opti3.exe`; start Opti (dark) → the shortcut shows the dark tile; toggle theme → light tile within ~2 s (if Explorer does not refresh, try `SHCNE_ASSOCCHANGED` once per run after changes and report which worked); `--quit`; delete `Opti-test.lnk`. Do not pin anything to the taskbar or Start.
- [ ] **Step 7:** Strike in 8.1 «Нові побажання» the icon item (`~~…~~ — зроблено <date>`: трей, вікно й ярлики користувача; значок exe лишається темним). Commit «Пакет F: ярлики Opti міняють значок разом із темою».

### Task 3: Graph rows keep their identity across re-sorts

**Files:**
- Modify: `crates/opti-app/src/netgraph.rs` (`State`, `view`, `fill`, `sync_rows` callers)

**Interfaces:**
- Produces (private, in `netgraph.rs`):
  - `fn arrange<K: PartialEq>(prev: &[K], now: &[K]) -> (Vec<usize>, Vec<usize>)` → `(gone, row_of)`: `gone` — positions in `prev` whose key is not in `now`, **descending**; `row_of[i]` — the model row for `now[i]`: surviving keys keep their relative order from `prev` (rows `0..survivors`), new keys follow in `now` order.
  - `fn sync_keyed<T: Clone + PartialEq + 'static>(model: &Rc<VecModel<T>>, gone: &[usize], rows: Vec<T>)` — `model.remove(p)` for each `p` in `gone` (already descending), then `sync_rows(model, rows)`.
  - `State` keeps the previous keys: `rows: (Vec<String>, Vec<ServerKey>, Vec<(String, ServerKey)>)` for apps, servers, links.
  - `view(g, app_row: &[usize], server_row: &[usize], link_row: &[usize]) -> View` — places each node/link at its row; `GraphLink.app/server` and `GraphNode.peers` bits use **row** positions; `y`, `y1`, `y2` still come from `centers()` by rank in `g` (so a node whose rank changes slides 250 ms in «Переходи» and its lines follow it).

- [ ] **Step 1: Failing tests:**

```rust
#[test]
fn arrange_keeps_survivors_and_appends_new() {
    let (gone, row_of) = arrange(&["a", "b", "c"], &["c", "d", "a"]);
    assert_eq!(gone, vec![1]);
    assert_eq!(row_of, vec![1, 2, 0]); // c → row 1, d → new row 2, a → row 0
}

#[test]
fn arrange_drops_gone_rows_in_place() {
    let (gone, row_of) = arrange(&["a", "b", "c", "d"], &["a", "c", "d"]);
    assert_eq!(gone, vec![1]);
    assert_eq!(row_of, vec![0, 1, 2]);
}

#[test]
fn links_follow_their_pair_after_resort() {
    // Graph A: apps [x, y], servers [s, t] (ServerKey::Name), links x→s (app 0, server 0), y→t (1, 1).
    // Graph B: the same, but apps re-sorted [y, x] → links y→t (0, 1), x→s (1, 0).
    // Rows from A: apps [x, y], links [(x,s), (y,t)]. Arrange B against them, build `view(B, …)`:
    let c = centers(2);
    // assert_eq!(v.apps[0].label, "x");            // x keeps row 0
    // assert_eq!(v.links[0].app, 0);               // link row 0 is still x→s, pointing at x's row
    // assert_eq!(v.links[0].server, 0);
    // assert_eq!(v.links[0].y1, c[1]);             // x is now ranked second, so its line ends there
    // assert_eq!(v.apps[0].peers, 0b01);           // x's row still links to s's row
}
```

The commented asserts are the required ones; build graphs A/B with the `Graph`/`AppNode`/`ServerNode`/`Link` fields from `opti-core/src/net/graph.rs`. Test the pure path (`arrange` + `view`), not the Slint models.
- [ ] **Step 2:** `cargo test -p opti-app arrange links_follow` → FAIL.
- [ ] **Step 3:** Implement `arrange`, `sync_keyed`, the row-aware `view`, and in `fill`: compute keys from `s.graph` (app `key`, server `key`, link `(app key, server key)`), `arrange` against `State.rows`, store the new keys in row order, `sync_keyed` each model, then the existing `bind` set-model logic. `load_sample` / screenshot paths go through the same `fill`.
- [ ] **Step 4:** `cargo test -p opti-app netgraph` → PASS (old tests included).
- [ ] **Step 5:** `build3.ps1` → green. Live: «Мережа», motion «Переходи»; open/close a browser tab to re-sort apps → pills slide, lines stay attached to their pills; no line jumps between pairs. Hover still highlights the right peers.
- [ ] **Step 6:** Strike «після перестановки вузлів лінія може 250 мс «перетікати»…» in 8.1. Commit «Пакет F: лінії графа тримаються своєї пари».

### Task 4: «Живе» ≤ 3 % of one core under steady traffic

**Files:**
- Modify: `crates/opti-app/ui/netgraph.slint` (`Link`, the dots `Path`), possibly `crates/opti-app/src/netgraph.rs` (`dot_points`, `DOT_STEP`)
- Create (scratchpad, not committed): measurement script

**Interfaces:**
- Consumes: Task 3's models (no interface change).

- [ ] **Step 1: Measurement script** (scratchpad, pwsh): start worktree `Opti3.exe` with fake data dirs and `"motion": "live"` in its `settings.json`, open «Мережа» (Ctrl+9 via VK codes — memory «Тестування вікна на цьому ПК»), start a steady download ≈ 240 KB/s (`curl.exe --limit-rate 240k -o NUL https://speed.cloudflare.com/__down?bytes=500000000`), wait 10 s, sample `(Get-Process Opti3).TotalProcessorTime` over 30 s → % of one core; record the number of lines with dots. Run 3 times, report median. `--quit` at the end, stop curl.
- [ ] **Step 2: Baseline** on the current build → expect ≈ 10–12 %.
- [ ] **Step 3: Reduce**, re-measuring after each change, stop when the median ≤ 3 %: (a) cap the dot phase to a fixed frame rate — derive `phase` from `animation-tick()` quantised to 1/24 s steps so frames between steps produce no change and no redraw; (b) if still above, narrow what is redrawn (one `Path` per link only around the dots, or fewer dots via larger `DOT_STEP`); (c) if still above, report numbers and options instead of degrading further. Motion must still look continuous at 100 % scale (compare 2-s screen recordings or frame-by-frame screenshots before/after).
- [ ] **Step 4:** `cargo test -p opti-app` → PASS; `build3.ps1` → green.
- [ ] **Step 5:** With Live: CPU result recorded. With «Переходи» and «Вимкнено»: idle CPU of the «Мережа» page unchanged vs baseline (±0.5 %), no dots, no ticking; window minimised → 0 %.
- [ ] **Step 6:** Update 8.1 item «"Живе" за сталого трафіку…» with the before/after numbers (strike if ≤ 3 %). Commit «Пакет F: «Живе» на графі дешевше».

### Task 5: Nav-rail tooltips and the «Використати» button

**Files:**
- Modify: `crates/opti-app/ui/main.slint` (`NavButton`, `Rail`, window root), `crates/opti-app/ui/net.slint:294-300`
- Modify: `data/locales/uk.json`, `data/locales/en.json`
- Modify: `docs/rewrite-plan.md` (8.1)

**Interfaces:**
- Produces: locale keys `nav.home`, `nav.sound`, `nav.play`, `nav.clean`, `nav.tweaks`, `nav.startup`, `nav.procs`, `nav.disk`, `nav.net`, `nav.health`. Values uk: Головна, Звук, Ігри й сцени, Очищення, Оптимізація, Автозапуск, Процеси, Диск, Мережа, Стан ПК; en: Home, Sound, Games & scenes, Cleanup, Optimization, Startup, Processes, Disk, Network, PC health. If a page already shows a heading with a different word, use the page's word and say so in the report.
- Produces: `Shell` gets `in-out property <string> nav-hover` (page id under the cursor, `""` when none) and `in-out property <length> nav-hover-y` (centre of that button in window coordinates).

- [ ] **Step 1:** `NavButton`: replace dead `tip` with `key: string` (`"Ctrl+1"` … `"Ctrl+0"`, matching the Ctrl+N handler order at `main.slint:203-215`); on `touch.has-hover` set `Shell.nav-hover`/`nav-hover-y`, clear on leave. At window root (after the main `HorizontalLayout`, so it draws over pages): `TipDelay { inside: Shell.nav-hover != ""; }` and `if delay.open : Tip { title: Tr.t("nav." + Shell.nav-hover); detail: <key of that page>; x: <rail right edge + 8px>; y: clamp(nav-hover-y − height/2, 0, window height − height); }`. Tooltip text follows the language toggle (it reads `Tr.t`).
- [ ] **Step 2:** `net.slint` «Використати» `PillButton`: `width: 150px;`, remove `primary: !Net.busy;`.
- [ ] **Step 3:** Locale keys in both files. `cargo test --workspace` → PASS (locale parity tests included); `build3.ps1` → green.
- [ ] **Step 4: Screenshots** (`--screenshot` and a live window): rail with a tooltip on «Звук» in dark and light, uk and en; DNS card with «Використати» in both themes; zoom ×4 for crisp text/edges. Live: hover a rail icon → tooltip after ~0.5 s, moving to another icon switches immediately, leaving hides it; tooltip is not clipped by the rail or the window.
- [ ] **Step 5:** Strike in 8.1: `NavButton.tip` item; in section 14 «кнопки «Використати» візуально важкі» and «повторне використання TLS не покрито тестом» (`— зроблено <date>`; TLS: «тест `one_client_reuses_one_connection`, 2d9ad35»). Commit «Пакет F: підказки на бічній панелі, легша кнопка «Використати»».

### Task 6: Final verification

- [ ] **Step 1:** `build3.ps1` → green; exe size ≤ 14 680 064 bytes, reported.
- [ ] **Step 2:** Live smoke with fake data dirs: start, toggle theme twice, open every page via Ctrl+1…0, hover rail icons, «Мережа» in Live for 30 s, close to tray, reopen from tray, `--quit`; no `Opti*` process left; tray memory after the window closes ≤ 10 MB.
- [ ] **Step 3:** Section 14 of `docs/rewrite-plan.md`: one dated paragraph «Пакет F, частина 1» — what changed, the CPU numbers, what was checked live and what was not (pinned taskbar shortcut and Start menu were not pinned on this PC — say so). Commit.
