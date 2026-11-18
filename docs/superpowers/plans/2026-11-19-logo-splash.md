# Етап 8: «Логотип і заставка» — план реалізації

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Один знак — напівприкрите око на плитці — в exe, треї, заголовку вікна й бічній панелі; при запуску вікна — заставка, де око прокидається й «влітає» в плитку бічної панелі; заставку вимикає галочка в меню трею.

**Architecture:**
- **Креслення й іконки** — інструмент розробника `tools/icongen/` (окремий крейт поза workspace, як `vendor/`) генерує з одного шаблону SVG `.ico` для двох плиток і збільшені знімки для перевірки; `.ico` комітяться в `crates/opti-app/assets/`.
- **Логіка без Windows** — `opti-core/src/splash.rs`: кадр заставки як чиста функція часу й готовності (`frame`), рішення «показувати чи ні» (`wanted`); `settings.rs` — поле `splash`; `tray.rs` — пункт `Command::Splash`.
- **Windows** — `opti-win/src/bg.rs`: пара іконок трею й перемикання за темою панелі завдань; `opti-win/src/winicon.rs`: тема панелі завдань і `WM_SETICON` для вікна інтерфейсу.
- **Застосунок** — `opti-app`: `build.rs` вшиває іконку в exe (`windres`); `ui/eye.slint` — око з фігур `Path`; `ui/splash.slint` — заставка; `src/ui.rs` — запуск із заставкою й таймер кадрів; `main.rs` — меню трею, тема.

**Tech Stack:** Rust (workspace `crates/`), Slint 1.18 (лише програмний рендерер, `vendor/i-slint-renderer-software`), `windows-sys` 0.61, `windres` з MSYS2 (`C:\msys64\ucrt64\bin`), у `tools/icongen` — `resvg` 0.48 (уже в `Cargo.lock` як залежність Slint).

**Spec:** `docs/superpowers/specs/2026-11-19-logo-splash-design.md`.

## Global Constraints

- **Без `opacity`** будь-де в новій розмітці; анімувати лише положення, розмір, колір. Проявлення — зміною кольору чи зсувом, не прозорістю.
- **Око в UI — лише фігури `Path`** (не `Image` з SVG). Верхній контур рухається разом із повікою.
- **Креслення (поле 64 × 64):** контур `M6 33 C16 21 48 21 58 33 C48 49 16 49 6 33 Z`, обведення 5,5, з'єднання заокруглені; зіниця — коло (32, 37) r 11, видна лише всередині контуру; відблиск — коло кольору плитки (36,2; 34,2) r 3,1. Плитка — квадрат, скруглення 22 % сторони; око — центральні 72 % плитки.
- **Кольори плиток:** світла `#f4f4f5` з оком `#111112`; темна `#111112` з оком `#ffffff`. В UI — токени `Theme.invert` (плитка) і `Theme.invert-text` (око).
- **Розміри `.ico`:** 16, 24, 32, 48, 64, 256. 16 і 24 — власні спрощення (Task 1).
- **Заставка:** ≈ 1,35 с на швидкому ПК, щонайменше 0,8 с; на повільному чекає готовності. Не показується з `--tray`, при відкритті з трею чи другою копією, з `--screenshot` (крім `OPTI_SCREENSHOT_SPLASH`), при `splash: false`. Від `motion` не залежить (рішення: заставка — окремий вибір користувача).
- **Ціль старту ≤ 0,5 с** — з вимкненою заставкою.
- **Бюджет exe ≤ 14 680 064 байтів** (зараз 13 526 016).
- Корінний `icon.ico` (стара Python-версія) не чіпати й не видаляти.
- Нічого не встановлювати; `windres` уже є на цьому ПК. Шлях проєкту з кирилицею: усе, що йде в `windres`, спершу копіювати в `OUT_DIR` (ASCII).
- Тести: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`; збірка — `build3.ps1`; `CARGO_TARGET_DIR=%LOCALAPPDATA%\opti-build`.
- Живі запуски — лише з підставними `OPTI_DATA_DIR` і `OPTI_APO_DIR`; після — жодного запущеного `Opti3.exe`.

## Review Focus

1. **Вікно закрили посеред заставки** — таймер кадрів зупиняється, наступне відкриття з трею без заставки, сторінка й бічна панель на місці (без зсуву). Task 5: таймер перевіряє `window()` і зупиняється; Task 6 — жива перевірка.
2. **Друга копія чи клік у треї посеред заставки** — заставка не починається спочатку й не ламається; вікно просто виходить наперед. Task 5: `show()` не чіпає властивостей заставки; Task 6 — жива перевірка.
3. **Повільний ПК** — готовність пізніше 800 мс: смуга стоїть на 0,9, політ починається через 100 мс після готовності. Task 3: тест `slow_ready_holds_bar_and_delays_flight`.
4. **Зміна теми Opti (сонце/місяць) посеред заставки** — плитка й око міняють кольори з темою, без «чужого» кольору на краях. Task 4/5: кольори лише з токенів; Task 6 — знімок у світлій темі.
5. **Старий `settings.json` без `splash`, зламане значення `splash`** — читається як увімкнено, решта налаштувань не губиться. Task 3: тест `splash_defaults_on_and_survives_bad_value`.

---

### Task 1: Креслення знака й іконки

**Files:**
- Create: `tools/icongen/Cargo.toml` (власний `[workspace]`, залежності `resvg = "0.48"`), `tools/icongen/src/main.rs`
- Create (згенеровані, комітяться): `crates/opti-app/assets/eye-tile-light.ico`, `crates/opti-app/assets/eye-tile-dark.ico`, `docs/design/logo/eye.svg`, `docs/design/logo/preview.png`
- Modify: `crates/opti-win/src/bg.rs` (лише тест), `tools/README.md` або коментар у `main.rs` — як запускати

**Interfaces:**
- Produces: два `.ico` за шляхами вище (світла плитка — для темної панелі/теми, темна — для світлої й для exe), кожен із шістьма розмірами.

- [ ] **Step 1: Тест у `opti-win/src/bg.rs`**

```rust
#[test]
fn eye_icons_have_every_size() {
    for ico in [&include_bytes!("../../opti-app/assets/eye-tile-light.ico")[..], &include_bytes!("../../opti-app/assets/eye-tile-dark.ico")[..]] {
        assert_eq!(ico_sizes(ico), vec![16, 24, 32, 48, 64, 256]);
        for want in [16, 24, 32, 48] {
            assert!(!icon_from_ico(ico, want).is_null());
        }
    }
}
```
`fn ico_sizes(bytes: &[u8]) -> Vec<i32>` — ширини записів каталогу ICO у порядку файлу (0 → 256), поряд з `icon_from_ico`, лише `#[cfg(test)]`.

- [ ] **Step 2: Запустити — FAIL (файлів немає)**

Run: `cargo test -p opti-win eye_icons_have_every_size` → не компілюється: `include_bytes!` не знаходить файл.

- [ ] **Step 3: `tools/icongen`**

`fn svg(size: u32, tile: &str, ink: &str) -> String` — SVG плитки з оком за кресленням Global Constraints, з поправками для малих розмірів:

| розмір | обведення | відблиск | зіниця |
|---|---|---|---|
| 16 | 7,5 | немає | r 12 |
| 24 | 6,5 | r 3,6 | r 11,5 |
| ≥ 32 | 5,5 | r 3,1 | r 11 |

Растеризація — `resvg` у точний розмір (без масштабування готового растра). ICO: 256 — PNG-запис; 16–64 — 32-бітний BMP (DIB) з маскою AND. Пише обидва `.ico`, `docs/design/logo/eye.svg` (розмір 256, світла плитка) і `preview.png`: обидві плитки в кожному розмірі в натуральну величину й збільшені ×8 без згладжування, на тлі `#0b0b0c` і `#e9e9eb`.

Запуск: `cargo run --release --manifest-path tools/icongen/Cargo.toml` з `CARGO_TARGET_DIR=%LOCALAPPDATA%\opti-icongen`.

- [ ] **Step 4: Запустити тест — PASS**

Run: `cargo test -p opti-win eye_icons_have_every_size` → PASS.

- [ ] **Step 5: Коміт**

```bash
git add tools/icongen crates/opti-app/assets docs/design/logo crates/opti-win/src/bg.rs
git commit -m "Етап 8: креслення ока й іконки з усіма розмірами"
```

- [ ] **Step 6 (контролер): показати користувачу `docs/design/logo/preview.png` і дочекатися «ок» до Task 2.** Правки креслення — у `tools/icongen`, повторна генерація, новий коміт.

---

### Task 2: Іконки в треї, у вікні й у exe

**Files:**
- Create: `crates/opti-win/src/winicon.rs`, `crates/opti-app/assets/opti.rc`
- Modify: `crates/opti-win/src/lib.rs` (модуль), `crates/opti-win/src/bg.rs` (`spawn`, `Ctx`, `service_proc`, `Event`), `crates/opti-app/build.rs`, `crates/opti-app/src/main.rs` (`ICON`, `bg::spawn`, `on_event`), `crates/opti-app/src/ui.rs` (`show`)

**Interfaces:**
- Consumes: `.ico` з Task 1.
- Produces:
  - `opti_win::winicon::taskbar_light() -> bool` — `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\SystemUsesLightTheme == 1`; немає значення — `false`.
  - `opti_win::winicon::pick(light: bool, icons: [&'static [u8]; 2]) -> &'static [u8]` — `icons[0]` світла плитка (для темної панелі), `icons[1]` темна (для світлої).
  - `opti_win::winicon::apply_to_ui_windows(ico: &[u8])` — для видимих вікон верхнього рівня поточного потоку (`EnumThreadWindows(GetCurrentThreadId())`) ставить `WM_SETICON` `ICON_SMALL` (`SM_CXSMICON`) і `ICON_BIG` (`SM_CXICON`), іконки — з `.ico` точного розміру; попередні свої іконки звільняє.
  - `bg::spawn(icons: [&'static [u8]; 2], tooltip, on_event, menu)`; новий `Event::ThemeChanged` — на `WM_SETTINGCHANGE` з `lParam` = `"ImmersiveColorSet"` служба сама міняє значок трею (`NIM_MODIFY`) і шле цю подію.
  - `bg::icon_from_ico` стає `pub` (для `winicon`).

- [ ] **Step 1: Тести в `winicon.rs`**

```rust
#[test]
fn pick_takes_light_tile_for_dark_taskbar() {
    let icons: [&'static [u8]; 2] = [b"light", b"dark"];
    assert_eq!(pick(false, icons), b"light");
    assert_eq!(pick(true, icons), b"dark");
}
#[test]
fn taskbar_light_answers_quickly() {
    let t = std::time::Instant::now();
    let _ = taskbar_light();
    assert!(t.elapsed() < std::time::Duration::from_millis(200));
}
```

- [ ] **Step 2: Запустити — FAIL** (`cargo test -p opti-win winicon` → модуля немає).

- [ ] **Step 3: Реалізувати `winicon.rs` і зміни `bg.rs`** за Interfaces; `Ctx.icon` → `Cell<HICON>` і `icons: [&'static [u8]; 2]`; при зміні теми старий `HICON` знищується після `NIM_MODIFY`.

- [ ] **Step 4: exe-ресурс.** `assets/opti.rc`: `1 ICON "eye-tile-dark.ico"`. `build.rs`: скопіювати `opti.rc` і `eye-tile-dark.ico` в `OUT_DIR`, запустити `windres` (спершу `windres`, далі `x86_64-w64-mingw32-windres` з `PATH`) з `--input opti.rc --output opti-res.o --output-format=coff` у `OUT_DIR`, далі `cargo:rustc-link-arg-bins=<OUT_DIR>/opti-res.o`; `cargo:rerun-if-changed` на обидва файли. Немає `windres` — `panic!` з текстом «потрібен windres з MSYS2 (C:\msys64\ucrt64\bin) у PATH».

- [ ] **Step 5: Підключити.** `main.rs`: `const ICONS: [&[u8]; 2] = [include_bytes!("../assets/eye-tile-light.ico"), include_bytes!("../assets/eye-tile-dark.ico")];` замість `ICON`; `bg::spawn(ICONS, …)`; `Event::ThemeChanged` → `slint::invoke_from_event_loop(ui::apply_icon)`. `ui.rs`: `pub fn apply_icon()` = `winicon::apply_to_ui_windows(winicon::pick(winicon::taskbar_light(), ICONS))`, виклик у кінці `show()` після `ui.show()`.

- [ ] **Step 6: Перевірка.** `cargo test --workspace`, clippy — PASS. `build3.ps1` — збірка проходить на шляху з кирилицею. `(Get-Item Opti3.exe)` — у Провіднику іконка-око: перевірити `[System.Drawing.Icon]::ExtractAssociatedIcon('D:\Своє\Opti\Opti3.exe')` → зберегти в PNG, на ньому око (не стандартна іконка).

- [ ] **Step 7: Коміт** — `git commit -m "Етап 8: око в треї, у вікні й в exe; іконка за темою панелі завдань"`.

---

### Task 3: Ядро заставки, налаштування й пункт меню трею

**Files:**
- Create: `crates/opti-core/src/splash.rs`
- Modify: `crates/opti-core/src/lib.rs`, `crates/opti-core/src/settings.rs`, `crates/opti-core/src/tray.rs`, `crates/opti-app/src/state.rs` (`tray_menu`), `crates/opti-app/src/main.rs` (`on_event`), `data/locales/uk.json`, `data/locales/en.json`

**Interfaces:**
- Produces:
  - `pub struct Frame { pub open: f32, pub bar: f32, pub fly: f32, pub intro: f32, pub done: bool }` (усе 0..=1).
  - `pub fn frame(elapsed_ms: u32, ready_at_ms: Option<u32>) -> Frame`.
  - `pub fn wanted(tray: bool, screenshot: bool, setting: bool) -> bool` = `!tray && !screenshot && setting`.
  - Сталі (pub): `LID_FROM = 150`, `LID_MS = 500`, `BAR_MS = 800`, `MIN_FLY_AT = 800`, `AFTER_READY = 100`, `FLY_MS = 450`, `INTRO_DELAY = 100`, `INTRO_MS = 450`.
  - `Settings.splash: bool` (типово `true`).
  - `tray::Command::Splash` з id `7`; `tray::menu(…, splash: bool)` — останній параметр; пункт `Splash` (з `checked = splash`) стоїть одразу перед `Open`, з роздільником перед ним.

Часова шкала (`fly_at = max(MIN_FLY_AT, ready_at + AFTER_READY)`, поки `ready_at == None` — польоту немає):
- `open` = ease-out-cubic від 0 до 1 на `[LID_FROM, LID_FROM + LID_MS]`;
- `bar` = `min(elapsed / BAR_MS, 1)`, але не більше `0.9`, поки `ready_at` немає або `elapsed < ready_at`;
- `fly` = ease-in-out-cubic на `[fly_at, fly_at + FLY_MS]`;
- `intro` = ease-out-cubic на `[fly_at + INTRO_DELAY, fly_at + INTRO_DELAY + INTRO_MS]`;
- `done` — `elapsed >= fly_at + INTRO_DELAY + INTRO_MS`.

- [ ] **Step 1: Тести (`splash.rs`, `settings.rs`, `tray.rs`)**

```rust
#[test]
fn fast_pc_takes_about_1350_ms() {
    let f = frame(0, Some(60));
    assert_eq!((f.open, f.bar, f.fly, f.intro, f.done), (0.0, 0.0, 0.0, 0.0, false));
    assert_eq!(frame(650, Some(60)).open, 1.0);
    assert_eq!(frame(800, Some(60)).bar, 1.0);
    assert_eq!(frame(800, Some(60)).fly, 0.0);
    assert_eq!(frame(1250, Some(60)).fly, 1.0);
    assert!(!frame(1349, Some(60)).done);
    let end = frame(1350, Some(60));
    assert!(end.done && end.intro == 1.0);
}
#[test]
fn slow_ready_holds_bar_and_delays_flight() {
    assert_eq!(frame(2000, None).bar, 0.9);
    assert_eq!(frame(2000, None).fly, 0.0);
    assert!(!frame(9000, None).done);
    assert_eq!(frame(2100, Some(2000)).fly, 0.0);
    assert!(frame(2200, Some(2000)).fly > 0.0);
    assert!(frame(2650, Some(2000)).done);
}
#[test]
fn frames_never_go_backwards() { /* для ready 60 і 2000: open, bar, fly, intro неспадні з кроком 10 мс до done */ }
#[test]
fn splash_only_on_a_real_window_start() {
    assert!(wanted(false, false, true));
    assert!(!wanted(true, false, true) && !wanted(false, true, true) && !wanted(false, false, false));
}
// settings.rs
#[test]
fn splash_defaults_on_and_survives_bad_value() {
    let s: Settings = serde_json::from_str(r#"{ "theme": "light" }"#).expect("читається");
    assert!(s.splash);
    let s: Settings = serde_json::from_str(r#"{ "theme": "light", "splash": "так" }"#).expect("читається");
    assert!(s.splash && s.theme == "light");
}
// tray.rs
#[test]
fn splash_item_sits_before_open() { /* menu(.., splash: true): …, None, Some(Splash) checked, Some(Open), Some(Quit); Command::from_id(7) == Some(Splash) */ }
```
Зламане значення `splash` — через `deserialize_with` за зразком `lenient_motion`.

- [ ] **Step 2: Запустити — FAIL** (`cargo test -p opti-core splash`).

- [ ] **Step 3: Реалізувати** за Interfaces; оновити наявні виклики `tray::menu` у тестах `tray.rs` і в `state.rs::tray_menu` (`self.settings().splash`), підпис пункту — `i18n::t("tray.splash")`: uk «Заставка при запуску», en «Splash on start». `main.rs::on_event`: `Some(Command::Splash) => app.update_settings(|s| s.splash = !s.splash)`.

- [ ] **Step 4: Запустити тести — PASS** (`cargo test --workspace`, clippy).

- [ ] **Step 5: Коміт** — `git commit -m "Етап 8: часова шкала заставки, налаштування splash і пункт у меню трею"`.

---

### Task 4: Око в розмітці й у бічній панелі

**Files:**
- Create: `crates/opti-app/ui/eye.slint`
- Modify: `crates/opti-app/ui/main.slint` (плитка `Rail`), `crates/opti-app/src/ui.rs` (тест знімка, якщо є тести знімків; інакше — лише перевірка нижче)

**Interfaces:**
- Produces: `export component Eye inherits Rectangle { in property <length> size; in property <float> open: 1; in property <color> ink; in property <color> paper; }` — квадрат `size` × `size` без власного фону; малює око за кресленням у полі 64 × 64 на весь `size`: зіниця й відблиск, «поза оком» кольором `paper` (верхня й нижня частини), контур `ink` з обведенням `size * 5.5 / 64`. `open` 0 — заплющене (верхній контур і край повіки збігаються з нижнім контуром), 1 — напівприкрите; контрольні точки верхнього контуру й краю повіки по y: `21 + (1 − open) · 28`.

Плитка `Rail`: `Eye { size: 18px; ink: Theme.invert-text; paper: Theme.invert; }` замість `Image zap.svg`; `zap.svg` лишається (його бере `play.slint`).

- [ ] **Step 1: Реалізувати `Eye` і підставити в `Rail`.**

- [ ] **Step 2: Перевірка знімками.** `Opti3.exe --page home --screenshot <png>` з підставними теками в темній і світлій темі (`settings.json` `{"theme":"light"}`); вирізати плитку, збільшити ×8 без згладжування: краї гладкі, око читається, кольори — лише `invert`/`invert-text`. Стани `open` 0 і проміжні перевіряє Task 5 (кадри 0 і 400 мс).

- [ ] **Step 3: Коміт** — `git commit -m "Етап 8: око з фігур Path у бічній панелі"`.

---

### Task 5: Заставка у вікні

**Files:**
- Create: `crates/opti-app/ui/splash.slint`
- Modify: `crates/opti-app/ui/main.slint` (`Shell`, `MainWindow`, `Rail`), `crates/opti-app/src/ui.rs` (`launch`, таймер, `screenshot`), `crates/opti-app/src/main.rs` (виклик `launch`)

**Interfaces:**
- Consumes: `splash::{frame, wanted, Frame}`, `Settings.splash` (Task 3); `Eye` (Task 4).
- Produces:
  - `Shell`: `in property <bool> splash: false; in property <float> splash-open: 1; in property <float> splash-bar: 1; in property <float> splash-fly: 1; in property <float> splash-intro: 1;`.
  - `ui::launch(splash: bool)` — будує вікно, при `splash` ставить властивості з `frame(0, None)` **до** `show()`, викликає `show()`, запам'ятовує `ready_at` = мс від старту заставки після `show()`, запускає `slint::Timer` 16 мс: кожен тік — `frame(elapsed, Some(ready_at))` у `Shell`; `done` або `window() == None` → `splash = false`, усі чотири = 1, таймер зупинено й звільнено.
  - `OPTI_SCREENSHOT_SPLASH=<мс>` у `ui::screenshot` — знімок кадру `frame(мс, Some(0))` з `splash = true`.

Розкладка (усе в логічних px, від лівого верхнього кута вікна; бічна панель не залежить від ширини вікна):
- Плитка панелі: `x = y = 12 + 10 = 22`, розмір 40, око 18 (`Theme`-незалежні сталі з `main.slint` — винести в `Theme` як `rail-tile-x`, `rail-tile-size`, `rail-eye-size`, щоб `Rail` і заставка брали одне й те саме).
- Велика плитка: 96 px по центру вікна, на 24 px вище центру; око — 72 % плитки; `Theme.invert` / `Theme.invert-text`.
- Політ: положення, розмір плитки (96 → 40) й ока (69 → 18) — лінійна інтерполяція за `splash-fly`; скруглення — 22 % поточного розміру плитки до 12 px наприкінці.
- «Opti» (`Theme.text`, 22 px, 600) і смуга (ширина 160, висота 3, трек `Theme.track`, заповнення `Theme.text`, ширина заповнення `160 · splash-bar`) під плиткою; за `splash-fly` зсуваються вниз на `Theme.window-height / 2`.
- Тло заставки — `Theme.bg` на весь вікно, поки `splash-fly == 0`; далі прозоре (лише перемикання кольору фону, не `opacity`).
- Бічна панель: обгортка з `x: -(1 − splash-intro) · 80px`; сторінки: обгортка з `y: (1 − splash-intro) · Theme.window-height / 3`. Без заставки `splash-intro = 1` — зсуву немає.
- Власна плитка `Rail` не малюється, поки `Shell.splash` (її місце займає летюча).
- `if Shell.splash : Splash { }` — після кінця заставки елементів немає.

- [ ] **Step 1: Розмітка `splash.slint` і зміни `main.slint`.**
- [ ] **Step 2: `ui::launch`, таймер, `OPTI_SCREENSHOT_SPLASH`; `main.rs`: замість `ui::show()` — `ui::launch(splash::wanted(tray, screenshot.is_some(), app.settings().splash))` (гілка `--tray` лишається як є; `ui::show()` з трею — без змін).**
- [ ] **Step 3: Перевірка знімками.** `OPTI_SCREENSHOT_SPLASH` = 0, 400, 650, 1000, 1150, 1300, 1350 у темній і світлій темі: на 0 — заплющене око й порожня смуга; 650 — напівприкрите; 1000–1300 — плитка між центром і панеллю, сторінка зсунута; 1350 — вигляд збігається з `--screenshot` без заставки (попіксельне порівняння: відмінності допустимі лише в межах плитки панелі й не більше 1 px згладжування по краю). Збільшені ×4 вирізки плитки на кожному кадрі — гладкі краї.
- [ ] **Step 4: Тести й clippy — PASS; `build3.ps1` — PASS.**
- [ ] **Step 5: Коміт** — `git commit -m "Етап 8: заставка — око прокидається й влітає в бічну панель"`.

---

### Task 6 (контролер): живі перевірки, заміри, документація

**Files:**
- Modify: `docs/rewrite-plan.md` (розділ 8 рядок 8, розділ 14 — новий підрозділ «Етап 8: логотип і заставка»), пам'ять `opti-rewrite-goals.md`

- [ ] **Step 1: Живий запуск** `Opti3.exe` з підставними теками: 25+ кадрів вікна кожні ~50 мс з початку; збільшені вирізки — гладкі краї на кожному; політ закінчується точно в плитці панелі.
- [ ] **Step 2: Review Focus 1–2:** закрити вікно посеред заставки → відкрити з трею: без заставки, без зсуву; посеред заставки клікнути значок трею і запустити другу копію — заставка не ламається.
- [ ] **Step 3: Меню трею:** галочка знімається → наступний запуск без заставки (`settings.json` має `"splash": false`); старт до робочого вікна ≤ 0,5 с (як 13.11.2026 — 59 мс).
- [ ] **Step 4: Заміри:** тривалість заставки (0,8–1,5 с), процесор за заставку, процесор і пам'ять через 10 с після неї (як без заставки ± 1 МБ), розмір exe ≤ 14 680 064.
- [ ] **Step 5: Іконки:** трей і заголовок/панель завдань на темній панелі (поточна тема ПК); світлу тему панелі вживу не перемикати — це налаштування користувача (у «Не перевірено вживу»).
- [ ] **Step 6: Документація й пам'ять, коміт.**
