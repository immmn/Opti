# Етап 5б, частина 1: «Звук» без Equalizer APO і клавіші сцен — план реалізації

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Без Equalizer APO розділу «Звук» і всього звукового немає (замість нього — підказка «Завантажити»), після встановлення він з'являється без перезапуску; кожній сцені можна дати глобальну комбінацію клавіш.

**Architecture:** Рішення «що показувати» — чисті функції в `opti-core` (`nav::resolve`, `tray::menu` з прапорцем `sound`, `hotkey::same`), програма (`opti-app`) лише підставляє `engine().is_some()`. Наявність рушія перевіряється без фонового опитування: при показі вікна, при кожному перемальовуванні (`ui::fill`), при відкритті меню трея; зміна стану перереєстровує клавіші й перезапускає стеження. Клавіші сцен реєструє та сама фонова служба (`RegisterHotKey`), ідентифікатори `100 + номер сцени`.

**Tech Stack:** Rust (workspace `crates/`), Slint 1.18 (`crates/opti-app/ui/*.slint`), `windows-sys`.

**Spec:** `docs/rewrite-plan.md` — розділ 7.5, п. 10 («Звук без Equalizer APO — розділу немає»), рядок 5б у розділі 8; «гарячі клавіші для сцен» — залишок Етапу 5 у розділі 14 («Ще не зроблено з Етапу 5»).

## Global Constraints

- Коментарі в коді й тексти інтерфейсу — українською; кожен ключ перекладу — і в `data/locales/uk.json`, і в `data/locales/en.json` (тест `i18n::tests::both_dictionaries_have_the_same_keys`).
- Без опитування: жодних таймерів і потоків, що періодично перевіряють рушій. Перевірка — лише в моменти: показ вікна, `ui::fill`, відкриття меню трея.
- У розмітці не використовувати `opacity`; приглушене — кольорами `Theme.text-3` / `Theme.disabled-*`.
- Ширина кнопок і чипів не залежить від тексту, що змінюється (назва пресета, комбінація).
- Тести запускати лише з підставними теками: `OPTI_APO_DIR` і `OPTI_DATA_DIR` на тимчасові теки (інакше програма знайде справжній Equalizer APO через реєстр). `OPTI_APO_DIR` на неіснуючу теку = «рушія немає».
- Збірка: `CARGO_TARGET_DIR=%LOCALAPPDATA%\opti-build` (лінкер MinGW не вміє шлях із «Своє»). Перевірка кожної задачі: `cargo test --workspace` і `cargo clippy --workspace --all-targets -- -D warnings`.
- `cargo fmt --all` переформатовує сторонні файли — комітити лише свої зміни.
- Комміти — українською, з рядком `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Rulings (вирішено під час планування)

- Нумерація Ctrl+1…6 не зсувається: Ctrl+2 — завжди «Звук»; без рушія нічого не робить. Так клавіші не міняють сенс від стану ПК.
- `--page sound` і будь-який перехід на «sound» без рушія відкривають Головну.
- Порада Головної «немає рушія» більше не веде в розділ (його нема), а відкриває сторінку завантаження: рядок поради з `page: "download-apo"`, обробник `Home.open-page` відкриває `apo::DOWNLOAD_URL`.
- Без рушія в меню трея лишаються сцени, «Відкрити», «Вийти»; заголовок пристрою не показується.
- Звукові клавіші (наступний / попередній / обхід / A/B) реєструються лише за наявності рушія. Клавіші сцен — завжди, незалежно від перемикача «Гарячі клавіші» на сторінці «Звук» (сторінки може не бути, а сцена міняє й живлення).
- Комбінація сцени — частина чернетки редактора сцени, зберігається кнопкою «Зберегти»; повтор перевіряється одразу після введення проти звукових комбінацій і збережених комбінацій інших сцен.
- Клавіші сцен: не більше 16 (`MAX_SCENE_HOTKEYS`), ідентифікатори `HOTKEY_SCENE_BASE = 100` … `115`.

## Review Focus

1. **Рушій зник** (Equalizer APO видалили, поки Opti відкрита на сторінці «Звук»): наступне перемальовування переводить на Головну, клавіші знято, трей без звуку — без паніки. Тест у задачі 2 (`resolve` для «sound» без рушія) + жива перевірка в задачі 6.
2. **`--preset <id>` без рушія:** як і раніше повертає код 1, нічого не пише (не має створювати теку чи файли). Покрито наявною поведінкою `Failure::NoEngine`; перевірити вживу в задачі 6.
3. **Сцена зі звуком без рушія** (кліком, клавішею, програмою): живлення змінюється, звук мовчки пропускається, сцена вважається увімкненою. Перевірити вживу в задачі 6.
4. **Комбінація сцени збігається зі звуковою або з комбінацією іншої сцени** — відмова з `keys.err.duplicate`. Тест у задачі 4 (`hotkey::same`) і перевірка в задачі 5.
5. **Комбінацію вже зайнято іншою програмою** (`RegisterHotKey` повернув false) — сцена працює кліком, у редакторі видно, що клавіша не спрацює. Задача 5.

---

### Task 1: Ядро — сторінки без рушія, меню трея без звуку, порада

**Files:**
- Create: `crates/opti-core/src/nav.rs`
- Modify: `crates/opti-core/src/lib.rs` (додати `pub mod nav;`)
- Modify: `crates/opti-core/src/tray.rs` (`menu` + тести)
- Modify: `crates/opti-core/src/system/advice.rs` (`Advice::page` + тест `warnings_come_before_information`)

**Interfaces:**
- Produces: `opti_core::nav::PAGES: [&str; 6]` = `["home", "sound", "play", "clean", "tweaks", "startup"]`;
  `opti_core::nav::resolve(requested: &str, sound: bool) -> Option<&'static str>`;
  `opti_core::tray::menu(favorites: &[String], current: Option<&str>, scenes: &[String], active_scene: Option<&str>, can_compare: bool, sound: bool) -> Vec<Entry>` (новий останній параметр);
  `Advice::NoSoundEngine.page() == None`.

- [ ] **Step 1: Тести `nav`** (у `nav.rs`, `#[cfg(test)]`):

```rust
assert_eq!(resolve("sound", true), Some("sound"));
assert_eq!(resolve("sound", false), Some("home"));
assert_eq!(resolve("play", false), Some("play"));
assert_eq!(resolve("bogus", true), None);
```

- [ ] **Step 2: Тести меню без звуку** (у `tray.rs`; наявні виклики `menu(...)` у тестах доповнити `true`):

```rust
// fn without_sound_engine_only_scenes_open_and_quit_remain()
let e = menu(&ids(&["a", "b"]), Some("a"), &ids(&["game"]), None, true, false);
assert_eq!(commands(&e), vec![Some(Command::Scene(0)), None, Some(Command::Open), Some(Command::Quit)]);
// fn without_sound_engine_and_scenes_only_open_and_quit_remain()
let e = menu(&ids(&["a"]), None, &[], None, false, false);
assert_eq!(commands(&e), vec![Some(Command::Open), Some(Command::Quit)]);
```

- [ ] **Step 3: Тест поради:** у `warnings_come_before_information` замінити `assert_eq!(r[1].page(), Some("sound"))` на `assert_eq!(r[1].page(), None)`.
- [ ] **Step 4:** `cargo test -p opti-core` — нові тести падають (немає `nav`, у `menu` 5 параметрів, `page()` = `Some("sound")`).
- [ ] **Step 5: Реалізувати** `nav.rs` (+ `pub mod nav;`), параметр `sound` у `tray::menu` (без звуку — лише блок сцен із роздільником і `Open`, `Quit`), `Advice::NoSoundEngine` → `None` у `page()`. Оновити doc-коментар `menu`.
- [ ] **Step 6:** `cargo test -p opti-core` — усе зелене. Компіляція `opti-app` зламається на виклику `tray::menu` — у цьому ж коміті передати `true` у `crates/opti-app/src/state.rs` (`tray_menu`), щоб `cargo test --workspace` і clippy були зелені.
- [ ] **Step 7: Commit** `Ядро: сторінки й меню трея без Equalizer APO`.

### Task 2: Програма — розділ «Звук», трей і клавіші залежать від рушія

**Files:**
- Modify: `crates/opti-app/src/state.rs` (`App::sound_available`, `register_hotkeys`, `tray_menu`)
- Modify: `crates/opti-app/src/ui.rs` (`PAGES` → `nav`, `set_start_page`, `open_page`, `show`, `fill`, обробник `Home.open-page`)
- Modify: `crates/opti-app/src/home.rs` (рядок поради `NoSoundEngine` → `page: "download-apo"`)
- Modify: `crates/opti-app/ui/main.slint` (`Shell.sound-available`, кнопка «Звук» лише за наявності)
- Modify: `crates/opti-app/src/main.rs` (doc-коментар `--page`: без рушія `sound` відкриває Головну)
- Modify: `data/locales/uk.json`, `data/locales/en.json` (`advice.no_engine`)

**Interfaces:**
- Consumes: `nav::resolve`, `nav::PAGES`, `tray::menu(..., sound)` з задачі 1.
- Produces: `App::sound_available(&self) -> bool` — `self.engine().is_some()`; якщо значення змінилося з минулого виклику (поле `engine_seen: AtomicBool`, початкове — стан при `state::init`), викликає `self.register_hotkeys()` і `crate::play::sync_watcher()`.
  Викликається з потоку інтерфейсу (`fill`) і з потоку фонової служби (`tray_menu` під час відкриття меню). `register_hotkeys` іде через `SendMessageW`, який із потоку служби виконується напряму, — це безпечно; але не тримати жодних `Mutex`-замків `App` під час виклику `register_hotkeys` / `sync_watcher` (`tray_menu` викликає `play::active_scene()` — перевірку рушія робити до неї).
  `pub const DOWNLOAD_APO: &str = "download-apo";` у `ui.rs` (використовує `home.rs`).
  Slint: `Shell.sound-available: in property <bool>` (типово `true`).

- [ ] **Step 1:** `ui.rs` — `set_start_page`/`open_page`/`show` зберігають у `PAGE` результат `nav::resolve(page, state::app().sound_available())`; невідома сторінка — ігнорується, як зараз. Локальний масив `PAGES` прибрати.
- [ ] **Step 2:** `fill` на початку: `let sound = app.sound_available(); ui.global::<Shell>().set_sound_available(sound);` якщо `!sound && page() == "sound"` — `PAGE` = «home», `Shell.page` = «home», `home::watch(true)`.
- [ ] **Step 3:** `main.slint` — `if Shell.sound-available : NavButton { …sound… }`; коментар про Ctrl+1…6: нумерація стала, Ctrl+2 без рушія нічого не відкриває.
- [ ] **Step 4:** `register_hotkeys` — звукові комбінації реєструються лише якщо `sound.hotkeys_enabled && self.engine().is_some()`. `tray_menu` — `let sound = self.sound_available();` передати в `tray::menu`; заголовок пристрою — лише якщо `sound` і є закріплені.
- [ ] **Step 5:** порада: `home.rs` для `Advice::NoSoundEngine` ставить `page: DOWNLOAD_APO`; `ui.rs` `home_global.on_open_page(|page| if page == DOWNLOAD_APO { system::open(apo::DOWNLOAD_URL) } else { open_page(&page) })`. Тексти: uk `"Завантажте Equalizer APO — з'явиться розділ «Звук»"`, en `"Download Equalizer APO to get the Sound section"`.
- [ ] **Step 6:** `cargo test --workspace`, clippy — зелені. Знімки (exe з `build3.ps1 -NoTests`):
  `OPTI_APO_DIR=<неіснуюча тека> Opti3.exe --screenshot no-engine-home.png --page sound` — Головна, у бічній панелі немає «Звуку», порада з «Завантажити»; з `OPTI_APO_DIR=<наявна підставна тека>` — «Звук» є. Знімки — у scratchpad, не в репозиторій.
- [ ] **Step 7: Commit** `Звук: без Equalizer APO розділу немає; трей і клавіші — теж`.

### Task 3: «Ігри та сцени» без рушія

**Files:**
- Modify: `crates/opti-app/ui/play.slint` (`Play.sound-available`, `Play.download-engine()`, картка-підказка, приховані рядки звуку)
- Modify: `crates/opti-app/src/playpage.rs` (заповнення `sound-available`, `SceneTile.sound` = `""` без рушія, обробник `download-engine`)
- Modify: `crates/opti-app/src/play.rs` (`sync_watcher`: правила «Звук за програмами» потребують рушія)
- Modify: `data/locales/uk.json`, `data/locales/en.json` (`auto.no_engine`)

**Interfaces:**
- Consumes: `App::sound_available()` з задачі 2.
- Produces: Slint `Play.sound-available: in property <bool>` (типово `true`), `callback download-engine()`.

- [ ] **Step 1:** `play.slint` — новий `component EngineHintCard inherits Card`: заголовок `Tr.t("auto.title")`, текст `Tr.t("auto.no_engine")`, кнопка `Tr.t("engine.install")` → `Play.download-engine()`. У `PlayPage`: `if Play.sound-available : AutoCard { vertical-stretch: 1; }` і `if !Play.sound-available : EngineHintCard { vertical-stretch: 1; }`.
- [ ] **Step 2:** рядок «Звук» у `GameModeCard` (Text `play.opt.sound` + Chip `game-sound`) і пара «Звук» (Text `play.edit.sound` + Chip `edit-sound`) у `SceneEditor` — лише `if Play.sound-available`. У `SceneCard`: порожній `item.sound` не показує ні тексту, ні роздільника.
- [ ] **Step 3:** `playpage.rs` — `set_sound_available(app.sound_available())`; без рушія `SceneTile.sound = ""`; `on_download_engine(|| system::open(apo::DOWNLOAD_URL))`. Тексти: uk `"Завантажте Equalizer APO — з'явиться розділ «Звук», і програми зможуть вмикати свій пресет"`, en `"Download Equalizer APO to get the Sound section and per-app presets"`.
- [ ] **Step 4:** `play::sync_watcher` — умова правил: `settings.auto.enabled && !settings.auto.rules.is_empty() && state::app().engine().is_some()`.
- [ ] **Step 5:** тести, clippy — зелені. Знімок `--page play` без рушія і з рушієм у 980×640 (`OPTI_SCREENSHOT_SIZE=980x640`): картка-підказка на місці «Звуку за програмами», в «Ігровому режимі» немає рядка звуку, нічого не обрізано.
- [ ] **Step 6: Commit** `Ігри та сцени: без Equalizer APO — підказка замість звуку`.

### Task 4: Ядро — комбінація для сцени

**Files:**
- Modify: `crates/opti-core/src/play/scenes.rs` (поле `Scene::hotkey`)
- Modify: `crates/opti-core/src/hotkey.rs` (`same`)

**Interfaces:**
- Produces: `Scene.hotkey: Option<String>` з `#[serde(default, skip_serializing_if = "Option::is_none")]` (текст комбінації у форматі `hotkey::parse`, напр. `"ctrl+alt+1"`);
  `opti_core::hotkey::same(a: &str, b: &str) -> bool` — обидві розбираються `parse` і мають однакові `(modifiers, vk)`; якщо хоч одна не розбирається — `false`.

- [ ] **Step 1: Тести:**

```rust
// hotkey.rs
assert!(same("ctrl+alt+1", "Ctrl+Alt+1"));
assert!(!same("ctrl+alt+1", "ctrl+alt+2"));
assert!(!same("bad", "bad"));
// scenes.rs: стара сцена без поля читається з hotkey == None,
// а сцена без комбінації не пише "hotkey" у JSON
let s: Scene = serde_json::from_str(r#"{"id":"game"}"#).unwrap();
assert_eq!(s.hotkey, None);
assert!(!serde_json::to_string(&s).unwrap().contains("hotkey"));
```

- [ ] **Step 2:** `cargo test -p opti-core` — падає (немає `same`, поля).
- [ ] **Step 3:** реалізувати; `scenes::defaults()` — `hotkey: None`; замінити в `state.rs::set_hotkey` інлайнову перевірку повтору на `hotkey::same` (поведінка та сама).
- [ ] **Step 4:** тести, clippy — зелені.
- [ ] **Step 5: Commit** `Ядро: комбінація клавіш для сцени`.

### Task 5: Клавіші сцен у програмі

**Files:**
- Create: `crates/opti-app/src/keycapture.rs` (спільне введення комбінації)
- Modify: `crates/opti-app/src/editor.rs` (`capture_hotkey` через `keycapture`)
- Modify: `crates/opti-app/src/state.rs` (`HOTKEY_SCENE_BASE`, `MAX_SCENE_HOTKEYS`, реєстрація/зняття, `scene_hotkey_taken`, `scene_hotkeys_ok`)
- Modify: `crates/opti-app/src/main.rs` (`Event::Hotkey` сцени → `play::toggle_scene`)
- Modify: `crates/opti-app/src/playpage.rs`, `crates/opti-app/ui/play.slint` (рядок «Клавіша» в редакторі сцени)
- Modify: `data/locales/uk.json`, `data/locales/en.json` (`play.edit.hotkey`, `play.edit.hotkey_none`, `play.edit.hotkey_press`, `play.edit.hotkey_busy`)

**Interfaces:**
- Consumes: `Scene.hotkey`, `hotkey::same` з задачі 4.
- Produces:
  `pub const HOTKEY_SCENE_BASE: i32 = 100; pub const MAX_SCENE_HOTKEYS: usize = 16;` у `state.rs`;
  `App::scene_hotkey_taken(&self, scene_id: &str, combo: &str) -> bool` — збіг із будь-якою з 4 звукових комбінацій або зі збереженою комбінацією іншої сцени;
  `App::scene_hotkey_ok(&self, scene_id: &str) -> bool` — чи зареєстровано (як `hotkeys_ok` для звуку);
  `keycapture::start(on_done: impl FnOnce(keycapture::Captured) + Send + 'static)`, `pub enum Captured { Cancelled, Combo(String), Invalid(&'static str) }` — знімає всі комбінації (`unregister_hotkeys`), чекає `keys::capture(10_000)` в окремому потоці, перетворює через `hotkey::from_vk` (`NoModifier` → `Invalid("keys.err.invalid")`, інше → `Invalid("keys.err.unknown")`), викликає `on_done` у потоці інтерфейсу, потім `register_hotkeys()`.
  Slint `Play`: `in property <[string]> edit-hotkey-keys` (частини комбінації, порожній — немає), `in property <bool> edit-capturing`, `in property <string> edit-hotkey-status`, `callback edit-capture-hotkey()`, `callback edit-clear-hotkey()`.

- [ ] **Step 1:** `keycapture.rs`; `editor::capture_hotkey` переписати на нього — поведінка сторінки «Звук» не змінюється (статус, `capturing`, повтор → `keys.err.duplicate`).
- [ ] **Step 2:** `register_hotkeys` — після звукових: зняти `HOTKEY_SCENE_BASE..HOTKEY_SCENE_BASE+16`, зареєструвати кожну сцену з `hotkey` (індекс < 16) під `HOTKEY_SCENE_BASE + index`; результати зберегти для `scene_hotkey_ok`. `unregister_hotkeys` знімає й сцени. Лог — як у звукових.
- [ ] **Step 3:** `main.rs::on_event` — `Event::Hotkey(id) if (HOTKEY_SCENE_BASE..HOTKEY_SCENE_BASE + MAX_SCENE_HOTKEYS as i32).contains(&id)` → сцена за індексом → `play::toggle_scene(&id)`, `ui::request_refresh()`.
- [ ] **Step 4:** редактор сцени: під рядком живлення — «Клавіша» (`play.edit.hotkey`): клавіші-«пігулки» (як `HotkeyRow` на «Звуку») або `play.edit.hotkey_none`; клік → `edit-capture-hotkey` (поки триває — `play.edit.hotkey_press`); «×» → `edit-clear-hotkey`. Результат: `Combo(c)` і `scene_hotkey_taken` → статус `keys.err.duplicate`, інакше `draft.hotkey = Some(c)`; `Invalid(key)` → статус `i18n::t(key)`. Збережена комбінація, яку не вдалося зареєструвати, — статус `play.edit.hotkey_busy`. Після `edit-save` — `register_hotkeys()`.
  Тексти: uk `"Клавіша"`, `"Немає"`, `"Натисніть комбінацію…"`, `"Цю комбінацію зайняла інша програма"`; en `"Hotkey"`, `"None"`, `"Press a combination…"`, `"Another program already uses this combination"`.
- [ ] **Step 5:** тести, clippy — зелені; знімок редактора сцени (980×640): рядок «Клавіша» не розпирає діалог.
- [ ] **Step 6: Commit** `Сцени: глобальні комбінації клавіш`.

### Task 6: Жива перевірка й журнал

**Files:**
- Modify: `docs/rewrite-plan.md` (розділ 14: новий підрозділ «Етап 5б, частина 1»; у «Ще не зроблено з Етапу 5» прибрати «гарячі клавіші для сцен»)

- [ ] **Step 1:** перевірити, що немає запущеної `Opti3` (`Get-Process Opti3`); зібрати `build3.ps1 -NoTests`.
- [ ] **Step 2:** без рушія (`OPTI_APO_DIR` на неіснуючу теку, `OPTI_DATA_DIR` на копію налаштувань): `--page sound` → Головна; `--preset bass` → код 1, теки не з'явилось; трей-копія — у меню лише сцени/Відкрити/Вийти (перевірити через `App::tray_menu` у лозі або знімком меню), звукові клавіші не зареєстровано (лог `hotkeys enabled=…`).
- [ ] **Step 3:** «рушій з'явився»: створити підставну теку, на яку вказує `OPTI_APO_DIR`, при відкритому вікні перейти на іншу сторінку → кнопка «Звук» з'явилась, лог — звукові клавіші зареєстровано.
- [ ] **Step 4:** клавіша сцени: у копії налаштувань сцені «night» дати `"hotkey": "ctrl+alt+8"`, трей-копія, натиснути Ctrl+Alt+8 віртуальними кодами (`keybd_event`, див. `memory/gui-testing-on-this-pc`) → сцена активна (`play.json`), повторно → вимкнена; схему живлення повернуто. Після — `--quit`, переконатися, що копій не лишилось.
- [ ] **Step 5:** записати результати й заміри (розмір exe, пам'ять у треї з рушієм і без) у `docs/rewrite-plan.md`.
- [ ] **Step 6: Commit** `План: етап 5б, частина 1 — журнал`.
