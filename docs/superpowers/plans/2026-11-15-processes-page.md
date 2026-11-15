# Етап 6, частина 1: вкладка «Процеси» — план реалізації

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Нова вкладка «Процеси»: хто навантажує ПК просто зараз — програми, згруповані за exe, процесор і пам'ять наживо, сортування, «Показати в теці» й завершення програми з підтвердженням. Без PowerShell; поки вкладку не видно — 0 % процесора.

**Architecture:** Розрахунок (групування, % процесора з різниці часу, захищені процеси, сортування, «заморожений» порядок) — чисті функції в `opti-core/src/system/procs.rs` з тестами. Знімок процесів і завершення — `opti-win/src/procs.rs` (Toolhelp + `GetProcessTimes` + `GetProcessMemoryInfo`, `TerminateProcess`). Програма (`opti-app/src/procpage.rs`) — потік вимірів, що спить, поки вкладку не видно (як `home::sampler`), і заповнення глобала `Procs` у `ui/procs.slint`.

**Tech Stack:** Rust (workspace `crates/`), Slint 1.18, `windows-sys` 0.61.

**Spec:** `docs/rewrite-plan.md` — розділ 7.2 («Процеси»), розділ 2.2 («групи процесів, навантаження, завершення»), рядок етапу 6 у розділі 8 («жодного `powershell.exe`»), бюджети розділу 4.1. Паритет — стара сторінка `opti/ui/page_processes.py` і `opti/processes.py` (групи за ім'ям exe, процесор і пам'ять зі смугами, ×N, шлях, захищені процеси, «теку», «завершити», сортування Процесор/Пам'ять, зведення, попередження).

## Global Constraints

- Коментарі в коді й тексти інтерфейсу — українською; кожен ключ перекладу — і в `data/locales/uk.json`, і в `data/locales/en.json` (тест `i18n::tests::both_dictionaries_have_the_same_keys`).
- Жодного `powershell.exe` і жодних зовнішніх процесів для вимірів.
- Поки вкладку «Процеси» не видно (інша вкладка, вікно закрите, трей) — потік вимірів спить на `Condvar`, 0 мс процесора. Потік створюється лише при першому відкритті вкладки.
- Інтервал вимірів: `tier.interval() * 2` (Lite 4 с, Standard 2 с, Max 1 с).
- У розмітці не використовувати `opacity`; приглушене — кольорами `Theme.text-3` / `Theme.disabled-*`. Без градієнтів у фігурах.
- Ширина колонок, кнопок і чисел не залежить від тексту, що змінюється (числа, назви): сталі ширини, `overflow: elide` для назв. Нічого не «стрибає», коли числа змінюються.
- Списки оновлюються на місці через `crate::models::bind` (не підставляти нову модель щоразу).
- Завершення програми — лише після підтвердження в діалозі; процес перевіряється за часом створення (номер міг перейти іншому процесу); захищені групи завершити не можна.
- Тести запускати лише з підставними теками: `OPTI_APO_DIR` і `OPTI_DATA_DIR` на тимчасові теки.
- Збірка: `CARGO_TARGET_DIR=%LOCALAPPDATA%\opti-build` (лінкер MinGW не вміє шлях із «Своє»). Перевірка кожної задачі: `cargo test --workspace` і `cargo clippy --workspace --all-targets -- -D warnings`.
- `cargo fmt --all` переформатовує сторонні файли — форматувати й комітити лише свої зміни (`rustfmt --edition 2021 <свої файли>`).
- Коміти — українською, з рядком `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Справжні процеси користувача в тестах не завершувати — лише дочірній процес, запущений самим тестом.

## Rulings (вирішено під час планування)

- Група = ім'я exe в нижньому регістрі (як у старій версії). Назва групи — опис файлу (`procs::describe(path)`, кешується за шляхом у `procpage.rs`), інакше ім'я файлу без `.exe`.
- Пам'ять — робочий набір (`WorkingSetSize`), як у старій версії; підпис — «Пам'ять».
- % процесора — від усього процесора (усі ядра = 100 %): `Δчас_процесу / (Δреальний_час × ядра) × 100`. Перший вимір процесу — 0 %. Новий процес із тим самим pid (інший час створення) — новий процес.
- Сортування: «Процесор» (типове) або «Пам'ять»; при рівності — за назвою. **Поки курсор над списком, порядок рядків не змінюється** (значення оновлюються) — щоб рядок не «втік» з-під кнопки «Завершити». Нові групи в замороженому порядку — у кінці, зниклі — прибираються.
- Захищені (не завершуються): `system`, `idle`, `registry`, `memory compression`, `secure system`, `csrss.exe`, `wininit.exe`, `winlogon.exe`, `services.exe`, `lsass.exe`, `lsaiso.exe`, `smss.exe`, `svchost.exe`, `dwm.exe`, `explorer.exe`, `fontdrvhost.exe`, `sihost.exe`, `ctfmon.exe`, `audiodg.exe`, `msmpeng.exe`, `spoolsv.exe`, `taskhostw.exe`, `conhost.exe`, `runtimebroker.exe`, `searchhost.exe`, `startmenuexperiencehost.exe`, `shellexperiencehost.exe`, `textinputhost.exe`, `securityhealthservice.exe`, `wudfhost.exe`, `dllhost.exe` — плюс будь-яка група, що містить pid самої Opti, і pid 0 та 4. «System Idle Process» (pid 0) у список не потрапляє.
- Завершення: `TerminateProcess` кожного процесу групи (той самий час створення), потім чекати до 3 с сумарно, поки вони зникнуть. Результат: скільки завершено, скільки відмовили («Відмовлено в доступі» — процеси адміністратора чи інших користувачів). Помічника з правами ще немає — для таких лише повідомлення.
- Завершення — у фоновому потоці; після нього — новий вимір одразу.
- Іконки програм не витягуємо: літера-аватар, як на «Автозапуску».
- Розділ у бічній панелі — сьомий, після «Автозапуску»; `Ctrl+7`; `--page procs`. Іконка — Feather `activity`.
- Без прав адміністратора процеси інших користувачів і захищені системою можуть не відкритися — їх пам'ять і процесор рахуються як 0, ім'я й кількість — з Toolhelp. Це не помилка.

## Review Focus

1. **Повторне використання pid:** процес завершився, його номер отримав інший — % процесора не рахується з чужої різниці, а «Завершити» не вбиває чужий процес. Тести в задачах 1 і 2.
2. **0 % у фоні:** потік вимірів спить, коли вкладку сховали, вікно закрили або згорнули в трей; перехід між вкладками не породжує нових потоків. Задачі 3 і 4.
3. **Завершення захищеного чи власного процесу** неможливе ні з інтерфейсу, ні через гонку (група стала захищеною між виміром і кліком). Задачі 1 і 3.
4. **Нічого не стрибає:** сталі ширини колонок, порядок заморожено під курсором. Задача 3, знімки в задачі 4.

---

### Task 1: Ядро — групи процесів, процесор, порядок

**Files:**
- Create: `crates/opti-core/src/system/procs.rs`
- Modify: `crates/opti-core/src/system/mod.rs` (`pub mod procs;`)

**Інтерфейс (точно так):**

```rust
/// Один процес у знімку системи.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub pid: u32,
    /// Час створення (FILETIME як u64); 0 — невідомо.
    pub created: u64,
    /// Ім'я exe в нижньому регістрі (`chrome.exe`).
    pub name: String,
    /// Повний шлях exe; `None` — процес не відкрився.
    pub path: Option<String>,
    /// Сумарний час процесора (ядро + користувач), одиниці 100 нс.
    pub cpu_time: u64,
    /// Робочий набір, байти.
    pub memory: u64,
}

/// Програма: усі процеси з одним ім'ям exe.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// Ім'я exe в нижньому регістрі — ключ групи.
    pub key: String,
    /// Перший відомий шлях exe.
    pub path: Option<String>,
    /// (pid, час створення) кожного процесу.
    pub pids: Vec<(u32, u64)>,
    /// % від усього процесора, 0–100.
    pub cpu: f64,
    pub memory: u64,
    pub protected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort { #[default] Cpu, Memory }

/// Пам'ятає час процесора кожного процесу між вимірами.
#[derive(Debug, Default)]
pub struct Table { /* prev: HashMap<(u32, u64), u64> */ }

impl Table {
    /// `elapsed_100ns` — реальний час від попереднього виміру; `cores` ≥ 1; `own_pid` — pid самої Opti.
    pub fn update(&mut self, samples: &[Sample], elapsed_100ns: u64, cores: u32, own_pid: u32) -> Vec<Group>;
}

/// Чи можна завершувати процес із таким ім'ям exe (без урахування pid).
pub fn is_protected_name(name: &str) -> bool;

/// Сортує за `by`, при рівності — за ключем.
pub fn sort(groups: &mut [Group], by: Sort);

/// Розставляє групи в порядку `order` (ключі); нових у `order` — у кінець у поточному порядку, зниклих — немає.
pub fn keep_order(groups: Vec<Group>, order: &[String]) -> Vec<Group>;
```

- [ ] **Step 1: Тести** (`#[cfg(test)]` у `procs.rs`):
  - `first_sample_of_a_process_counts_zero_cpu` — перший `update` дає `cpu == 0.0`.
  - `cpu_is_the_share_of_all_cores` — процес використав 10_000_000 (1 с) за `elapsed` 10_000_000 на 4 ядрах → 25 %.
  - `reused_pid_is_a_new_process` — той самий pid з іншим `created` і меншим `cpu_time` → 0 %, не від'ємне й не з чужої різниці.
  - `processes_with_one_exe_form_one_group` — два `chrome.exe` і один `code.exe` → дві групи; у chrome `pids.len() == 2`, пам'ять і % — суми.
  - `idle_process_is_not_listed` — pid 0 у групи не потрапляє.
  - `system_and_own_processes_are_protected` — `svchost.exe`, `Explorer.EXE` (регістр не важить) захищені; група з `own_pid` захищена; pid 4 захищений; `notepad.exe` — ні.
  - `vanished_processes_are_forgotten` — процес зник із знімка й повернувся з тим самим pid/created: його перший новий вимір — 0 % (пам'ять `Table` не росте безмежно).
  - `sort_by_cpu_then_name`, `sort_by_memory`.
  - `frozen_order_keeps_rows_and_appends_new_ones` — `keep_order` з `["b","a"]` для груп `a, c, b` → `b, a, c`; зникла `d` з order — відсутня.
  - `cpu_share_is_clamped` — `cpu` не більше 100 навіть якщо `elapsed` занижено.
- [ ] **Step 2:** `cargo test -p opti-core` — нові тести падають (немає модуля).
- [ ] **Step 3: Реалізувати.** Групи в результаті `update` — у порядку першої появи ключа (сортує `sort`). `elapsed_100ns == 0` → усі 0 %.
- [ ] **Step 4:** `cargo test --workspace`, clippy — зелені.
- [ ] **Step 5: Commit** `Ядро: групи процесів, частка процесора, сталий порядок`.

### Task 2: WinAPI — знімок процесів і завершення

**Files:**
- Modify: `crates/opti-win/src/procs.rs`
- Modify: `crates/opti-win/Cargo.toml` (feature `Win32_System_ProcessStatus`, якщо потрібен для `K32GetProcessMemoryInfo`)

**Інтерфейс:**

```rust
/// Знімок усіх процесів: Toolhelp дає pid і ім'я; для кожного — `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)`,
/// `GetProcessTimes` (created, kernel+user), `GetProcessMemoryInfo` (WorkingSetSize), шлях (`QueryFullProcessImageNameW`,
/// як уже робить `exe_of`). Процес, що не відкрився: `created = 0`, `cpu_time = 0`, `memory = 0`, `path = None`.
pub fn snapshot() -> Vec<opti_core::system::procs::Sample>;

/// Результат завершення групи.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Ended { pub ended: usize, pub denied: usize, pub failed: usize }

/// Завершує процеси (pid, created): лише ті, чий час створення збігається; чекає до `wait_ms` сумарно, поки
/// вони зникнуть. Процес, що вже зник або має інший час створення, — не рахується ніде.
pub fn terminate(pids: &[(u32, u64)], wait_ms: u32) -> Ended;
```

- Якщо `opti-win` ще не залежить від `opti-core` — перевірити `Cargo.toml`; якщо залежності немає й додавати її не можна (цикл), `snapshot` повертає власну структуру з тими самими полями, а перетворення — в `opti-app`. Рішення записати в звіт.
- Права для завершення: `PROCESS_TERMINATE | SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION`; `OpenProcess` повернув `ERROR_ACCESS_DENIED` або `TerminateProcess` відмовив з ним — `denied`.

- [ ] **Step 1: Тести** (`#[cfg(test)]`):
  - `snapshot_sees_this_process_with_memory_and_cpu_time` — є запис із `std::process::id()`, `memory > 0`, `created != 0`, шлях закінчується на `.exe`.
  - `terminate_ends_a_child_and_ignores_a_reused_pid` — запустити дочірній `cmd.exe /c ping -n 30 127.0.0.1 >nul` (`std::process::Command`, вивід у `Stdio::null()`); `terminate(&[(pid, created + 1)], 500)` → `Ended::default()` і процес живий; `terminate(&[(pid, created)], 3000)` → `ended == 1`; `child.wait()` завершується. Наприкінці тесту за будь-якого результату — `child.kill()` (не лишати процес).
- [ ] **Step 2:** тести падають (немає функцій).
- [ ] **Step 3:** реалізувати; використати наявні `open`, `created_of`, `exe_of`, `Handle` з цього файлу.
- [ ] **Step 4:** `cargo test --workspace`, clippy — зелені.
- [ ] **Step 5: Commit** `WinAPI: знімок процесів і завершення за часом створення`.

### Task 3: Вкладка «Процеси»

**Files:**
- Create: `crates/opti-app/src/procpage.rs`, `crates/opti-app/ui/procs.slint`, `crates/opti-app/ui/icons/activity.svg`, `crates/opti-app/ui/icons/folder.svg`
- Modify: `crates/opti-core/src/nav.rs` (`"procs"` у `PAGES` останнім; тест), `crates/opti-app/ui/main.slint` (експорт, `NavButton`, сторінка, `Ctrl+7`, Esc закриває діалог), `crates/opti-app/src/ui.rs` (`enter`, `fill`, `open_page`, `on_close_requested`, обробники), `crates/opti-app/src/main.rs` (`mod procpage;`), `data/locales/uk.json`, `data/locales/en.json`, `crates/opti-app/ui/icons/CREDITS.txt` (не потрібно, якщо Feather — уже згадано)

**Іконки (Feather, у стилі наявних `ui/icons/*.svg`):**
- `activity.svg`: `<polyline points="22 12 18 12 15 21 9 3 6 12 2 12"/>`
- `folder.svg`: `<path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/>`

**Потік вимірів (`procpage.rs`)** — як `home::watch` / `home::sampler`: `pub fn watch(on: bool)`; потік створюється при першому `watch(true)`; поки `on == false` — чекає на `Condvar`. У циклі: `procs::snapshot()` → `Table::update(…, elapsed від Instant, cores = std::thread::available_parallelism, own_pid)` → зберегти групи в `Mutex` → `slint::invoke_from_event_loop(refresh_procs)`. Після паузи `Table` починається наново (перший вимір — 0 %). Інтервал — `tier.interval() * 2` (рівень — той самий, що на Головній; знайти, звідки його бере `home.rs`). Перший вимір — одразу після відкриття, другий — через пів інтервалу (щоб % з'явились швидко), далі — за інтервалом.

`ui.rs`: `procpage::watch(page == "procs" && window().is_some())` поруч із кожним `home::watch(...)` (`open_page`, `show`, закриття вікна, перехід на Головну без рушія); `enter("procs")` — скинути статус; `fill` → `"procs" => procpage::fill(ui)`; `refresh_procs` оновлює лише вкладку «Процеси», якщо її видно (як `refresh_home`).

**Глобал `Procs` (`procs.slint`):**
- `in property <[ProcRow]> rows;` — `ProcRow { key: string, letter: string, title: string, sub: string, count: string, cpu-text: string, cpu-share: float, mem-text: string, mem-share: float, protected: bool, can-open: bool }` (`count` — `"×3"` або порожньо; `sub` — шлях або `PID n`, з префіксом «Захищений · » для захищених; `cpu-share` 0–1 — `min(cpu × 2, 100) / 100`, ×2 — щоб невеликі значення було видно, як у старій версії; `mem-share` — частка від найбільшої групи).
- `in property <string> sort` (`"cpu"`/`"memory"`), `callback set-sort(string)`.
- `in property <int> process-count`, `in property <string> cpu-total`, `in property <string> mem-total`, `in property <string> mem-detail` (зведення).
- `in-out property <bool> hovering` — курсор над списком (Rust заморожує порядок, поки `true`).
- `in property <string> confirm-key`, `in property <string> confirm-title`, `in property <string> confirm-text`, `callback ask-end(string)`, `callback confirm-end()`, `callback cancel-end()`.
- `callback open-folder(string)`; `in property <string> status`, `in property <bool> status-ok`.

**Вигляд (у дусі `startup.slint` / `clean.slint`, токени `Theme`):**
- Вгорі три картки зведення однакової ширини: «Процесів» (кількість), «Процесор» (сума %, 0–100), «Пам'ять» (зайнято з `metrics::memory()`: `% · N ГБ з M ГБ`).
- Велика картка: заголовок «Процеси» + підзаголовок «Хто навантажує комп'ютер просто зараз»; праворуч перемикач `Chip` «Процесор» / «Пам'ять».
- Рядок (висота 52 px сталa): літера-аватар · назва (`overflow: elide`) + `×N` + підрядок (шлях, `text-3`, elide) · колонка «процесор» (сталі 120 px: число зверху, смуга 4 px знизу) · колонка «пам'ять» (сталі 120 px) · `IconButton` теки (вимкнений, якщо шляху немає) · `IconButton` «x» (вимкнений для захищених; приглушення — кольором, не `opacity`).
- Список прокручується (`ListView` або `Flickable`, як на «Автозапуску»); `TouchArea` над списком задає `Procs.hovering` через `has-hover` (перевірити, що кліки по рядках працюють).
- Унизу картки — `text-3`: «Завершення програми закриває її без збереження. Системні процеси захищено.»
- Діалог підтвердження — як `Scrim` у `play.slint`: «Завершити {назва}?», текст «Процесів: N. Незбережене в цій програмі пропаде.», кнопки «Завершити» і «Скасувати»; клік повз діалог і Esc — скасування (у `main.slint` додати `if (Shell.page == "procs" && Procs.confirm-key != "") { Procs.cancel-end(); return accept; }`).
- Статус після завершення — під заголовком картки: «Завершено: {назва}» / «Частину процесів не завершено: потрібні права адміністратора» / «Не вдалося завершити {назва}».

**Логіка дій (`procpage.rs`):**
- `ask-end(key)` — знайти групу; захищена → нічого. Запам'ятати `key` і `pids` групи на момент кліку.
- `confirm-end` — ще раз перевірити, що група не захищена (`is_protected_name` і не містить власний pid), закрити діалог, у фоновому потоці `procs::terminate(&pids, 3000)`, потім у потоці інтерфейсу — статус, лог `procs: end {key} -> {ended:?}`, і новий вимір одразу.
- `open-folder(key)` — `explorer.exe /select,"<шлях>"` через наявний засіб у `opti_win::system` (якщо його немає — додати `system::reveal(path)` поруч із `system::open`, без PowerShell).
- Порядок: якщо `hovering` — `keep_order` за ключами, показаними зараз; інакше `sort`. Назви — кеш `HashMap<шлях, назва>` (`procs::describe` викликається один раз на шлях).

**Тексти (uk / en)** — ключі з префіксом `procs.` (заголовок вкладки для підказки `NavButton` — як у сусідів). Назва вкладки: «Процеси» / «Processes».

- [ ] **Step 1:** `nav.rs` — тест `processes_page_exists` (`resolve("procs", false) == Some("procs")`), потім додати сторінку.
- [ ] **Step 2:** `procpage.rs` з чистою функцією `rows(groups, sort, frozen: Option<&[String]>, names) -> (порядок ключів, рядки)` і тестом на неї (порядок, `×N`, приглушення захищених, частки смуг); решта — потік і обробники.
- [ ] **Step 3:** `procs.slint`, `main.slint`, `ui.rs`, тексти, іконки.
- [ ] **Step 4:** `cargo test --workspace`, clippy — зелені.
- [ ] **Step 5:** зібрати (`powershell -ExecutionPolicy Bypass -File build3.ps1 -NoTests` з кореня worktree; перед тим перевірити `Get-Process Opti3` — не завершувати копію користувача) і зробити знімки `Opti3.exe --page procs --screenshot <файл>` з `OPTI_SCREENSHOT_SIZE=980x640` і `1400x900`, обидві мови (`settings.json` у підставній `OPTI_DATA_DIR`). На знімках: нічого не обрізано, колонки рівні, довгі назви з «…». Знімки покласти в `docs/screenshots/procs.png` (980×640, uk) і переглянути решту.
- [ ] **Step 6: Commit** `Процеси: нова вкладка — навантаження наживо й завершення програм`.

### Task 4: Жива перевірка, заміри, журнал (виконує контролер)

- [ ] **Step 1:** живе вікно (`Opti3.exe --page procs`, підставні `OPTI_DATA_DIR`/`OPTI_APO_DIR`): числа оновлюються, під курсором порядок стоїть; перемикач сортування; «Показати в теці»; завершення тимчасового `notepad.exe`/`ping`, запущеного для перевірки (не програм користувача): діалог → «Завершити» → процес зник, статус; Esc закриває діалог; захищений `explorer.exe` — кнопка вимкнена.
- [ ] **Step 2:** заміри (реліз): розмір exe; процесор Opti за 10 с на вкладці «Процеси» (Standard) і на іншій вкладці / у треї — 0 мс; приватна пам'ять на вкладці й у треї; кількість потоків до й після відкриття вкладки.
- [ ] **Step 3:** журнал у `docs/rewrite-plan.md` (розділ 14, новий підрозділ «Етап 6, частина 1: «Процеси»»): що зроблено, де, заміри, що не перевірено.
- [ ] **Step 4: Commit** `План: етап 6, частина 1 — журнал`.
