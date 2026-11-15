# Виправлення за повним рев'ю (14.11.2026) — план

> **Стан (15.11.2026): виконано.** Задачі 1–8 — коміти `150ea48`, `303c421`…`b6e6690`; виправлення після фінального рев'ю — `ac47e1b`…`4830e8b`. Журнал — `docs/rewrite-plan.md`, розділ 14.

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Виправити підтверджені знахідки повного рев'ю: не втрачати конфіг Equalizer APO й дані користувача, правильно повертати систему після ігрового режиму та сцен, закрити дірку в UAC-помічнику, прибрати дрібні вади WinAPI й інтерфейсу.

**Architecture:** Логіку, яку можна перевірити тестом, кладемо в `opti-core` (резервна копія конфігу, передача `before` між сесіями, карантин зіпсованих JSON, забування пресета). `opti-win` отримує точкові виправлення WinAPI. `opti-app` лише під'єднує нову логіку: вихід, спільний замок, помічник UAC, інтерфейс.

**Tech Stack:** Rust (workspace `opti-core` / `opti-win` / `opti-app`), Slint (програмний рендерер), serde_json, windows-sys.

**Spec:** звіти рев'ю r1–r4 у `.superpowers/sdd/2026-11-14-full-review/` (git-ignored; суть кожної знахідки переписано в задачі нижче) і загальний `docs/rewrite-plan.md`.

## Global Constraints

- Коментарі в коді й тексти UI — українською; кожен ключ перекладу в обох `data/locales/uk.json` і `en.json`.
- Жодного опитування рушія таймером: перевірки лише при показі вікна, `ui::fill`, відкритті меню трею.
- У .slint не використовувати `opacity`; приглушений вигляд — кольорами `Theme.text-3` / `Theme.disabled-*`.
- Ширина кнопок/чипів не має залежати від змінного тексту.
- Коміти українською, останній рядок: `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`
- `cargo fmt --all` переформатовує чужі файли — не комітити файлів, яких задача не стосується.
- Тести й збірка ЛИШЕ з `OPTI_APO_DIR` і `OPTI_DATA_DIR` на тимчасові теки та `CARGO_TARGET_DIR=%LOCALAPPDATA%\opti-build` (див. context.md робочої теки). Ніколи не чіпати `D:\Programs\Equalizer APO\config` і `%LOCALAPPDATA%\Opti\v3`; не запускати `--preset` і `build3.ps1`, якщо працює `Opti3.exe` користувача.

## Review Focus

- Конфіг APO, який не читається як UTF-8 (UTF-16, cp1251) або зайнятий: Opti не має його ні затерти, ні втратити; «Повернути мій конфіг» дає байт-у-байт той самий файл.
- Три сесії одночасно (гра + сцена + правило програми), які закінчуються в довільному порядку: після останньої система має бути там, де була до першої.
- Вихід Opti будь-яким шляхом (меню трею, `--quit`, закриття вікна) посеред гри чи редагування пресета: живлення, пріоритети й звук повернуті, процес нічого не вмикає знову.
- Зіпсований чи тимчасово заблокований `settings.json` / `backup.json` / `play.json`: дані користувача не перезаписуються типовими.
- Пресет, видалений, поки на нього посилаються сцена, ігровий режим чи правило: нічого не ламається, у UI немає сирого `custom_N`.

---

### Task 1: Equalizer APO — резервна копія без втрат і секції для всіх пристроїв

Знахідки C1, I1(б), I4, M1. Зараз `apply_layout` при першому підключенні робить `read(config).unwrap_or_default()`: файл у UTF-16/ANSI чи зайнятий → порожня копія → конфіг користувача втрачено; BOM відкидається. Коли інша програма (Peace) переписала `config.txt`, а стара копія лишилась, копія не оновлюється. При закріплених пристроях загальна секція перелічує лише активні на момент запису пристрої з APO.

**Files:**
- Modify: `crates/opti-core/src/audio/engine.rs` (apply_layout, detach, нові байтові хелпери, тести)
- Modify: `crates/opti-win/src/devices.rs` (усі кінцеві точки з APO незалежно від `DeviceState`)
- Modify: `crates/opti-app/src/state.rs` (`device_snapshot` бере повний список)
- Modify: `crates/opti-core/src/audio/library.rs` (перевірка чисел під час імпорту й завантаження власних пресетів)

**Interfaces:**
- Produces: `opti_win::devices::apo_ids_all() -> Vec<String>` — id усіх render-кінцевих точок, де встановлено APO, у будь-якому стані.

- [ ] **Step 1: Тести в `engine.rs` (мають впасти):**
  - `utf16_config_survives_attach_and_detach`: `config.txt` = байти `FF FE 61 00 0D 00 0A 00`; `apply` → `config.before-opti.txt` байт-у-байт той самий; `detach` → `config.txt` байт-у-байт оригінал.
  - `bom_survives_attach_and_detach`: те саме для `EF BB BF` + `Preamp: -3 dB\r\n`.
  - `config_replaced_by_another_program_refreshes_the_backup`: `config.txt`="A" → `apply` → записати `config.txt`="PEACE" → `apply` → копія == "PEACE"; `detach` → `config.txt` == "PEACE".
  - `unreadable_config_is_never_overwritten`: створити ТЕКУ з іменем `config.txt` → `apply` повертає `Err`, файла копії й `opti-preset.txt` немає.
- [ ] **Step 2: Запустити — FAIL.**
- [ ] **Step 3: Реалізувати.** Копія робиться з байтів (`fs::read`, `NotFound` → порожньо, будь-яка інша помилка → `Err` до будь-якого запису). Коли Opti конфігом не керує, копія оновлюється ЗАВЖДИ (не лише коли її немає): чужий конфіг поточний — значить він найсвіжіший. `detach` відновлює байти копії; копії немає → як зараз (порожній конфіг); копія не читається → `Err`, нічого не змінено. `write_atomic` — для байтів.
- [ ] **Step 4: `devices::apo_ids_all()`** — той самий обхід реєстру, що `list()`, без фільтра `is_active`. `state.rs::device_snapshot` передає його як `all`. Перед заміною перевір, як `control` використовує `Devices.all` (крім загальної секції), і переконайся, що неактивні пристрої там нічого не ламають; висновок — у звіт. Тест у `devices.rs`: `apo_ids_all_contains_every_active_apo_device` (усі `apo_ids(&list())` є в `apo_ids_all()`; на ПК без APO обидва порожні — тест проходить).
- [ ] **Step 5: Числа в імпорті.** У `library.rs` імпорт і завантаження власних пресетів відкидають фільтри з не-скінченними `fc`/`gain`/`q` і проганяють решту через наявне обмеження з `audio/edit.rs` (знайди функцію обмеження діапазонів). Тест `import_rejects_nan_and_clamps_extremes`: рядок `Filter: ON PK Fc 1000 Hz Gain nan dB Q 1` відкинуто; `Gain 1e300` обмежено межею редактора.
- [ ] **Step 6: Workspace-тести й clippy — зелені. Коміт** `Звук: резервна копія конфігу без втрат, секції для всіх пристроїв`.

### Task 2: Зіпсовані JSON не затираються типовими

Знахідки I3, R1-05. `Settings::load`, `Journal::load`, `PlayState::load` роблять `read_json(..).unwrap_or_default()`; наступне збереження стирає дані. `reload_settings` після `--preset` підміняє пам'ять типовими при тимчасово заблокованому файлі.

**Files:**
- Modify: `crates/opti-core/src/fsutil.rs`, `settings.rs`, `tweaks/journal.rs`, `play/session.rs`
- Modify: `crates/opti-app/src/state.rs` (`reload_settings`), `crates/opti-app/src/tweakstate.rs` (`apply_here`)

**Interfaces:**
- Produces:
  - `fsutil::Load<T> { Missing, Ok(T), Broken }`; `fsutil::load_json<T: DeserializeOwned>(path: &Path) -> Load<T>` — `NotFound` → `Missing`; інша помилка читання → `Broken` (файл не чіпаємо); помилка розбору → файл перейменовано в `<ім'я>.broken-<unix-секунди>` (поруч) → `Broken`.
  - `Settings::load_checked(path) -> Option<Settings>` — `None` лише при `Broken`; `Settings::load` лишається (Missing/Broken → типові).
  - `Journal::load_checked(path) -> Result<Journal, String>` — `Err` при `Broken`.
  - `PlayState::load` — через `load_json` (Broken → типовий, але файл уже відкладено).

- [ ] **Step 1: Тести (мають впасти):** `fsutil`: `broken_json_is_moved_aside` (файл `{"a":` → `Broken`, оригіналу немає, є `*.broken-*` з тим самим вмістом), `missing_json_is_missing`; `settings`: `load_checked_is_none_for_a_broken_file`, `load_checked_is_some_for_a_missing_file`; `journal`: `load_checked_errs_for_a_broken_file`.
- [ ] **Step 2: Запустити — FAIL.**
- [ ] **Step 3: Реалізувати** інтерфейси вище.
- [ ] **Step 4: Під'єднати.** `App::reload_settings`: `None` → пам'ять не змінюється, запис у журнал `opti.log`. `tweakstate::apply_here`: `Journal::load_checked` → `Err` → нічого не застосовувати, кожна зміна отримує помилку з цим текстом. `scan()` лишається з поблажливим `Journal::load`.
- [ ] **Step 5: Тести й clippy — зелені. Коміт** `Дані: зіпсовані налаштування й журнал відкладаються, а не затираються`.

### Task 3: Ігровий режим і сцени — правильний вихід і вкладені сесії

Знахідки R1-01, R1-02, R1-03, R1-09(а), M3. На виході `stop_game(true)` перевіряє активне вікно й знову вмикає гру. Вихід з трею не скасовує чернетку редактора. `Change::back` повертає лише своє `after`, тож вкладені сесії лишають систему на чужому значенні. Сцена `by_app` губить стеження, коли `sync_watcher` вирішує, що стеження не потрібне.

**Files:**
- Modify: `crates/opti-core/src/play/session.rs` (`Undo::hand_over`, тести)
- Modify: `crates/opti-app/src/play.rs`, `crates/opti-app/src/main.rs`
- Modify: `crates/opti-core/src/play/games.rs:107` (M3)

**Interfaces:**
- Produces:
  - `Undo::hand_over(&self, newer: &mut Undo)` — для звуку й живлення: якщо `newer.x.before == self.x.after`, то `newer.x.before = self.x.before.clone()`. Також `Undo::hand_over_sound(&self, newer: &mut Change<Option<String>>)` для `AutoSession.change`.
  - `play::shutdown()` — зупиняє стеження (Watcher знищується поза замком `rt()`), завершує гру БЕЗ повторної перевірки вікна.

- [ ] **Step 1: Тести в `session.rs` (мають впасти):** `power_returns_to_the_start_when_the_older_session_ends_first` (сцена Balanced→Saver, гра Saver→High; сцена завершується: `hand_over` у гру, `undo` нічого не робить; гра завершується: High→Balanced); `sound_hand_over_reaches_the_auto_rule_change`; `hand_over_leaves_unrelated_values_alone` (`newer.before != self.after` → без змін).
- [ ] **Step 2: Запустити — FAIL.**
- [ ] **Step 3: Реалізувати `hand_over`.** У `play.rs` кожне завершення сесії (сцена, гра, правило програми) спершу передає свій `undo` в усі живі інші сесії під замком `rt()` і зберігає, потім відкочує.
- [ ] **Step 4: Вихід.** `stop_game(record)` лишається публічною обгорткою над внутрішньою з прапорцем `recheck`; `shutdown()` викликає без перевірки вікна. У `main.rs` після `run_event_loop_until_quit` у потоці інтерфейсу: `editor::cancel()`, потім `play::shutdown()` замість `play::stop_game(true)`.
- [ ] **Step 5: `sync_watcher`** вважає стеження потрібним і тоді, коли є `state.game` або `state.scene` з `by_app`.
- [ ] **Step 6: M3.** `games.rs:107` ріже оригінал за індексом із `to_lowercase()`-рядка. Виправити так, щоб пошук і зріз були в одному рядку. Тест `title_with_dotted_capital_i_does_not_panic` (шлях з `İ`).
- [ ] **Step 7: Тести й clippy — зелені. Коміт** `Ігри та сцени: повернення стану на виході й у вкладених сесіях`.

### Task 4: Один замок для дій ігрового режиму, сцен і правил

Знахідка R1-04. `on_event` перевіряє `scene.is_none()` і окремо пише сесію, `start_game` так само; між ними десятки мілісекунд (`set_sound`, `set_power`). Дві одночасні активації (клавіша сцени + поява вікна) затирають undo одна одної. `auto_decide` перевіряє `paused` до `perform`.

**Files:**
- Modify: `crates/opti-app/src/play.rs`

**Interfaces:**
- Consumes: усе з Task 3 (`hand_over`, `shutdown`).

- [ ] **Step 1: Реалізувати** один замок `PLAY_LOCK` на всю операцію для `toggle_scene`, `reapply_scene`, `on_event`, `set_enabled`, `shutdown`, `auto_decide` і `auto_changed`. `AUTO_LOCK` замінюється ним. Вимоги: (1) у межах одного потоку вкладені виклики (`stop_game` → `on_event`, `toggle_scene` → `activate_scene` → `deactivate_scene_quietly`) не блокуються; (2) замок НЕ тримається, коли знищується `Watcher` (join), і під час будь-якого `SendMessageW` до потоку служби; (3) `init()` теж під замком. Як реалізувати реентерабельність (лічильник глибини в `thread_local` чи внутрішні `*_locked`-функції), вирішуєш сам.
- [ ] **Step 2: Тест** у `play.rs` (або в core, якщо винесеш логіку): два потоки одночасно викликають `toggle_scene` для різних сцен з фальшивими звуком/живленням — після обох вимкнень повернуто початкове. Якщо без WinAPI це неможливо, у звіті опиши, чому, і дай ручну перевірку.
- [ ] **Step 3: Тести й clippy — зелені. Коміт** `Ігри та сцени: дії виконуються по одній`.

### Task 5: Оптимізації — помічник UAC, точка відновлення, відкат UCPD, тайм-аути

Знахідки R1-06/R3-1, R3-2, R1-10, R3-10, I2. Помічник бере шляхи `journal`/`result` з файлу запиту в теці користувача. `SRSetRestorePointW(BEGIN_SYSTEM_CHANGE)` без `END_SYSTEM_CHANGE`. Після 5 хв очікування помічник працює далі, а UI вже вважає застосування завершеним. Зовнішні команди без тайм-ауту. Відкат UCPD-оптимізації пише напряму й отримує «відмовлено в доступі».

**Files:**
- Modify: `crates/opti-app/src/tweakstate.rs`, `crates/opti-win/src/tweaksys.rs`, `crates/opti-win/src/system.rs` (за потреби), `crates/opti-core/src/tweaks/engine.rs`, `engine_tests.rs`

**Interfaces:**
- Produces:
  - `tweakstate::helper_paths(request_file: &Path, data_dir: &Path) -> Option<(PathBuf, PathBuf)>` — (журнал, результат). `Some` лише якщо ім'я файла `tweak-request.json`, а його тека — `data_dir` або закінчується компонентами `Opti\v3` (регістр неважливий). Журнал — та тека + ім'я з `journal_path()`, результат — та тека + `tweak-result.json`.
  - `tweaksys::create_restore_point(desc) -> Result<i64, u32>` (номер послідовності) і `tweaksys::end_restore_point(seq: i64)`.

- [ ] **Step 1: Тести (мають впасти):** `helper_paths_accept_only_the_data_folder` (чуже ім'я → None; `C:\Windows\tweak-request.json` → None; `<tmp>\Opti\v3\tweak-request.json` → Some з очікуваними шляхами); у `engine_tests.rs`: `ucpd_revert_falls_back_to_secedit_when_denied` (FakeSys відмовляє в прямому записі й видаленні; відкат іде через secedit, журнал очищено).
- [ ] **Step 2: Запустити — FAIL.**
- [ ] **Step 3: Помічник.** Прибрати `journal`/`result` з `Request`. `run_helper` бере шляхи з `helper_paths`; `None` → нічого не робить. `apply_elevated` чекає на помічника без тайм-ауту (`INFINITE`).
- [ ] **Step 4: Точка відновлення.** `apply_here` після циклу змін викликає `end_restore_point(seq)`, якщо точку почато.
- [ ] **Step 5: Тайм-аут команд.** Зовнішні команди в `tweaksys.rs` — не довше 120 с, потім процес вбивається й повертається помилка.
- [ ] **Step 6: UCPD.** У відкаті `Kind::Ucpd`: прямий запис чи видалення дає `Denied` → записати через `secedit_write` збережене значення; якщо значення не було (журнал `null`) — стандартне, що дозволяє віджети (DWORD 1). Звичайні `Kind::Reg` — без змін.
- [ ] **Step 7: Тести й clippy — зелені. Коміт** `Оптимізації: безпечний помічник UAC, завершена точка відновлення, відкат віджетів`.

### Task 6: WinAPI — дрібні вади

Знахідки R3-4, R3-5, R3-11, R3-12.

**Files:**
- Modify: `crates/opti-win/src/reg.rs`, `keys.rs`, `procs.rs`

- [ ] **Step 1: `reg.rs::Key::values`.** `ERROR_MORE_DATA` (234) → пропустити це значення й іти далі; зупинка лише на `ERROR_NO_MORE_ITEMS`. `read_raw`: додати `RRF_NOEXPAND`, щоб `REG_EXPAND_SZ` повертався нерозкритим і з правильним типом.
- [ ] **Step 2: `keys.rs::capture`.** Модифікатори опитуються в кожній ітерації, а в комбінацію йдуть лише ті, що затиснуті в момент натискання основної клавіші (дотик Shift за кілька секунд до F5 не дає Shift+F5).
- [ ] **Step 3: `procs.rs`.** `exe_of`: при `ERROR_INSUFFICIENT_BUFFER` подвоювати буфер (до 32 768). Перевірку «процес із теки Windows» робити за префіксом із кінцевим `\`. Тест на чисту функцію префікса: `C:\WindowsGames\x.exe` — не системний, `C:\Windows\x.exe` — системний.
- [ ] **Step 4: Тести й clippy — зелені. Коміт** `WinAPI: реєстр, введення комбінації, шляхи процесів`.

### Task 7: Застосунок — посилання на видалений пресет, опитування рушія, стан кнопок

Знахідки R1-07, R1-08, UI-6, UI-8, UI-9.

**Files:**
- Modify: `crates/opti-core/src/settings.rs` (`Settings::forget_preset`, тест)
- Modify: `crates/opti-app/src/state.rs`, `home.rs`, `ui.rs`, `cleanpage.rs`
- Modify: `data/locales/uk.json`, `en.json`

**Interfaces:**
- Produces: `Settings::forget_preset(&mut self, id: &str)` — `sound.forget(id)`; сцени й ігровий режим, де `sound == Some(id)`, отримують `None`; правила програм з цим пресетом видаляються. `App::engine_seen() -> bool` — останній відомий стан рушія без перевірки.

- [ ] **Step 1: Тест у `settings.rs`** `forgetting_a_preset_clears_scenes_game_and_rules` (FAIL → реалізація → PASS). `App::delete_preset` викликає `forget_preset` замість `sound.forget`.
- [ ] **Step 2: R1-08.** `home::fill` (викликається щосекунди) бере `app.engine_seen()` замість `app.engine()`; справжню перевірку робить лише `ui::fill` через `sound_available()`.
- [ ] **Step 3: UI-6.** Поки `editor::active()`, `apply_index`, `step`, `bypass`, `compare` з вікна нічого не роблять.
- [ ] **Step 4: UI-8.** Результат очищення зелений лише коли `skipped == 0 || freed > 0`.
- [ ] **Step 5: UI-9.** Видалити з обох словників ключі, які ніде не використовуються: `sound.title`, `unit.sec`, `nav.home`, `nav.sound`, `nav.play`, `nav.clean`, `nav.tweaks`, `nav.startup`, `home.na`, `home.insight`, `home.drive.free`, `home.windows`. Перед видаленням кожен перевір grep'ом по `crates/` (включно зі складеними ключами `format!("nav.{…}")`); вживаний — лишити й сказати у звіті.
- [ ] **Step 6: Тести й clippy — зелені. Коміт** `Застосунок: видалений пресет, рушій без опитування, стан кнопок`.

### Task 8: Розмітка — чипи, фокус, Esc, вимкнені кнопки

Знахідки UI-1, UI-2, UI-3 (лише Esc), UI-7.

**Files:**
- Modify: `crates/opti-app/ui/widgets.slint`, `main.slint`, `sound.slint`, `play.slint`, `tweaks.slint` (за потреби відповідні `.rs` для колбеків)

- [ ] **Step 1: UI-1.** `Chip` отримує `max-width: 200px`; текст обрізається еліпсисом. Знімок `Play` і `Sound` при 980×640 з пресетом із назвою на 40 символів (тимчасовий власний пресет у `OPTI_DATA_DIR`) — чипи не виходять за картки.
- [ ] **Step 2: UI-2.** Коли закінчується редагування (`Sound.editing` стає false) і коли поле пошуку втрачає потребу у фокусі, фокус повертається на головний `FocusScope`, тож Ctrl+1…6 і цифри працюють без додаткового кліку.
- [ ] **Step 3: UI-3 (Esc).** Esc закриває відкритий діалог (RulesEditor, SceneEditor, Picker, RunningChooser, FavoritesOrder) так само, як клік повз нього; якщо діалогу немає — поведінка як зараз.
- [ ] **Step 4: UI-7.** «Скинути» на «Оптимізації» приглушена й не реагує, коли немає позначених змін або йде застосування; профілі не реагують, поки список завантажується.
- [ ] **Step 5: Тести й clippy — зелені; знімки перед/після для Step 1 у `$env:TEMP\opti-sdd`. Коміт** `Інтерфейс: чипи з обмеженою шириною, фокус, Esc, вимкнені кнопки`.

## Свідомо не входить

- I1(а): ручні правки під рядком `Include: opti-preset.txt` — конфіг явно позначено «Managed by Opti».
- R3-7 (`grant_modify` на всю теку `config`) — дизайн-компроміс, потребує рішення користувача.
- R3-3, R3-6 (метрики GPU/мережі), R3-8 (власник діалогу), R3-9 (кошик), R1-09(б), M2 (вік файлів очищення), UI-4, UI-5 — Minor, наступна хвиля.
- UI-3 повністю (фокус кнопок, Tab) — окрема задача доступності.
