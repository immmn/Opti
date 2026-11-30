# Етап 9 «Вигляд і теми» — Implementation Plan

> **Note (30.11.2026):** the "sample" shape (`shape`) and the `DotMeter` indicators (`color`) were removed after implementation. For what is in the program, see `docs/rewrite-plan.md`, section 14, "Етап 9".

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Six themes (standard, olive, beige, pastel, glass, islands) × light/dark as data; two shape variants for comparison; rail ↔ expanded menu; dot meters instead of fill bars; an «Вигляд» page (theme, mode, reset, shape, menu, motion, language, splash) opened from the bottom of the rail instead of «UA/EN».

**Architecture:** Palettes live in `data/themes.json` (embedded with `include_str!`), parsed and checked in `opti-core/src/themes.rs`. Slint gets `export struct Palette` in `ui/theme.slint`; `Theme` keeps every existing token name as `out property` computed from `in property <Palette> p`, so pages do not change. `opti-app/src/ui.rs` sets `Theme.p` in `fill`. New page `ui/appearance.slint` + `src/appearancepage.rs`. No new crates.

**Tech Stack:** Rust workspace (`crates/opti-core`, `opti-win`, `opti-app`), Slint 1.18 software renderer (vendored `i-slint-renderer-software`, `i-slint-backend-winit`), serde_json, GNU toolchain via `build3.ps1`.

**Spec:** `docs/superpowers/specs/2026-11-24-stage9-appearance-design.md` (approved by the user 24.11.2026).

## Global Constraints

- Build and verify with `pwsh -NoProfile -File .\build3.ps1` (tests, clippy `-D warnings`, release build; `CARGO_TARGET_DIR=%LOCALAPPDATA%\opti-build`). The repo path contains Cyrillic: use the Edit/Write tools, not sed; scripts with backslashes go into files via Write, not heredocs.
- Screenshots: `Opti3.exe --screenshot <file.png> --page <id>` with a fake `OPTI_DATA_DIR` in `%TEMP%` whose `settings.json` is written with `[IO.File]::WriteAllText` (no BOM — a BOM makes Opti silently use defaults). `OPTI_SCREENSHOT_SIZE=<w>x<h>` for other window sizes. Screenshot files go outside the scratchpad if a dialog must open them.
- Live runs: fake `OPTI_DATA_DIR`; close Opti only with `Opti3.exe --quit`; never kill processes; never move the user's mouse (no hover imitation — use `OPTI_SCREENSHOT_NAV` / new env switches); afterwards no `Opti*` test process is left.
- Slint: no `opacity` (software renderer draws such layers without anti-aliasing); dim with `Theme` colours; translucency only as alpha inside a colour; `animation-tick()` only inside the Live `if`; no Timer that ticks while idle; widths of buttons/chips/tiles do not depend on names or changing numbers.
- `app.settings()` returns a `MutexGuard`: read values into a separate `let`, never as a temporary inside a call that reaches the UI, state or `bg`.
- UI strings in both `data/locales/uk.json` and `en.json`. Code comments in English, even where existing comments are in Ukrainian.
- exe ≤ 15 MB (15 728 640 bytes); now 14 999 552. Report the size after each task that builds. If a task would cross the budget, stop and report instead of trimming features.
- Standard theme must stay pixel-identical to today (Task 2 proves it); any visual change to the standard theme is a regression unless a task says otherwise (Tasks 5–6 change the rail and the bars on purpose).
- Commits: Ukrainian messages in repo style («Етап 9: …»), ending with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; commit only own files (`cargo fmt --all` reformats foreign files — run `cargo fmt` on touched crates and stage only touched files); no push, no merge.

## Review Focus

1. **Readability:** every palette passes the contrast test (Task 1), including translucent cards composited over the background and each light spot.
2. **No jumps:** switching theme, mode or shape changes no element size or position (overlay of screenshot pairs, Task 4 step 6). Dot count depends on width, never on value (Task 6 test).
3. **Standard theme unchanged** after Task 2 (byte-equal PNGs before/after on 4 pages × 2 modes).
4. **Idle cost:** 0 % CPU when idle in every theme; tray memory unchanged; «Живе» on the network graph in the glass theme ≤ standard + 1 p.p. (median of 5 runs, steady traffic — see memory notes on measuring).
5. **Settings robustness:** unknown/broken `palette`, `shape`, `nav_expanded` load as defaults, the rest of `settings.json` survives.

---

### Task 1: Palettes as data (core)

**Files:**
- Create: `data/themes.json`, `crates/opti-core/src/themes.rs`
- Modify: `crates/opti-core/src/lib.rs` (module), `crates/opti-core/src/settings.rs` (`palette`, `shape`, `nav_expanded`)

**Interfaces (produced):**
- `opti_core::themes::Palette` — `#[derive(Deserialize, Clone, Debug, PartialEq)]`, one `String` field per token in `#rrggbb` or `#rrggbbaa`, kebab-case JSON keys equal to the Slint token names: `bg`, `bg-2`, `spot1`…`spot3` (each `{ "color", "x", "y", "size" }`, fractions of the window), `card`, `raised`, `hover`, `track`, `knob`, `border`, `outline`, `text`, `text-2`, `text-3`, `invert`, `invert-text`, `disabled-fill`, `disabled-knob`, `ring-1`…`ring-3`, `ring-lit`, `ok`, `bad`, `warn`, `rail`, `rail-text`, `rail-text-2`, `rail-active`, `radius`, `control-radius`, `outlined-controls`, `shadow`, `bevel`. Numbers in px are `f32`; flags `bool`.
- `pub const THEMES: [&str; 6] = ["standard", "olive", "beige", "pastel", "glass", "islands"];`
- `pub fn palette(id: &str, dark: bool) -> Palette` — unknown id → standard. Parsed once (`OnceLock`).
- `pub fn contrast(fg: Rgba, bg: Rgba) -> f32` (WCAG 2.x) and `fn over(top: Rgba, under: Rgba) -> Rgba` (alpha compositing) — `pub(crate)` unless the app needs them.
- Settings: `pub palette: String` (default `"standard"`), `pub shape: Shape` (`enum Shape { Standard, Sample }`, lowercase, default `Standard`, lenient), `pub nav_expanded: bool` (default `false`, lenient). Same lenient pattern as `lenient_graph_lines` / `lenient_splash`.

- [ ] **Step 1: Failing tests** in `themes.rs`:
  - `every_theme_has_light_and_dark` — all 6 ids × 2 parse with every field present (serde `deny_unknown_fields` on `Palette`, no `default`).
  - `standard_matches_current_tokens` — `palette("standard", true/false)` equals today's values from `ui/theme.slint` (copy them into the test literally), `bg-2 == bg`, spots transparent, `radius 18`, `outlined-controls false`, `shadow false`, `rail* ==` card/text/text-2/raised.
  - `text_is_readable` — for each palette: `text`, `text-2`, `text-3` ≥ 4.5:1 on `over(card, bg)`, `over(card, bg-2)` and `over(card, over(spotN, bg))` for each visible spot; `invert-text` on `invert` ≥ 4.5; `rail-text` and `rail-text-2` on `over(rail, bg)` ≥ 4.5.
  - `unknown_theme_is_standard`.
  - In `settings.rs`: `appearance_fields_are_lenient` — `{"theme":"light","palette":5,"shape":"round","nav_expanded":"yes"}` loads with defaults for the three and `theme == "light"`; round-trip of non-default values.
- [ ] **Step 2:** `cargo test -p opti-core themes` → FAIL (module missing).
- [ ] **Step 3:** Write `data/themes.json` with all 12 palettes. Standard = today's values. Other themes start from the spec's colour notes (olive: graphite-green + light-green accent; beige: warm with a light spot, black accent, dark = «coffee»; pastel: pink/lilac/mint spots, navy accent; glass: grey bg, light cards, dark rail capsule (`rail` near-black, `rail-text` white); islands: light bg + black cards, radius 28, dark = black bg + near-black cards). Glass themes use translucent `card` (alpha ~0xB0–0xD0) and a light translucent `border`. Tune until `text_is_readable` passes.
- [ ] **Step 4:** Implement `themes.rs` and the settings fields. `cargo test -p opti-core` → PASS.
- [ ] **Step 5: Commit** «Етап 9: палітри тем як дані».

### Task 2: Slint takes the palette from Rust

**Files:**
- Modify: `crates/opti-app/ui/theme.slint` (`export struct Palette`, `in property <Palette> p` with the standard dark default, every existing token → `p.<token>`; new outs `bg-2`, `spot*`, `rail*`, `control-radius`, `outlined-controls`, `shadow`, `bevel`), `crates/opti-app/ui/main.slint` (export `Palette`), `crates/opti-app/src/ui.rs` (`fill`: build the Slint `Palette` from `themes::palette(&settings.palette, dark)`), `crates/opti-app/ui/main.slint` `Rail` uses `rail*` tokens (identical values for standard).

**Interfaces:**
- Consumes: `themes::palette`, `Settings::palette`.
- Produces: Slint `Theme.p`; helper `fn slint_palette(p: &themes::Palette) -> ui::Palette` in `ui.rs` (colour parsing `#rrggbb[aa]` → `slint::Color`; px → `f32` lengths).

- [ ] **Step 1: Baseline screenshots** before any change: Home, Sound, Disk, Play in dark and light (8 PNGs, fixed `OPTI_DATA_DIR`, same window size).
- [ ] **Step 2:** Implement. `Theme.dark` stays an `in-out` bool set as today (icons, `Tip`).
- [ ] **Step 3:** `build3.ps1` → green. Retake the 8 screenshots and compare bytes (PowerShell `Get-FileHash`): all equal. If not equal, find the token that differs — do not accept «looks the same».
- [ ] **Step 4:** Temporary check: set `"palette":"olive"` in the fake `settings.json`, screenshot Home dark/light — colours change everywhere, nothing breaks. (Keep the PNGs for the review, do not commit them.)
- [ ] **Step 5: Commit** «Етап 9: тема бере палітру з даних».

### Task 3: «Вигляд» page

**Files:**
- Create: `crates/opti-app/ui/appearance.slint`, `crates/opti-app/src/appearancepage.rs`, `crates/opti-app/ui/icons/palette.svg` (Lucide `palette`, ISC — keep the licence comment like other icons)
- Modify: `crates/opti-core/src/nav.rs` (`PAGES` gains `"appearance"` at the end — not a rail list item; tests), `crates/opti-app/src/main.rs` (`--page appearance` in the help text), `crates/opti-app/src/ui.rs` (`enter`, callbacks), `crates/opti-app/ui/main.slint` (bottom of the rail: palette `IconButton`-like nav button with active state replaces «UA/EN»; page `if`; tooltip «Вигляд»), `data/locales/*.json`

**Interfaces:**
- Slint global `Appearance`: `in property <[ThemeTile]> tiles` (`ThemeTile { id: string, name: string, bg: color, rail: color, card: color, card-2: color, accent: color }` — the tile draws a mini window from these), `in property <string> palette`, `in property <bool> dark`, `in property <string> shape` (`"standard"|"sample"`), `in property <bool> expanded`, `in property <string> motion` (`"auto"|"off"|"transitions"|"live"`), `in property <string> motion-note`, `in property <string> lang`, `in property <bool> splash`; callbacks `pick-theme(string)`, `set-dark(bool)`, `reset()`, `set-shape(string)`, `set-expanded(bool)`, `set-motion(string)`, `set-lang(string)`, `set-splash(bool)`.
- `reset()` → `palette = "standard"`, `shape = Standard`, `nav_expanded = false` (mode and language untouched).
- `set-motion("auto")` stores `motion = None`.
- Tiles show the palette in the **current** mode.

- [ ] **Step 1: Failing tests:** `nav::appearance_page_exists` (`resolve("appearance", false) == Some("appearance")`, it is the last element); `appearancepage` unit test for the motion mapping (`"auto"` ↔ `None`, unknown → `None`).
- [ ] **Step 2:** Page layout (cards on the standard grid, nothing on the bare background): «Тема» (6 tiles in a fixed-width grid + «Світла / Темна» `TabPill` pair + «Повернути стандартну»), «Форма», «Меню», «Анімації» (4 pills + one-line note), «Мова», «Заставка при запуску» (`Toggle`). The tray menu's splash item and this toggle are the same setting — after a tray toggle the page shows the new value on next `fill`.
- [ ] **Step 3:** Wiring: every callback → `app.update_settings(...)` then `refresh()`. Theme/mode change also runs what `on_toggle_theme` runs today (`apply_icon`, `set_tray_light`, `shortcut::retheme_in_background`) — extract it into one function used by both. Language → same code as `on_toggle_language` (extract). Motion → pages that read `effective_motion` (`diskpage`, `netgraph`) take the new level on their next fill; call `refresh()` so the network graph re-reads it.
- [ ] **Step 4:** Remove the «UA/EN» button; the theme sun/moon button stays. Esc on the page does nothing special.
- [ ] **Step 5:** `build3.ps1` → green; screenshots of «Вигляд» (standard dark/light uk, olive light en) at 980×680 and 1280×800 — no clipping; report exe size.
- [ ] **Step 6: Commit** «Етап 9: сторінка «Вигляд»».

### Task 4: Backdrop, glass, shadow and the «sample» shape

**Files:**
- Create: `crates/opti-app/ui/shadow.png` (64×64, soft rounded shadow, ≤ 3 KB; generate with a small script in `tools/` like `tools/icongen` or by hand — keep the generator if one is written)
- Modify: `crates/opti-app/ui/main.slint` (backdrop: linear gradient `bg → bg-2` + 3 radial-gradient spots behind the layout, sized/positioned by window fractions; drawn only when the palette has them), `crates/opti-app/ui/widgets.slint` (`Card`: optional shadow image behind, optional bevel line; `PillButton`, `Chip`, `TabPill`, `IconButton outlined`, `CheckBox`: when `Theme.outlined-controls` — transparent fill + 1 px `Theme.outline` border drawn inside, same size; radius from `Theme.control-radius` where the shape differs), `crates/opti-app/ui/theme.slint` (`Theme.shape-sample: bool` set from Rust; outs that pick shape values: e.g. `outlined-controls: shape-sample && p.outlined-controls`), `crates/opti-app/src/ui.rs` (set `shape-sample`), `data/themes.json` (shape values per theme)

- [ ] **Step 1:** Backdrop + translucent cards + shadow. Check the software renderer draws gradients/spots with smooth edges (zoomed screenshots ×4, memory «Якість картинки UI»).
- [ ] **Step 2:** Shape variants. `shape: standard` → every theme uses the YouTube-style fill-only controls and the theme radius; `shape: sample` → per-theme values from JSON (olive outlined secondary controls; beige/pastel pill controls with shadow; glass bevel; islands radius 28).
- [ ] **Step 3: Measurements** (median of 5, Release build): idle CPU in glass/pastel = 0 %; tray memory after closing the window equal to standard (±0.2 MB); «Живе» on the network graph, glass vs standard, steady traffic; time of a theme switch (one frame).
- [ ] **Step 4:** If a gradient/spot costs too much during partial redraws, replace that theme's spots with fewer/larger ones — report numbers either way.
- [ ] **Step 5:** `build3.ps1` → green; exe size.
- [ ] **Step 6: Stability check:** for each theme, screenshots in both shapes (same page, same size): element boxes identical — overlay the pair (difference image via a small script) and confirm differences are only colours/corners/borders, no shifted text baselines.
- [ ] **Step 7: Commit** «Етап 9: тло, «скло» й форма за зразками».

### Task 5: Rail ↔ expanded menu

**Files:**
- Modify: `crates/opti-app/ui/main.slint` (`Rail` gets `expanded` width 60 → 208 px; eye tile becomes the toggle with a tooltip «Розгорнути меню / Згорнути меню»; expanded rows: icon + name + dim `Ctrl+N`; active row = accent «pill» (`Theme.invert`/`invert-text`, in the glass rail — `rail-active`); thin separators between groups home/sound/play | clean/tweaks/startup | procs/disk/net/health | apps/display; bottom: palette + sun/moon), `crates/opti-app/src/ui.rs` (`Shell.nav-expanded`, `Shell.toggle-nav()`; save `nav_expanded`), `data/locales/*.json`
- Window ≥ 1180 px: the menu takes layout width (page narrower). Narrower: the rail keeps 60 px in the layout and the expanded menu floats over the page (z above, shadow image, card background), closes on section click or click outside (a full-window `TouchArea` behind it) and on Esc.
- Motion: width animates 200 ms (`ease-out`) only when `effective_motion != Off`; otherwise instant. If page reflow during the animation stutters (check frame times with the existing renderer stats or by eye at 980 and 1280 px), switch the docked case to «page width changes once at the end».

- [ ] **Step 1:** Implement collapsed/expanded/floating; tooltips off when expanded.
- [ ] **Step 2:** Screen check: 980×680 (floating), 1280×800 (docked), both themes standard + glass; the 680 px window fits 12 rows + bottom buttons without overlap (same 40–48 px step as now).
- [ ] **Step 3:** `OPTI_SCREENSHOT_NAV_EXPANDED=1` env for screenshots (no mouse). `build3.ps1` → green; exe size.
- [ ] **Step 4: Commit** «Етап 9: бічна панель розгортається в меню».

### Task 6: Dot meters

**Files:**
- Modify: `crates/opti-app/ui/widgets.slint` (`export component DotMeter`), `crates/opti-app/ui/home.slint` (~463 drive bar, ~584 score parts), `crates/opti-app/ui/clean.slint` (~260 drive used/after), `crates/opti-app/ui/tweaks.slint` (~258 applied/recommended)

**Interfaces:**
- `DotMeter { in property <float> value; in property <float> value-2: -1; in property <color> color: Theme.text; in property <color> color-2: Theme.warn; in property <length> dot: 8px; in property <length> gap: 5px; }` — `n = floor((width + gap) / (dot + gap))`; dot i is `color` if `i < round(value × n)`, else `color-2` if `value-2 ≥ 0 && i < round(value-2 × n)`, else `Theme.track`. Height = `dot`. Model built with a `for i in n` repeater; with motion ≠ Off fills change colour with a 150 ms `animate background`.
- Clean: `value = drive-used-after` (text), `value-2 = drive-used` (warn — what will be freed).
- Score parts keep their state colours (`text` / `warn` / `bad`); sizes: home drive `dot 8px`, score parts `dot 5px gap 4px`, clean `dot 10px`, tweaks `dot 6px`.

- [ ] **Step 1:** Slint test is impractical — add a pure Rust helper only if the count/fill logic ends up in Rust; otherwise verify with screenshots at three widths (980/1120/1440) and values 0, 0.5, 1 via existing screenshot data.
- [ ] **Step 2:** Replace the four bars; keep `Clean.progress`, splash bar and list share bars as bars.
- [ ] **Step 3:** `build3.ps1` → green; screenshots Home/Clean/Tweaks in standard dark/light and islands light; exe size.
- [ ] **Step 4: Commit** «Етап 9: крапкові індикатори».

### Task 7: Comparison pack and docs

**Files:**
- Create: comparison screenshots in `%TEMP%\opti-stage9\` (not committed) and a short index `compare.md` there
- Modify: `docs/rewrite-plan.md` (row 9 in section 8; 7.5 p. 9 and p. 14 status; section 14 entry «Етап 9»; 8.1 — leftovers and «Не перевірено вживу»), `docs/design/themes/README.md` (final notes)

- [ ] **Step 1:** Screenshot matrix: 6 themes × light/dark × shape standard/sample — Home, Sound, Disk, Net, «Вигляд» at 1120×720; plus all 13 pages for standard and glass; expanded menu at 980 and 1280.
- [ ] **Step 2:** Review every image zoomed (edges, text sharpness, contrast in the glass themes over spots). Fix what is wrong in the responsible task's files, rebuild, re-shoot.
- [ ] **Step 3:** Docs as listed; the shape decision is recorded as «чекає рішення користувача».
- [ ] **Step 4:** Final `build3.ps1` → green; exe size; no `Opti*` test process left.
- [ ] **Step 5: Commit** «Етап 9: знімки й записи в плані».

### After the plan (with the user)

Show the comparison pack (pairs per theme, standard vs sample shape, with measurements). The user picks; then remove the losing variant (or keep it as a switch on «Вигляд» if the user wants), update docs, commit «Етап 9: форма — <рішення>». Merge into `main` only on the user's word; before a fast-forward in `D:\Своє\Opti`, remove the untracked copies of the two new sample images there (identical copies are in the branch).
