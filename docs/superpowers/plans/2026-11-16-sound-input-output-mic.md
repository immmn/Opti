# Етап 5б: «Звук» — пристрої, вкладки «Вивід / Ввід», мікрофон і шумоприглушення — план реалізації

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Без окремих програм Equalizer APO: Opti сама вмикає й вимикає обробку на пристроях виводу й вводу; на сторінці «Звук» — вкладки «Вивід» і «Ввід»; для мікрофона — свої пресети, редактор, підсилення й шумоприглушення (RNNoise з гейтом), яке Opti завантажує на вимогу.

**Architecture:** Конфіг Equalizer APO ділиться на стадії: `Stage: post-mix` — вивід, `Stage: capture` — мікрофон; секція мікрофона пишеться лише тоді, коли хоч на одному мікрофоні є Equalizer APO. Увімкнення Equalizer APO на пристрої — перенесений алгоритм його `DeviceSelector` (чисті функції в ядрі → список операцій над реєстром, виконує помічник із правами адміністратора). Шумоприглушення — VST2-плагін `noise-suppression-for-voice` (werman, GPL-3), який Opti не вбудовує, а завантажує з GitHub за кнопкою; його налаштування Opti пише в конфіг рядком `VSTPlugin:` з `ChunkData`.

**Tech Stack:** Rust (workspace `crates/`), Slint 1.18, `windows-sys` 0.61.

**Spec:** `docs/rewrite-plan.md` — розділ 7.1, розділ 7.5 пункти 11–13, рядок «5б» у розділі 8; `docs/sound-per-device-plan.md` (формати конфігу й налаштувань, правила живої перевірки, розділ 2). Рішення користувача 16.11.2026: гейт — через готовий плагін із GitHub, якщо такий є (є: werman/noise-suppression-for-voice), інакше свій.

## Факти, на які спирається план (перевірено 16.11.2026)

- **Стадії Equalizer APO** (довідка «Configuration reference»): `Stage: <стадія> <стадія>`, значення `pre-mix`, `post-mix`, `capture`. «Initially, the selected stages are post-mix and capture». Пристрої виводу мають лише pre-mix і post-mix, пристрої вводу — лише capture. Отже **зараз пресет виводу без рядка `Stage:` діє й на мікрофон**, щойно на мікрофоні з'явиться Equalizer APO. Чи переходить вибір `Stage:`/`Device:` усередину `Include:` — не описано, тому все пишемо прямо в `config.txt`.
- **Вбудованого гейта, компресора чи експандера в Equalizer APO немає** (лише Preamp, Filter, Delay, Copy, GraphicEQ, Convolution, VSTPlugin).
- **На цьому ПК:** Equalizer APO 1.4.2 у `D:\Programs\Equalizer APO`; обробка стоїть на 5 виходах; на мікрофоні «Микрофон (fifine Microphone)» `{949c57b9-829d-4c96-a43d-1fa22a872ffb}` — ні. Мікрофон: 48000 Гц, 2 канали, 16 біт. Його ключ `FxProperties` існує, значень `{d04e05a6-…}` у ньому немає. Адміністратор має на `FxProperties` право `SetValue` (власник — SYSTEM).
- **CLSID Equalizer APO** (з `HKCR\CLSID`): `{EACD2258-FCAC-4FF4-B36D-419E924A6D79}` — «EqualizerAPO Pre-Mix Class», `{EC1CC9CE-FAED-4822-828A-82A81A6F018F}` — «EqualizerAPO Post-Mix Class».
- **Алгоритм `DeviceSelector`** — з вихідного коду (форк `TheFireKahuna/equalizerAPO64`, «modified 1.4.2 port», `DeviceAPOInfo.cpp`); на цьому ПК стан пристрою `{2671aa9f-…}` йому відповідає (SFX = Pre-Mix, EFX = Post-Mix, у `Child APOs` — `!VALUE` і `Version = 2`). `DeviceSelector` сам аудіослужбу не перезапускає; після змін пропонує перезавантаження.
- **`VSTPlugin:` в Equalizer APO** (`VSTPluginFilterFactory.cpp`): пари `Library <шлях>`, `ChunkData <base64>`; відносний шлях — від `<InstallPath>\VSTPlugins\`; лише 64-бітні DLL; `ChunkData` декодується `CryptStringToBinaryW(CRYPT_STRING_BASE64)` і передається `effSetChunk` з `isPreset = 1`, якщо плагін має прапорець «chunks» (JUCE-плагіни мають). Збій плагіна ловиться (SEH) — звук іде далі без обробки.
- **Плагін werman** (`src/juce_plugin/RnNoiseAudioProcessor.cpp`, гілка `master`): параметри `vad_threshold` (0.0–1.0, типово 0.6), `vad_grace_period` (0–500, одиниця 10 мс, типово 20), `vad_retroactive_grace_period` (0–10, одиниця 10 мс, типово 0). Стан — `copyXmlToBinary` XML дерева з коренем `RNNoise`. Нижче порога голосу вихід повністю глушиться (це і є гейт). Працює лише на 48000 Гц. Реліз «Latest» — `v1.10`, файл `win-rnnoise.zip` (36 МБ): `https://github.com/werman/noise-suppression-for-voice/releases/download/v1.10/win-rnnoise.zip`. Новіший `v1.22` — передреліз.

## Global Constraints

- Коментарі в коді й тексти інтерфейсу — українською; кожен ключ перекладу — і в `data/locales/uk.json`, і в `data/locales/en.json` (тест `i18n::tests::both_dictionaries_have_the_same_keys`).
- Жодного `powershell.exe`. Зовнішні програми дозволені лише такі: `curl.exe` і `tar.exe` (є у Windows 10 1803+) — для завантаження й розпакування плагіна.
- Справжній реєстр аудіопристроїв (`HKLM\…\MMDevices`, `HKLM\SOFTWARE\EqualizerAPO`) і справжню теку config **у тестах і під час розробки не змінювати**. Тести реєстру — лише в пісочниці `HKCU\Software\Opti\sandbox\fx` (змінна `OPTI_FX_SANDBOX=1`). Жива перевірка — задача 12, лише з дозволу користувача.
- Тести запускати з підставними теками: `OPTI_APO_DIR` і `OPTI_DATA_DIR` на тимчасові теки (інакше програма знайде справжню теку через реєстр).
- Без закріплених пристроїв і без мікрофона з Equalizer APO `config.txt` — **байт у байт як зараз** (`CONFIG_TEXT` в `engine.rs`): стара Python-версія мусить і далі вважати конфіг своїм.
- Права адміністратора — лише в помічнику (`Opti.exe --fx-devices <запит.json>`), запит на шлях — лише з теки даних (як `tweakstate::helper_paths`). Інтерфейс працює без прав.
- Права на ключі реєстру Opti **не змінює** (жодного «take ownership»): якщо записати не вдається — помилка й кнопка «Відкрити DeviceSelector».
- У розмітці не використовувати `opacity`; приглушене — `Theme.text-3` / `Theme.disabled-*`. Без градієнтів у фігурах. Ширина кнопок і колонок не залежить від тексту, що змінюється.
- Списки оновлюються на місці через `crate::models::bind`.
- Поки сторінку «Звук» не видно — жодних таймерів і опитувань; стан пристроїв читається при відкритті сторінки, при відкритті вікна пристроїв і після дій.
- Збірка: `CARGO_TARGET_DIR=%LOCALAPPDATA%\opti-build` (лінкер MinGW не вміє шлях із «Своє»). Перевірка кожної задачі: `cargo test --workspace` і `cargo clippy --workspace --all-targets -- -D warnings`.
- `cargo fmt --all` переформатовує сторонні файли — форматувати й комітити лише свої зміни (`rustfmt --edition 2021 <свої файли>`).
- Коміти — українською, з рядком `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Rulings (вирішено під час планування)

1. **Розкладка конфігу з мікрофоном.** Секція мікрофона є тоді й лише тоді, коли хоч один пристрій вводу має Equalizer APO (`Devices::mic_apo == true`). Тоді конфіг — у режимі «per-device» (маркер `# Opti layout: per-device`), виводу передує `Stage: post-mix`, загальний пресет пишеться без `Device:` (або як зараз — секціями пристроїв, якщо є закріплення), а наприкінці:
   ```
   Device: all
   Stage: capture
   # Opti mic: <id>
   [VSTPlugin: Library "Opti\rnnoise_stereo.dll" ChunkData "<base64>"]
   Preamp: <x> dB
   Filter: …
   ```
   `Device: all` обов'язковий: інакше останній `Device:` секцій виводу відсік би мікрофон. Мікрофон без вибраного пресета грає `flat` — так пресет виводу не потрапляє на мікрофон.
2. **Один пресет на всі мікрофони.** Закріплення по пристроях — лише для виводу (як зараз). Пам'ять мікрофона: `preset` і `last_preset` (для обходу). A/B, обрані й гарячі клавіші для мікрофона — **не в цьому плані**.
3. **Мікрофонні пресети** — нова категорія `Category::Mic` (`"mic"`). Вкладка «Ввід» показує `flat` + `Mic` + `Custom`; вкладка «Вивід» — усе, крім `Mic`. Свій пресет можна ввімкнути на будь-якій вкладці.
4. **Підсилення.** У `Preset` нове поле `gain: f64` (дБ, −20…+20, крок 1, типово 0, у JSON не пишеться, коли 0). Рядок `Preamp:` = `auto_preamp(filters) + gain`. Повзунок «Гучність» у редакторі — лише на вкладці «Ввід». Імпорт і зіпсовані значення: не скінченне → 0, решта — у межі.
5. **Вмикання Equalizer APO на пристрої** — точна копія `DeviceAPOInfo::install/uninstall` з прапорцями `installPreMix = true`, `installPostMix = !input`, `useOriginalAPOPreMix = true`, `useOriginalAPOPostMix = !input`, `allowSilentBufferModification = false`, `autoAdjust = true`. Версія Windows завжди ≥ 8.1 (Opti 3 — лише Windows 10+). Вже встановлений пристрій Opti не перевстановлює. Вимкнення пристрою, встановленого старим форматом (без підключа `Child APOs\{guid}` або `Version` ≠ `2`), Opti не робить — помилка «Зробіть це в DeviceSelector».
6. **Резервна копія.** Перед зміною помічник пише в теку даних `fx-backup\<guid>-<РРРРММДД-ГГХХСС>.json` — усі значення `FxProperties` і `Child APOs\{guid}`, що будуть зачеплені (замість `.reg` у `DeviceSelector`).
7. **Після змін** помічник перезапускає службу `Audiosrv` через SCM (зупинити, дочекатися зупинки до 10 с, запустити). Інтерфейс пише: «Готово. Якщо звук не змінився — перезавантажте ПК». У пісочниці служба не чіпається.
8. **Шумоприглушення.** Рівні: «Вимкнено» / «Легке» / «Середнє» / «Сильне» → `vad_threshold` = — / 0.50 / 0.80 / 0.92; `vad_grace_period` = 20 (200 мс) для всіх; `vad_retroactive_grace_period` = 0 (без затримки). Рядок `VSTPlugin:` — перший у секції мікрофона (шум прибирається до фільтрів). Плагін — стерео-DLL (`rnnoise_stereo.dll` або як вона називається в архіві) у `<InstallPath>\VSTPlugins\Opti\`; `Library` — відносний шлях `Opti\<ім'я>.dll`. Шумоприглушення пишеться в конфіг лише тоді, коли DLL на місці.
9. **Завантаження плагіна.** `curl.exe -L --fail -o <tmp.zip> <URL v1.10>` у теку `%TEMP%\opti-rnnoise-<pid>`; перевірка SHA-256 зі сталою в коді (виконавець задачі 9 завантажує архів один раз, рахує хеш і вписує сталу; у коміті — і URL, і хеш); `tar.exe -xf` у ту саму теку; знайти в архіві 64-бітну VST2-стерео-DLL за сталим відносним шляхом (виконавець з'ясовує й вписує сталу). Копіювання в `VSTPlugins\Opti\` — напряму, якщо тека доступна для запису, інакше через помічника (`--fx-devices` з дією `InstallPlugin`). Ліцензія: на картці — посилання на сторінку проєкту й «GPL-3.0».
10. **Частота мікрофона ≠ 48000 Гц** — на картці попередження «Шумоприглушення працює лише на 48 кГц: змініть формат мікрофона в налаштуваннях Windows» і кнопка, що відкриває `mmsys.cpl`; рівень можна вибрати, але попередження лишається.
11. **«Звук за програмами» для мікрофона** (Discord → «Для дзвінків») — **не в цьому плані**: окремий план після живої перевірки мікрофона.
12. **Вкладки.** `Sound.tab`: `"output"` (типово) / `"input"`; вибір вкладки не зберігається між запусками. Без Equalizer APO вкладок немає (розділу «Звук» немає взагалі — як зараз).

## Review Focus

1. **Пресет виводу на мікрофоні.** Мікрофон із Equalizer APO, мікрофонного пресета ще не обрано, користувач перемикає пресет виводу клавішею → у конфігу секція `Stage: capture` з `flat`, а не пресет виводу. Тест у задачі 1 (`render`) і в задачі 3 (`perform` з `mic_apo = true`).
2. **Перемикання виводу не стирає мікрофон** (і навпаки): після `perform` (вивід) пресет мікрофона й шумоприглушення лишаються в конфігу; після `perform_mic` закріплені пристрої виводу лишаються. Тести в задачі 3.
3. **Відкат вимкнення пристрою точно повертає реєстр.** Пісочниця: знімок → увімкнути → вимкнути → знімок збігається значення в значення, разом із випадками «ключа `FxProperties` не було» і «значення не було». Тести в задачах 4 і 5.
4. **Чужий вміст у ChunkData чи шляху.** Ідентифікатор мікрофонного пресета з `settings.json` (`"mic_x\nInclude: evil"`) не вставляє команд у конфіг; шлях DLL — лише стала. Тест у задачі 1 і 8.
5. **Скасований UAC і зайнятий ключ.** Користувач відмовився від UAC або ключ не записався — інтерфейс показує, що нічого не змінено, і стан пристроїв перечитується (а не «Готово»). Тест на `Outcome` у задачі 6, жива перевірка в задачі 12.

---

### Task 1: Ядро — конфіг зі стадіями «вивід / мікрофон»

**Files:**
- Modify: `crates/opti-core/src/audio/apo.rs` (`Layout`, `render_layout`, нові `MIC_MARKER`, `parse_mic`)
- Modify: `crates/opti-core/src/audio/engine.rs` (`apply` передає `mic: None`; новий `mic_current`)
- Modify: усі місця, що будують `Layout { … }` (`control.rs`), — додати `mic: None` (до задачі 3)
- Test: у тих самих файлах (`#[cfg(test)]`)

**Interfaces:**
- Produces:
  ```rust
  /// Секція мікрофона: пресет і (необов'язково) готовий рядок плагіна шумоприглушення.
  #[derive(Debug, Clone, Copy)]
  pub struct Mic<'a> { pub preset: &'a Preset, pub plugin: Option<&'a str> }
  pub struct Layout<'a> { pub general, pub pinned, pub rest, pub mic: Option<Mic<'a>> }
  pub const MIC_MARKER: &str = "# Opti mic: ";
  pub fn parse_mic(text: &str) -> Option<String>;      // ідентифікатор з рядка MIC_MARKER
  impl Engine { pub fn mic_current(&self) -> Option<String>; } // None, якщо не керуємо або секції немає
  ```

- [ ] **Step 1: Тести в `apo.rs`**
  - `no_pins_and_no_mic_render_nothing` — `render_layout` з `pinned: vec![]`, `mic: None` → `""` (як зараз).
  - `mic_section_follows_output_and_selects_all_devices` — без закріплень, `mic: Some(Mic { preset: <mic_clean>, plugin: None })`: результат починається з `"Stage: post-mix\n# Opti general: balanced\n"`, містить `"Device: all\nStage: capture\n# Opti mic: mic_clean\nPreamp: "`; рядок `Stage: capture` іде після останнього фільтра загального пресета.
  - `mic_section_with_pins_keeps_device_sections` — одне закріплення + mic: порядок `Stage: post-mix` → `Device: {guid}` → … → `Device: all` → `Stage: capture`.
  - `plugin_line_goes_first_in_the_mic_section` — `plugin: Some("VSTPlugin: Library \"Opti\\x.dll\" ChunkData \"QUJD\"")` стоїть одразу після `# Opti mic: …` і перед `Preamp:`.
  - `mic_marker_cannot_inject_commands` — пресет з `id = "mic\nInclude: evil.txt"` → у тексті немає рядка, що починається з `Include:`; `parse_mic` повертає `"micInclude: evil.txt"` (керувальні символи прибрано, як `one_line`).
  - `parse_mic_reads_the_marker` — `parse_mic("…\n# Opti mic: mic_radio\n…") == Some("mic_radio")`; без маркера — `None`.

- [ ] **Step 2: Тести в `engine.rs`**
  - `config_without_mic_is_byte_identical` — `apply_layout` без закріплень і без mic → `config.txt == CONFIG_TEXT`.
  - `config_with_mic_is_managed_and_reports_both_presets` — з mic: `is_managed()`, `current() == Some("balanced")` (з `opti-preset.txt`), `mic_current() == Some("mic_clean")`, у `config.txt` є `LAYOUT_MARKER`.

- [ ] **Step 3: Запустити — тести падають** (`cargo test -p opti-core audio::`), бо `Mic`/`parse_mic`/`mic_current` немає.

- [ ] **Step 4: Реалізувати.** `render_layout`: якщо `pinned` порожній і `mic` = `None` → `""`. Інакше: при `mic.is_some()` — `"Stage: post-mix\n"`; далі наявні секції пристроїв; якщо закріплень немає, а mic є — `GENERAL_MARKER` + `body(general)` без `Device:`; наприкінці при mic — блок з Ruling 1. `Engine::apply_layout` не змінюється (секції непорожні → режим per-device). `mic_current` — як `device_presets`: читає `config.txt`, вимагає `LAYOUT_MARKER`, `apo::parse_mic`.

- [ ] **Step 5: Тести проходять; clippy чистий.**

- [ ] **Step 6: Коміт** `Звук: конфіг ділиться на вивід і мікрофон (Stage)`.

---

### Task 2: Ядро — мікрофонні пресети й підсилення

**Files:**
- Modify: `crates/opti-core/src/audio/library.rs` (`Category::Mic`, `Preset::gain`, `preamp()`, санітизація)
- Modify: `crates/opti-core/src/audio/edit.rs` (`MAX_VOLUME`, `step_volume`)
- Modify: `crates/opti-core/src/audio/apo.rs` (`body` пише `Preamp` з `gain`; `render_export` теж)
- Modify: `data/presets.json`, `data/locales/uk.json`, `data/locales/en.json`
- Test: у тих самих файлах

**Interfaces:**
- Produces:
  ```rust
  pub enum Category { Music, Games, Voice, Fix, Mic, Custom }   // id "mic", ключ "cat.mic"
  pub struct Preset { …, #[serde(default, skip_serializing_if = "is_zero")] pub gain: f64 }
  impl Preset { pub fn preamp(&self) -> f64 /* auto_preamp(filters) + gain */ }
  pub const MAX_VOLUME: f64 = 20.0;                     // edit.rs
  pub fn step_volume(gain: f64, steps: i32) -> f64;     // крок 1 дБ, у межах ±MAX_VOLUME
  ```

**Пресети (точно так; `hp` — `high_pass`, `lp` — `low_pass`, `pk` — `peak`, `hs` — `high_shelf`):**

| id | фільтри (fc, gain, q) | gain | uk назва / опис |
|---|---|---|---|
| `mic_clean` | hp 80 q0.71; pk 250 −2 q1; pk 3000 +3 q1 | 0 | «Чистий голос» / «Прибирає гуркіт і бубнявість, додає розбірливості» |
| `mic_rumble` | hp 100 q0.71 | 0 | «Без гуркоту» / «Зрізає низ: стук по столу, вітер, вентилятор» |
| `mic_hum` | hp 40 q0.71; pk 50 −12 q10; pk 100 −12 q10; pk 150 −9 q10 | 0 | «Без гулу 50 Гц» / «Прибирає мережевий гул і його гармоніки» |
| `mic_calls` | hp 100 q0.71; pk 200 −3 q1; pk 2500 +3 q1; hs 8000 −2 q0.71 | 0 | «Для дзвінків» / «Голос чіткий і рівний у Discord, Teams, Zoom» |
| `mic_radio` | hp 300 q0.71; lp 3400 q0.71; pk 1500 +4 q1 | 0 | «Радіоголос» / «Звук рації чи старого радіо» |
| `mic_quiet` | hp 80 q0.71 | +9 | «Тихий мікрофон» / «Підсилює слабкий мікрофон на 9 дБ» |
| `mic_headset` | hp 120 q0.71; pk 400 −3 q1; pk 3500 +4 q1.2; hs 7000 +2 q0.71 | 0 | «Дешева гарнітура» / «Компенсує глухий звук простих гарнітур» |

Англійські назви — `Clean voice`, `No rumble`, `No 50 Hz hum`, `For calls`, `Radio voice`, `Quiet mic`, `Cheap headset`; описи — переклад українських. `cat.mic`: «Мікрофон» / «Microphone».

- [ ] **Step 1: Тести**
  - `library.rs`: `builtin_has_seven_mic_presets` (категорія `Mic`, id з таблиці); `gain_is_added_to_auto_preamp` (`mic_quiet.preamp() == 9.0`; пресет з `pk 1000 +6` і `gain 2` → `-6 + 2 = -4`); `broken_gain_is_sanitized` (JSON власного пресета з `"gain": 1e400` → 0; `"gain": 50` → 20); `zero_gain_is_not_written` (серіалізація пресета з `gain 0` не містить `"gain"`).
  - `edit.rs`: `step_volume_moves_by_one_db_and_stops_at_limits` (`step_volume(0.0, 3) == 3.0`, `step_volume(19.0, 5) == 20.0`, `step_volume(-19.5, -1) == -20.0`).
  - `apo.rs`: `preamp_line_includes_gain` (`render(mic_quiet)` містить `"Preamp: 9 dB"`).

- [ ] **Step 2: Тести падають.**
- [ ] **Step 3: Реалізувати** (поле, категорія, `step_volume`, рядки JSON і перекладів). Санітизація `gain` — там само, де `sanitize_filters` для власних пресетів і `from_apo` (імпорт ставить `gain = 0`).
- [ ] **Step 4: Тести (`cargo test --workspace`) і clippy.** Тест `both_dictionaries_have_the_same_keys` має пройти.
- [ ] **Step 5: Коміт** `Звук: сім пресетів для мікрофона і підсилення`.

---

### Task 3: Ядро — налаштування мікрофона й дії над ним

**Files:**
- Modify: `crates/opti-core/src/settings.rs` (`MicSound`, `SoundSettings::mic`, `Settings::forget_preset`)
- Modify: `crates/opti-core/src/audio/control.rs` (`Devices::mic_apo`, `MicMove`, `perform_mic`, `preview_mic`; `perform`/`preview` додають секцію мікрофона)
- Create: `crates/opti-core/src/audio/denoise.rs` — лише тип рівня (рендер — задача 8)
- Modify: `crates/opti-core/src/audio/mod.rs` (`pub mod denoise;`)
- Test: у тих самих файлах

**Interfaces:**
- Produces:
  ```rust
  // denoise.rs
  #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
  #[serde(rename_all = "snake_case")]
  pub enum Level { #[default] Off, Light, Medium, Strong }

  // settings.rs
  #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
  pub struct MicSound {
      pub preset: String,                 // типово "flat"
      #[serde(default, skip_serializing_if = "Option::is_none")]
      pub last_preset: Option<String>,    // для обходу; FLAT не запам'ятовується
      #[serde(default)]
      pub denoise: Level,
  }
  pub struct SoundSettings { …, #[serde(default, skip_serializing_if = "MicSound::is_default")] pub mic: MicSound }

  // control.rs
  pub struct Devices<'a> { pub playing, pub all, pub mic_apo: bool, pub plugin: Option<&'a str> }
  pub enum MicMove { Apply(String), Bypass, Denoise(Level) }
  pub fn perform_mic(engine: &Engine, library: &Library, sound: &mut SoundSettings,
                     action: &MicMove, devices: Devices) -> Result<String, Failure>; // id пресета мікрофона
  pub fn preview_mic(engine: &Engine, library: &Library, sound: &SoundSettings,
                     draft: &Preset, devices: Devices) -> Result<(), Failure>;
  ```
  `Devices::plugin` — готовий рядок `VSTPlugin:` для поточного рівня або `None` (рахує застосунок через задачу 8; ядро лише вставляє). Секція мікрофона додається в **кожен** запис конфігу (`perform`, `preview`, `perform_mic`, `preview_mic`), коли `devices.mic_apo`; винести складання `Layout` в одну приватну функцію.

- [ ] **Step 1: Тести** (у `control.rs`, на тимчасовій теці, як `Rig`):
  - `output_switch_writes_flat_mic_section_when_mic_has_apo` — `mic_apo = true`, мікрофон не налаштовано, `perform(Apply("bass"))` → `engine.mic_current() == Some("flat")`; у `config.txt` пресет `bass` стоїть до `Stage: capture`.
  - `output_switch_keeps_mic_preset_and_plugin` — `sound.mic.preset = "mic_clean"`, `plugin = Some("VSTPlugin: …")`; `perform(Step(1))` → `mic_current() == Some("mic_clean")`, рядок плагіна є.
  - `mic_switch_keeps_pinned_outputs` — закріплені навушники `voice`; `perform_mic(Apply("mic_radio"))` → `written(HEADPHONES) == Some("voice")`, `mic_current() == Some("mic_radio")`, `sound.mic.last_preset == Some("mic_radio")`.
  - `mic_bypass_toggles_flat_and_back` — `mic_radio` → `Bypass` → `flat` → `Bypass` → `mic_radio`; `Bypass` без `last_preset` → `Err(Failure::NoFavorites)` (лише повторне використання варіанта, нового не додаємо).
  - `mic_switch_without_mic_apo_fails_cleanly` — `mic_apo = false` → `perform_mic` → `Err(Failure::Unknown)`, конфіг не змінено.
  - `unknown_mic_preset_changes_nothing` — `Apply("nope")` → `Err(Unknown)`, `sound.mic` без змін.
  - `mic_preview_does_not_touch_memory` — `preview_mic(draft)` → `mic_current() == Some(draft.id)`, `sound.mic` без змін.
  - `no_mic_apo_keeps_config_byte_identical` — `mic_apo = false`, без закріплень → `config.txt == CONFIG_TEXT`.
  - У `settings.rs`: `old_settings_without_mic_load_with_flat` (JSON без `"mic"` → `mic.preset == "flat"`, `denoise == Off`); `default_mic_is_not_written`; `forgetting_a_preset_resets_the_mic` (`forget_preset("custom_3")` при `mic.preset == "custom_3"` → `"flat"`, `last_preset` чиститься як у `forget`).
- [ ] **Step 2: Тести падають.**
- [ ] **Step 3: Реалізувати.** `MicMove::Denoise(level)` лише змінює `sound.mic.denoise` і переписує конфіг (рядок плагіна для нового рівня передає застосунок у `devices.plugin` — ядро не вирішує, чи є DLL).
- [ ] **Step 4: Тести і clippy.**
- [ ] **Step 5: Коміт** `Звук: пресет мікрофона в налаштуваннях і діях`.

---

### Task 4: Ядро — увімкнення й вимкнення Equalizer APO на пристрої (план операцій)

**Files:**
- Create: `crates/opti-core/src/audio/fx.rs`
- Modify: `crates/opti-core/src/audio/mod.rs` (`pub mod fx;`)
- Test: `crates/opti-core/src/audio/fx.rs` (`#[cfg(test)]`)

**Interfaces:**
- Produces:
  ```rust
  pub const PRE_MIX: &str = "{EACD2258-FCAC-4FF4-B36D-419E924A6D79}";
  pub const POST_MIX: &str = "{EC1CC9CE-FAED-4822-828A-82A81A6F018F}";
  pub const LFX: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},1";   // GFX ,2  SFX ,5  MFX ,6  EFX ,7
  pub const MULTI: [&str; 3];   // ,13 ,14 ,15 — лише для вибору режиму
  pub const MODES: [&str; 3];   // "{d3993a3f-99c2-4402-b5ec-a92a0367664b},5" / ,6 / ,7 — для SFX / MFX / EFX
  pub const DEFAULT_MODE: &str = "{C18E2F7E-933D-4965-B7D1-1EEF228D2AF3}";
  pub const DISABLE_ENHANCEMENTS: &str = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},5";
  pub const TITLE: &str = "{b725f130-47ef-101a-a5f1-02608c9eebac},10";   // значення "Equalizer APO"
  pub const COMBINED: &str = "{b3f8fa53-0004-438e-9003-51a46e139bfc},41"; // у Properties
  pub const NO_KEY: &str = "!KEY"; pub const NO_VALUE: &str = "!VALUE"; pub const VERSION: &str = "2";

  #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
  pub enum Flow { Render, Capture }

  /// Що зараз у реєстрі пристрою (читає opti-win).
  #[derive(Debug, Clone, Default, PartialEq)]
  pub struct Snapshot {
      pub fx_exists: bool,
      pub fx: BTreeMap<String, String>,      // рядкові значення FxProperties, імена в нижньому регістрі
      pub fx_names: BTreeSet<String>,        // імена ВСІХ значень FxProperties (для «є/немає»), нижній регістр
      pub combined: bool,                    // Properties має COMBINED
      pub child: Option<BTreeMap<String, String>>, // HKLM\SOFTWARE\EqualizerAPO\Child APOs\{guid}
      pub legacy_child: bool,                // є значення {guid} просто в «Child APOs» (старий формат)
  }

  #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
  pub enum Key { Fx, Child, ChildRoot }

  #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
  pub enum Op {
      CreateKey(Key),
      SetString { key: Key, name: String, value: String },
      SetMulti { key: Key, name: String, values: Vec<String> },
      DeleteValue { key: Key, name: String },   // лише якщо значення є — план уже це перевірив
      DeleteKey(Key),
      DeleteKeyIfEmpty(Key),
  }

  #[derive(Debug, Clone, PartialEq, Eq)]
  pub enum Refusal { AlreadyInstalled, NotInstalled, LegacyInstall, NewerVersion }

  pub fn installed(s: &Snapshot) -> bool;                      // будь-яке з 5 GUID-значень = PRE_MIX чи POST_MIX
  pub fn install(flow: Flow, s: &Snapshot) -> Result<Vec<Op>, Refusal>;
  pub fn uninstall(flow: Flow, s: &Snapshot) -> Result<Vec<Op>, Refusal>;
  ```

**Алгоритм (перенести точно; порівняння GUID — без урахування регістру):**
- Режим для невстановленого пристрою: якщо `FxProperties` існує і має LFX або GFX і не має жодного з SFX, MFX, EFX, MULTI → `LfxGfx`; інакше якщо `combined` → `SfxMfx`; інакше `SfxEfx`. Якщо `FxProperties` не існує → `SfxEfx` (бо `isWindowsVersionAtLeast(6,3)` істина, а умова LFX/GFX хибна).
- Оригінали (5 імен LFX…EFX): ключа немає → усі `!KEY`; значення немає або воно = PRE_MIX/POST_MIX → `!VALUE`; інакше рядок як є.
- `install`: `CreateKey(ChildRoot)`, `CreateKey(Child)`. Якщо ключа немає: `CreateKey(Fx)`, `SetString(Fx, TITLE, "Equalizer APO")`, 5 × `SetString(Child, <ім'я>, "!KEY")`. Інакше 5 × `SetString(Child, <ім'я>, <оригінал або "!VALUE">)`. Далі `SetString(Child, "PreMixChild", pre)`, `SetString(Child, "PostMixChild", post)` (для `Capture` — `""`), `SetString(Child, "AllowSilentBufferModification", "false")`, `DeleteValue(Child, "DisableAutomaticAdjustment")` лише якщо `child` його має, `SetString(Child, "Version", "2")`. Потім за режимом:
  - `LfxGfx`: `SetString(Fx, LFX, PRE_MIX)`; для `Render` — `SetString(Fx, GFX, POST_MIX)`; видалити наявні SFX, MFX, EFX.
  - `SfxMfx`: видалити наявні LFX, GFX; `SetString(Fx, SFX, PRE_MIX)` + `SetMulti(Fx, MODES[0], [DEFAULT_MODE])`, якщо `MODES[0]` немає; для `Render` — те саме для MFX з `MODES[1]`; EFX не чіпати.
  - `SfxEfx`: видалити наявні LFX, GFX; SFX як вище; для `Render` — EFX з `MODES[2]`; MFX не чіпати.
  - Наприкінці — `DeleteValue(Fx, DISABLE_ENHANCEMENTS)`, якщо є.
- `pre`/`post` (оригінальні APO, які Equalizer APO обгортає; `!KEY`/`!VALUE` → `""`): `LfxGfx` — pre = LFX, post = GFX, а якщо обидва LFX і GFX = `!VALUE` — pre = SFX, post = MFX. `SfxMfx` — pre = SFX, post = MFX; якщо обидва `!VALUE` — pre = LFX, post = GFX. `SfxEfx` — pre = SFX, post = EFX; якщо обидва `!VALUE` — pre = LFX, post = GFX.
- `uninstall`: `legacy_child` або `child` = `None` → `Err(LegacyInstall)`; `Version` ≠ `"2"` → `Err(NewerVersion)`; не встановлено → `Err(NotInstalled)`. Якщо `child[LFX] == "!KEY"` → `DeleteKey(Fx)`; інакше для кожного з 5 імен: `!VALUE` → `DeleteValue(Fx, ім'я)` (якщо є), інший непорожній → `SetString(Fx, ім'я, оригінал)`. Потім `DeleteKey(Child)`, `DeleteKeyIfEmpty(ChildRoot)`.
- `install` для встановленого → `Err(AlreadyInstalled)`.

- [ ] **Step 1: Тести** (знімки — літерали в тесті):
  - `this_pc_speakers_are_installed_as_sfx_efx` — знімок `{2671aa9f-…}` з цього ПК (FxProperties: SFX = PRE_MIX, EFX = POST_MIX, `MODES` 5/6/7 наявні; child: 5 × `!VALUE`, `PreMixChild`/`PostMixChild` = `""`, `Version` = `"2"`) → `installed` = true; `install` → `Err(AlreadyInstalled)`.
  - `uninstalling_this_pc_speakers_removes_only_eapo_values` — той самий знімок → операції: `DeleteValue(Fx, LFX/GFX/SFX/MFX/EFX)` лише для наявних (SFX, EFX), `DeleteKey(Child)`, `DeleteKeyIfEmpty(ChildRoot)`; жодного `SetString(Fx, …)`.
  - `microphone_without_values_installs_sfx_only` — знімок мікрофона цього ПК (`fx_exists`, жодного з 5 імен і MODES) → `Capture`: `SetString(Fx, SFX, PRE_MIX)`, `SetMulti(Fx, MODES[0], [DEFAULT_MODE])`, child — 5 × `!VALUE`, `PostMixChild = ""`; немає EFX/MFX/GFX-записів.
  - `driver_apos_are_kept_as_children` — рендер-знімок як у `backup_NVIDIA…reg` (SFX = `{C9453E73-8C5C-4463-9984-AF8BAB2F5447}`, MFX = `{13AB3EBD-137E-4903-9D89-60BE8277FD17}`, немає EFX) → режим `SfxEfx`, `PreMixChild = {C9453E73…}`, `PostMixChild = ""` (EFX `!VALUE`, але SFX не `!VALUE` — фолбеку немає), `SetString(Child, MFX-ім'я, {13AB3EBD…})`, MFX у Fx не чіпається.
  - `lfx_gfx_only_driver_stays_lfx_gfx` — Fx має лише LFX і GFX → `SetString(Fx, LFX, PRE_MIX)`, `SetString(Fx, GFX, POST_MIX)`, `PreMixChild` = старий LFX.
  - `combined_bluetooth_device_uses_mfx` — `combined = true`, Fx без значень → MFX = POST_MIX, EFX не чіпається.
  - `missing_fx_key_is_created_and_removed_on_uninstall` — `fx_exists = false` → `CreateKey(Fx)`, `TITLE`, child 5 × `!KEY`; після цього `uninstall` зі знімком, що відповідає результату, → `DeleteKey(Fx)`.
  - `old_install_format_is_refused` — `legacy_child = true` → `uninstall` = `Err(LegacyInstall)`; `Version = "3"` → `Err(NewerVersion)`.
  - `install_then_uninstall_round_trip` — допоміжна функція в тесті `apply(&mut Snapshot, &[Op])` моделює реєстр; для чотирьох знімків вище: `uninstall(install(s))` повертає `fx`, `fx_names` і `fx_exists` до вихідних (крім `TITLE`, який `DeviceSelector` теж не прибирає, і `MODES`, що лишаються — зафіксувати це в тесті явно).
- [ ] **Step 2: Тести падають.**
- [ ] **Step 3: Реалізувати** `fx.rs` (лише чисті функції, без WinAPI).
- [ ] **Step 4: Тести і clippy.**
- [ ] **Step 5: Коміт** `Звук: план увімкнення Equalizer APO на пристрої (як у DeviceSelector)`.

---

### Task 5: WinAPI — пристрої обох напрямків, виконання операцій, перезапуск аудіослужби

**Files:**
- Modify: `crates/opti-win/src/devices.rs` (`Flow`-параметр, `capture_apo_any`, `snapshot`, частота мікрофона)
- Create: `crates/opti-win/src/fxreg.rs` (виконання `Op` на справжньому реєстрі або в пісочниці)
- Create: `crates/opti-win/src/services.rs` (`restart`)
- Modify: `crates/opti-win/src/reg.rs` (за потреби — `create_key`, `set_multi_sz`, `delete_key`, `is_empty`)
- Modify: `crates/opti-win/src/lib.rs`, `crates/opti-win/Cargo.toml` (`Win32_System_Services`)
- Test: `fxreg.rs`, `devices.rs` (`#[cfg(test)]`)

**Interfaces:**
- Consumes: `opti_core::audio::fx::{Flow, Snapshot, Op, Key}` (задача 4).
- Produces:
  ```rust
  // devices.rs
  pub struct Device { pub id, pub name, pub apo: bool }          // без змін
  pub struct FlowDevice { pub guid: String, pub name: String, pub flow: Flow, pub apo: bool, pub sample_rate: Option<u32> }
  pub fn list_flow(flow: Flow) -> Vec<FlowDevice>;               // лише активні (DeviceState = 1), за назвою
  pub fn capture_apo_any() -> bool;                              // хоч один активний мікрофон має APO
  pub fn snapshot(flow: Flow, guid: &str) -> Snapshot;           // з урахуванням пісочниці
  // fxreg.rs
  pub const SANDBOX_ENV: &str = "OPTI_FX_SANDBOX";
  pub fn apply(flow: Flow, guid: &str, ops: &[Op]) -> Result<(), String>; // перша помилка зупиняє й повертає текст
  pub fn backup(flow: Flow, guid: &str) -> serde_json::Value;    // знімок для Ruling 6
  // services.rs
  pub fn restart(name: &str, timeout_ms: u32) -> Result<(), u32>;
  ```

**Рішення:** шляхи — `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\{Render|Capture}\{guid}\FxProperties`, `…\{guid}\Properties`, `HKLM\SOFTWARE\EqualizerAPO\Child APOs[\{guid}]`. У пісочниці (`OPTI_FX_SANDBOX=1`) кожен такий шлях перетворюється на `HKCU\Software\Opti\sandbox\fx\<шлях без «HKLM\»>`, і `snapshot`, і `apply` працюють там. Частота — байти 12..16 значення `{f19f064d-082c-4e27-bc73-6882a1bb8e4c},0` у `Properties` (WAVEFORMATEX після 8 байт заголовка). `guid` перевіряти тією самою умовою, що `apo::device_pattern` (36 символів hex і «-», у фігурних дужках), інакше — помилка без запису.

- [ ] **Step 1: Тести (лише пісочниця HKCU)**
  - `sandbox_round_trip_restores_the_device` — створити в пісочниці рендер-пристрій як `backup_NVIDIA…reg` (Fx: SFX, MFX); `snapshot` → `fx::install` → `apply` → новий `snapshot` показує `installed`; `fx::uninstall` → `apply` → `snapshot` збігається з першим (з винятками, зафіксованими в задачі 4). Наприкінці тест видаляє `HKCU\Software\Opti\sandbox\fx`.
  - `invalid_guid_is_rejected` — `apply(Render, "{x}\\..\\Run", …)` → `Err`, у реєстрі нічого.
  - `sample_rate_is_read_from_the_format` — розбір байтів: функція `sample_rate(&[u8]) -> Option<u32>` на зразку 48000/2/16 → `Some(48000)`; закороткий масив → `None`.
- [ ] **Step 2: Тести падають.**
- [ ] **Step 3: Реалізувати.** `services::restart`: `OpenSCManagerW` → `OpenServiceW(SERVICE_STOP | SERVICE_START | SERVICE_QUERY_STATUS)` → `ControlService(STOP)` → опитувати `QueryServiceStatus` кожні 100 мс до `SERVICE_STOPPED` або тайм-ауту → `StartServiceW`. Залежні служби Windows перезапускає сама.
- [ ] **Step 4: Тести і clippy.** Переконатися, що справжній `HKLM` тести не відкривають на запис (пошук `Hive::LocalMachine` у тестах).
- [ ] **Step 5: Коміт** `WinAPI: пристрої виводу й вводу, зміни Equalizer APO в реєстрі, перезапуск аудіослужби`.

---

### Task 6: Помічник із правами — `--fx-devices`

**Files:**
- Create: `crates/opti-app/src/fxdevices.rs` (запит, виконання тут або через UAC, результат)
- Modify: `crates/opti-app/src/main.rs` (прапорець `fxdevices::FLAG`, як `tweakstate::FLAG`)
- Test: `fxdevices.rs`

**Interfaces:**
- Consumes: `fx::{install, uninstall, Flow}`, `devices::snapshot`, `fxreg::{apply, backup}`, `services::restart`, `system::run_elevated`, `state::data_dir`.
- Produces:
  ```rust
  pub const FLAG: &str = "--fx-devices";
  #[derive(Serialize, Deserialize)] pub struct Change { pub flow: Flow, pub guid: String, pub enable: bool }
  #[derive(Serialize, Deserialize)] pub enum Task { Devices(Vec<Change>), InstallPlugin { from: PathBuf } }
  #[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
  pub struct Outcome { pub done: Vec<String>, pub errors: Vec<(String, String)>, pub cancelled: bool, pub restarted: bool }
  pub fn run(task: Task) -> Outcome;     // з фонового потоку; сам вирішує: тут (є права / пісочниця) чи через UAC
  pub fn run_helper(request_file: &str); // тіло помічника
  ```
  `InstallPlugin { from }`: `from` — лише файл у теці даних (`state::data_dir()`), копіюється в `<InstallPath>\VSTPlugins\Opti\` (тека створюється). `InstallPath` — з `HKLM\SOFTWARE\EqualizerAPO\InstallPath`, а при `OPTI_APO_DIR` — батьківська тека `OPTI_APO_DIR`.

- [ ] **Step 1: Тести**
  - `helper_paths_accept_only_the_data_folder` — як у `tweakstate` (той самий `helper_paths` — винести спільну функцію в `tweakstate` як `pub(crate)` або повторно використати; дублювати не можна).
  - `plugin_source_must_be_inside_the_data_folder` — `InstallPlugin { from: "C:\\Windows\\x.dll" }` → помилка без копіювання.
  - `refusals_become_readable_errors` — `Refusal::LegacyInstall` → `errors` з ключем `fx.err.legacy`; `AlreadyInstalled`/`NotInstalled` — не помилка, а `done` (стан уже такий, як просили).
  - `sandbox_runs_without_uac_and_without_service_restart` — з `OPTI_FX_SANDBOX=1`: `run(Task::Devices([…]))` на пристрої з пісочниці → `done` непорожній, `restarted == false`.
  - `cancelled_or_silent_helper_is_not_success` — чиста функція `fn outcome_from(code: Option<u32>, result: Option<&str>, asked: &[Change]) -> Outcome`: `code = None` (UAC скасовано) → `cancelled = true`, `done` порожній; `code = Some(0)`, але файлу результату немає або він зіпсований → кожна зміна в `errors` з `fx.err.write`, а не в `done`.
- [ ] **Step 2: Тести падають.**
- [ ] **Step 3: Реалізувати.** Порядок у помічнику для кожного `Change`: `snapshot` → `install`/`uninstall` → `backup` у `fx-backup\<guid>-<час>.json` → `apply`. Після хоча б однієї успішної зміни (не в пісочниці) — `services::restart("Audiosrv", 10_000)`, `restarted = true`. Скасований UAC → `cancelled = true`, нічого не змінено.
- [ ] **Step 4: Тести і clippy.**
- [ ] **Step 5: Коміт** `Звук: помічник із правами вмикає Equalizer APO на пристроях`.

---

### Task 7: Інтерфейс — вкладки «Вивід / Ввід» і вікно «Пристрої»

**Files:**
- Modify: `crates/opti-app/ui/sound.slint` (глобал `Sound`: `tab`, рядки пристроїв, діалог; компоненти `SoundTabs`, `DevicesDialog`)
- Modify: `crates/opti-app/src/ui.rs` (`fill`: фільтр списку за вкладкою; колбеки)
- Modify: `crates/opti-app/src/state.rs` (`device_snapshot` завжди повертає й `mic_apo`; `App::mic_view`)
- Modify: `crates/opti-app/ui/main.slint` (Esc закриває `DevicesDialog`, як інші діалоги)
- Modify: `data/locales/uk.json`, `data/locales/en.json`

**Interfaces:**
- Consumes: `devices::list_flow`, `devices::capture_apo_any`, `fxdevices::run`.
- Produces (Slint):
  ```slint
  export struct FxDeviceRow { guid: string, name: string, on: bool, changed: bool }
  // у global Sound:
  in-out property <string> tab: "output";
  in property <[FxDeviceRow]> fx-devices;
  in property <bool> fx-open;
  in property <bool> fx-busy;
  in property <string> fx-status;
  callback tab-changed();
  callback open-devices();
  callback toggle-device(string);   // guid; лише позначає, застосовує «Застосувати»
  callback apply-devices();
  callback close-devices();
  callback open-device-selector();
  ```

**Вигляд:** над рядом карток — дві «пігулки» сталої ширини (`Segmented`-подібно, як фільтр «Усі / Рекомендовані» в `tweaks.slint`): «Вивід» і «Ввід». Вікно «Пристрої» — картка посередині із затемненням (як `FavoritesOrder`): заголовок «Пристрої виводу» / «Мікрофони», рядки «назва · перемикач», під ними примітка «Потрібні права адміністратора. Після змін Windows перезапустить звук на кілька секунд», кнопки «Застосувати» (primary, неактивна без змін або під час роботи), «Скасувати», текстове посилання «Відкрити DeviceSelector». Кнопка «Пристрої…» — у картці «Рушій» на обох вкладках.

- [ ] **Step 1: Тести (Rust, без вікна)** — у `state.rs`: `mic_tab_lists_flat_mic_and_custom_only` (функція `fn listed(tab: &str, p: &Preset) -> bool`: `flat` і `Mic` і `Custom` на `"input"`; усе, крім `Mic`, на `"output"`).
- [ ] **Step 2: Реалізувати** розмітку, `fill` (вкладка «Ввід» показує поточний пресет мікрофона як активний; Hero — розглянутий пресет вкладки), колбеки. `apply-devices` запускає `fxdevices::run` у фоновому потоці, `fx-busy = true`; після — `fx-status` (тексти: `fx.done` «Готово. Якщо звук не змінився — перезавантажте ПК», `fx.cancelled` «Нічого не змінено: доступ не надано», `fx.err.legacy`, `fx.err.write` «Не вдалося змінити пристрій: {name}. Спробуйте DeviceSelector»), список перечитується. `open-device-selector` — `system::open(<InstallPath>\DeviceSelector.exe)`.
- [ ] **Step 3: `cargo test --workspace`, clippy.**
- [ ] **Step 4: Знімки** `--screenshot` з `OPTI_APO_DIR` на підставну теку і `OPTI_FX_SANDBOX=1`: «Звук» на обох вкладках і з відкритим вікном пристроїв у 980×640 і 1400×900, темна й світла теми. Перевірити збільшеними знімками: нічого не обрізане, пігулки однакової ширини, текст чіткий.
- [ ] **Step 5: Коміт** `Звук: вкладки «Вивід / Ввід» і вибір пристроїв в Opti`.

---

### Task 8: Ядро — рядок шумоприглушення для конфігу

**Files:**
- Modify: `crates/opti-core/src/audio/denoise.rs`
- Test: там само

**Interfaces:**
- Produces:
  ```rust
  pub const PLUGIN_DIR: &str = "Opti";              // підтека VSTPlugins
  pub const PLUGIN_FILE: &str = "rnnoise_stereo.dll"; // уточнити в задачі 9 за вмістом архіву
  impl Level { pub fn threshold(self) -> Option<f32>; } // Off → None, 0.50 / 0.80 / 0.92
  pub fn chunk(threshold: f32) -> Vec<u8>;          // формат JUCE copyXmlToBinary
  pub fn config_line(level: Level) -> Option<String>; // None для Off
  ```

**Формат `chunk` (JUCE `AudioProcessor::copyXmlToBinary`):** `u32 LE 0x21324356`, `u32 LE len(xml)`, байти XML у UTF-8, байт `0`. (JUCE пише в друге слово `розмір_блоку − 9`, а `розмір_блоку = 8 + len(xml) + 1`, тобто саме `len(xml)` — без завершального нуля.) XML (в один рядок, саме так):
`<?xml version="1.0" encoding="UTF-8"?> <RNNoise><PARAM id="vad_threshold" value="0.8"/><PARAM id="vad_grace_period" value="20"/><PARAM id="vad_retroactive_grace_period" value="0"/></RNNoise>`
(число порога — без зайвих нулів, як `apo::number`). Чи приймає плагін саме такий XML, підтверджує лише жива перевірка (задача 12, крок 4).
`config_line` = `VSTPlugin: Library "Opti\rnnoise_stereo.dll" ChunkData "<base64 без переносів>"` (стандартний алфавіт з `=`; свій кодер на ~20 рядків — нових залежностей не додаємо).

- [ ] **Step 1: Тести**
  - `chunk_has_juce_header` — перші 4 байти `56 43 32 21`, друге слово = довжина XML, останній байт 0, між ними — XML із `vad_threshold" value="0.8"`.
  - `off_writes_no_plugin` — `config_line(Off) == None`.
  - `config_line_is_one_safe_line` — `config_line(Strong)` не містить `\n`/`\r`, починається з `VSTPlugin: Library "Opti\rnnoise_stereo.dll" ChunkData "`, base64 декодується назад у `chunk(0.92)` (декодер — лише в тесті).
  - `base64_matches_known_vectors` — `"" → ""`, `"f" → "Zg=="`, `"fo" → "Zm8="`, `"foo" → "Zm9v"`.
- [ ] **Step 2: Тести падають.** — **Step 3: Реалізувати.** — **Step 4: Тести і clippy.**
- [ ] **Step 5: Коміт** `Звук: налаштування шумоприглушення RNNoise для конфігу`.

---

### Task 9: Завантаження плагіна шумоприглушення

**Files:**
- Create: `crates/opti-app/src/denoiseplugin.rs`
- Modify: `crates/opti-win/Cargo.toml` (`Win32_Security_Cryptography`, якщо SHA-256 через `BCrypt*`) і новий `crates/opti-win/src/hash.rs` (`sha256_file(path) -> Option<[u8; 32]>`)
- Test: `hash.rs`, `denoiseplugin.rs`

**Interfaces:**
- Consumes: `fxdevices::run(Task::InstallPlugin { from })`, `denoise::{PLUGIN_DIR, PLUGIN_FILE}`.
- Produces:
  ```rust
  pub const URL: &str = "https://github.com/werman/noise-suppression-for-voice/releases/download/v1.10/win-rnnoise.zip";
  pub const SHA256: &str = "<вписати>";            // хеш архіву v1.10
  pub const DLL_IN_ZIP: &str = "<вписати>";        // відносний шлях 64-бітної VST2-стерео-DLL в архіві
  pub fn installed() -> bool;                      // <InstallPath>\VSTPlugins\Opti\PLUGIN_FILE існує
  pub enum Fail { Download, Hash, Unpack, Missing, Copy(String), Cancelled }
  pub fn install() -> Result<(), Fail>;            // з фонового потоку
  ```

- [ ] **Step 1: З'ясувати й вписати сталі.** Один раз завантажити архів у scratchpad-теку (окрема порожня тека, нічого з архіву не запускати), порахувати SHA-256 (`certutil -hashfile <zip> SHA256`), розпакувати `tar -xf` в окрему теку, знайти 64-бітну VST2-DLL стерео (перевірити заголовок PE: машина `0x8664`; VST2 — експорт `VSTPluginMain`, перевірка — `strings`/`objdump -p`). Вписати `SHA256`, `DLL_IN_ZIP`, за потреби виправити `denoise::PLUGIN_FILE`. Записати знахідки коротко в журнал задачі.
- [ ] **Step 2: Тести** — `hash.rs`: `sha256_of_abc` (файл з `abc` → `ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad`). `denoiseplugin.rs`: `wrong_hash_is_rejected_and_nothing_is_copied` (функція `verify_and_pick(zip: &Path, unpacked: &Path, expected: &str) -> Result<PathBuf, Fail>` на підставних файлах).
- [ ] **Step 3: Реалізувати** `install`: тимчасова тека `%TEMP%\opti-rnnoise-<pid>` → `curl.exe -L --fail --silent --show-error -o …` (тайм-аут 120 с через `wait_timeout` на дочірньому процесі; вікно консолі приховане `CREATE_NO_WINDOW`) → хеш → `tar.exe -xf … -C …` → `verify_and_pick` → копія DLL у `state::data_dir()\plugins\` → якщо тека `VSTPlugins\Opti` доступна для запису — копія напряму, інакше `fxdevices::run(InstallPlugin { from })` → тимчасову теку прибрати.
- [ ] **Step 4: Тести і clippy.** Живе завантаження в тестах не виконується.
- [ ] **Step 5: Коміт** `Звук: завантаження шумоприглушення RNNoise на вимогу`.

---

### Task 10: Інтерфейс — вкладка «Ввід»: мікрофон, підсилення, шумоприглушення

**Files:**
- Modify: `crates/opti-app/ui/sound.slint` (`MicCard` замість `QuickCard` + `HotkeyCard` на вкладці «Ввід»; повзунок «Гучність» у редакторі)
- Modify: `crates/opti-app/src/state.rs` (`App::perform_mic`, `App::mic_devices`, рядок плагіна для `Devices`)
- Modify: `crates/opti-app/src/editor.rs` (`Draft::flow`, попередній перегляд і повернення — на вкладку, з якої почали; `step_volume`)
- Modify: `crates/opti-app/src/ui.rs`, `data/locales/*.json`

**Interfaces:**
- Consumes: `control::{perform_mic, preview_mic, MicMove}`, `denoise::{Level, config_line}`, `denoiseplugin::{installed, install}`, `devices::list_flow(Capture)`.
- Produces (Slint, у `global Sound`):
  ```slint
  in property <string> mic-name;          // назви мікрофонів з APO через « · »; порожньо — немає
  in property <string> mic-preset-name;
  in property <bool> mic-bypassed;
  in property <int> denoise-level;        // 0..3
  in property <bool> denoise-ready;       // DLL на місці
  in property <bool> denoise-busy;
  in property <string> denoise-status;
  in property <bool> mic-rate-warning;    // хоч один мікрофон з APO не 48 кГц
  in property <string> sel-volume;        // «+9 дБ» — лише на вкладці «Ввід»
  callback mic-bypass();
  callback set-denoise(int);
  callback install-denoise();
  callback open-sound-settings();         // mmsys.cpl, вкладка «Запис»: `control mmsys.cpl,,1`
  callback volume-step(int);
  ```

**Вигляд `MicCard`:** заголовок «Мікрофон»; рядок назв мікрофонів; «Зараз: <пресет>» і кнопка «Без обробки» / «Повернути обробку»; блок «Шумоприглушення» — чотири пігулки сталої ширини «Вимк · Легке · Середнє · Сильне»; якщо `!denoise-ready` — замість пігулок кнопка «Завантажити (36 МБ)» і рядок «RNNoise · GPL-3.0 · github.com/werman/noise-suppression-for-voice»; при `mic-rate-warning` — попередження з Ruling 10 і кнопка «Налаштування звуку». Якщо мікрофонів з Equalizer APO немає — картка показує «Equalizer APO ще не обробляє мікрофон» і кнопку «Обрати мікрофон» (відкриває вікно з задачі 7 на вкладці «Ввід»). На вкладці «Ввід» нижній ряд: `MicCard` (розтягується) + `EngineCard`.

- [ ] **Step 1: Тести (Rust)** — `editor.rs`: `draft_started_on_input_previews_the_mic` (стан `Draft { flow: Input }` → `App::preview` викликає мікрофонну гілку; перевірити через `control::preview_mic` на тимчасовій теці або винести вибір у чисту функцію `fn preview_target(flow) -> Flow` і тестувати її); `state.rs`: `plugin_line_only_when_dll_is_present` (`fn plugin_for(level, installed: bool) -> Option<String>`: `installed = false` → `None` для будь-якого рівня).
- [ ] **Step 2: Реалізувати.** Клік по пресету на вкладці «Ввід» → `perform_mic(Apply)`. Редактор, відкритий на «Ввід», чути на мікрофоні; «Скасувати» повертає попередній пресет мікрофона. `install-denoise` — фоновий потік, `denoise-busy`, після успіху — `denoise-ready = true` і конфіг переписується з поточним рівнем.
- [ ] **Step 3: `cargo test --workspace`, clippy.**
- [ ] **Step 4: Знімки** вкладки «Ввід» (підставні теки, пісочниця): мікрофона немає; мікрофон є, плагіна немає; плагін є, рівень «Середнє»; попередження про 48 кГц; редактор з повзунком «Гучність». 980×640 і 1400×900, обидві теми; перевірка збільшеними знімками.
- [ ] **Step 5: Коміт** `Звук: вкладка «Ввід» — пресети мікрофона, підсилення й шумоприглушення`.

---

### Task 11: Документація

**Files:**
- Modify: `docs/rewrite-plan.md` (розділ 14: новий підрозділ «Етап 5б, частина 2»; розділ 7.5 пп. 10–13 — позначити зроблене; рядок 5б у розділі 8 — що лишилося)
- Modify: `docs/sound-per-device-plan.md` (розділ «Мікрофон і стадії конфігу»: формат з Ruling 1, факти з розділу «Факти» цього плану)

- [ ] **Step 1:** Записати таблицю «Частина / Де / Стан», заміри (розмір exe, пам'ять у треї — `--tray`, 6 с), кількість тестів, що не перевірено вживу.
- [ ] **Step 2: Коміт** `План: етап 5б, частина 2 — журнал`.

---

### Task 12: Жива перевірка на справжньому Equalizer APO (лише з дозволу користувача)

**Не виконувати без явного «ок» користувача.** Перед запитом показати, що саме зміниться.

- [ ] **Step 1:** Резервні копії: тека `D:\Programs\Equalizer APO\config` (хеші файлів), експорт `HKLM\…\MMDevices\Audio\Capture\{949c57b9-…}` і `HKLM\SOFTWARE\EqualizerAPO` (`reg export` у scratchpad).
- [ ] **Step 2:** Попросити дозволу: «Увімкну Equalizer APO на мікрофоні fifine (зміна реєстру пристрою, перезапуск аудіослужби — звук зникне на кілька секунд), потім вимкну й порівняю реєстр із копією».
- [ ] **Step 3:** Після «ок»: увімкнути через Opti → звірити `FxProperties` і `Child APOs` з тим, що зробив би `DeviceSelector` (задача 4); перевірити, що Equalizer APO обробляє мікрофон (запис 5 с через WASAPI з пресетом `Preamp: -20 dB`/`mic_quiet` і без — рівень відрізняється; скрипт у `tools/`, як `apo_measure.ps1`, але для запису); перевірити, що пресет виводу на мікрофон не потрапляє (виводу `deep_bass`, мікрофон `flat` — рівень запису як без обробки).
- [ ] **Step 4:** Шумоприглушення: завантажити плагін через Opti (36 МБ з GitHub — сказати користувачу), рівень «Сильне» → у тиші запис ≈ тиша; журнал Equalizer APO (`EnableTrace`) без помилок «could not be loaded».
- [ ] **Step 5:** Вимкнути мікрофон через Opti → реєстр збігається з копією (крім `TITLE`/`MODES`, якщо ключ існував — так само поводиться `DeviceSelector`). Повернути теку config з копії, звірити хеші.
- [ ] **Step 6:** Записати результат у `docs/sound-per-device-plan.md` і `rewrite-plan.md`; коміт `План: жива перевірка мікрофона`.

## Що свідомо не входить у цей план

- «Звук за програмами» для мікрофона, гарячі клавіші й меню трея для мікрофона, A/B мікрофона.
- Закріплення різних пресетів за різними мікрофонами.
- Власний гейт-плагін (є готовий — RNNoise; повертаємося, лише якщо жива перевірка покаже, що він не годиться).
- Етап 6 («Диск», «Мережа», «Стан ПК») — окремі плани після цього.
