# Етап 6, частина 4а: «Мережа» — сторож з'єднання і Wi-Fi — план реалізації

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Десята вкладка «Мережа» і сторож з'єднання. Сторож працює весь час, поки запущена Opti, зокрема з трею. Кожен обрив він записує в журнал з типом і причиною, сам перепідключає Wi-Fi, а вкладка пропонує виправлення Wi-Fi з відкатом. Жодного PowerShell.

**Architecture:**
- **Логіка без Windows** — `opti-core/src/net/`:
  - автомат сторожа (`watch.rs`);
  - журнал обривів (`journal.rs`);
  - зведення й поради (`advice.rs`);
  - відкат виправлень (`fixes.rs`).
  Тут лише чисті функції з тестами.
- **Windows** — у `opti-win`:
  - `netinfo.rs` — адаптери, маршрут, ICMP, TCP;
  - `wlan.rs` — поточне Wi-Fi, підключення, видимі мережі, профілі, події журналу WLAN;
  - `wifipower.rs` — енергозбереження, PnPCapabilities, перезапуск адаптера.
- **Застосунок** — в `opti-app`:
  - `netwatch.rs` — потік сторожа: живе від запуску до виходу Opti;
  - `netpage.rs` + `ui/net.slint` — вкладка;
  - процес `Opti.exe --net-elevated <файл>` — дії з правами.

**Tech Stack:** Rust (workspace `crates/`), Slint 1.18, `windows-sys` 0.61 (фічі `Win32_NetworkManagement_WiFi`, `Win32_NetworkManagement_IpHelper`, `Win32_System_Power`, `Win32_Devices_DeviceAndDriverInstallation`, `Win32_System_EventLog`, `Win32_Networking_WinSock`).

**Spec:** `docs/superpowers/specs/2026-11-18-network-design.md` (погоджено користувачем 18.11.2026), лише частина 4а. Картки тестів швидкості й DNS (4б) не робимо, і заглушок для них теж немає.

## Global Constraints

- **Жодного `powershell.exe`, `netsh.exe`, `ping.exe`, `cmd.exe`.** Єдиний дочірній процес — `Opti.exe --net-elevated`.
- **Бюджет exe ≤ 13 631 488 байтів** (13 МБ; зараз 12 858 880). Якщо перевищено, контролер зупиняється й питає користувача. Фічі не урізати самовільно.
- **Сторож:**
  - крок **2 с**;
  - обрив — **3 пропуски поспіль**;
  - тайм-аут ICMP **1000 мс**;
  - цілі інтернету — `1.1.1.1` і `8.8.8.8`, обрив лише коли не відповідає жодна;
  - якщо ICMP до них у поточному підключенні не відповів жодного разу, перевірка переходить на TCP `1.1.1.1:443` / `8.8.8.8:443`;
  - пінг шлюзу пропускається, якщо шлюз у поточному підключенні не відповів жодного разу;
  - стрибок між кроками **понад 10 с** (сон ПК) — скидання, а не обрив.
- **Автоперепідключення:**
  - чекати **5 с**, чи Windows підключиться сама;
  - далі спроби з паузами **5, 10, 20, 40, 60, 60 … с**, загалом не довше **600 с** від обриву;
  - лише поки мережа видна й радіо ввімкнене.
- **Причини відключення** (поле `ReasonCode` події 8003 журналу `Microsoft-Windows-WLAN-AutoConfig/Operational`, перевірено на цьому ПК 18.11.2026):
  - `0` — «відключено драйвером»;
  - `3` — «користувач обрав нове підключення»;
  - `5` — «політика автопідключення»;
  - `11` — «зміна стану інтерфейсу» (вимкнення Wi-Fi, режим «У літаку», сон);
  - `13` — «тимчасове відключення».
  **Не перепідключати при `3`, `5`, `11`, `13`.** Перепідключати при `0` і будь-якому іншому коді. Текст причини брати з поля `Reason` події, тобто мовою Windows.
- **Журнал:**
  - файл `<тека даних>/net-journal.json`;
  - зберігати останні **30 днів**, не більше **500** записів;
  - поради «за 7 днів» і «сьогодні» — за місцевим часом.
- **Виправлення Wi-Fi:**
  - енергозбереження: підгрупа `19cbb8fa-5279-450e-9fac-8a3d5fedd0c1`, параметр `12bbebe6-58d6-4636-95bb-3217ef867c1a`, значення `0` («Максимальна продуктивність»); записувати AC і DC в **усі** схеми (`PowerEnumerate`);
  - «Дозволити вимикати пристрій»: `PnPCapabilities` у ключі класу мережевих адаптерів `HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e972-e325-11ce-bfc1-08002be10318}\NNNN`, де `NetCfgInstanceId` = GUID адаптера; «вимкнено» ⇔ `(value & 0x18) == 0x18`; застосувати — `value | 0x18`, після чого перезапустити адаптер;
  - відкат повертає точні попередні значення, а для `PnPCapabilities`, якого не було, видаляє його;
  - збережені значення для відкату — `<тека даних>/net-backup.json`.
- **Перемикачі** `settings.net.watch` і `settings.net.reconnect` за замовчуванням `true`. Вимкнений `watch` означає: потоку немає, пінгів немає, журнал не поповнюється.
- **Тексти.**
  - Коментарі й інтерфейс — українською.
  - Кожен ключ має бути і в `data/locales/uk.json`, і в `data/locales/en.json`.
  - Префікс ключів — `net.`.
- **Розмітка — як у «Стані ПК».**
  - Без `opacity`.
  - Елементи керування без обведень, стан лише заливкою.
  - Колір лише для стану (`Theme.ok/warn/bad`).
  - Ширина не залежить від чисел, що змінюються (пінг, швидкість).
  - Списки — через `crate::models::bind`.
  - Дві колонки від 900 px.
- **Тести.**
  - Підставні `OPTI_DATA_DIR`.
  - Тести `opti-win`, що читають систему, лише читають і не залежать від того, що є на ПК (Wi-Fi може не бути).
  - Жоден тест не змінює мережу, схеми живлення чи реєстр.
- **Збірка й перевірка.**
  - `CARGO_TARGET_DIR=%LOCALAPPDATA%\opti-build`.
  - Перевірка кожної задачі: `cargo test --workspace` і `cargo clippy --workspace --all-targets -- -D warnings`.
  - Форматувати лише свої файли (`rustfmt --edition 2021 <файли>`).
  - `build3.ps1` запускає лише контролер.
- **Коміти** — українською, з рядком `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Rulings (вирішено під час планування)

1. **Причину обриву беремо з журналу подій WLAN (8001/8003) через `EvtSubscribe`, а не з `WlanRegisterNotification`.** Коди події перевірені на цьому ПК, а коди `WLAN_REASON_CODE` з повідомлень відрізняються й не перевірені. Читання каналу прав не потребує (`Get-WinEvent` без прав спрацював).
2. **Усі три виправлення Wi-Fi виконуються лише через `--net-elevated`**, навіть якщо Opti вже з правами:
   - схеми живлення (зокрема системні);
   - `PnPCapabilities` у HKLM;
   - профіль Wi-Fi «для всіх користувачів».
   Один шлях — простіше. Якщо Opti вже з правами, процес так само запускається, тільки без вікна UAC.
3. **Тимчасові файли процесу з правами** — спільний модуль `opti-app/src/helperfile.rs`. Функції `temp_file`, `temp_pid`, `helper_file_ok`, `is_stale_file`, `remove_stale` переносимо з `healthpage.rs` з параметром-префіксом (`opti-health-`, `opti-net-`). Поведінка «Стану ПК» не змінюється, його тести переїжджають разом із функціями.
4. **Сторож пише в журнал лише завершені обриви** (початок + тривалість). Поточний обрив показується у зведенні як «Зараз: …». Якщо Opti закрили посеред обриву, такий обрив не пишеться.
5. **Власний перезапуск адаптера:** перед перезапуском `netwatch::expect_restart(Duration::from_secs(30))`. Обрив, що почався в цьому вікні, пишеться як `Kind::OwnRestart` («Opti перезапустила адаптер») і не перепідключається.
6. **«Поточне підключення»** — інтерфейс маршруту `0.0.0.0/0` з найменшою сумою метрик (`GetIpForwardTable2`, метрика маршруту + метрика інтерфейсу). Тунельні й віртуальні адаптери без шлюзу не беруться. Стан Wi-Fi — від першого Wi-Fi-інтерфейсу з `wlanapi`.
7. **Порада «є 5 ГГц»:** той самий SSID у списку BSS з частотою ≥ 5000 МГц і якістю сигналу ≥ 60 %, тоді як поточне підключення на < 3000 МГц.

8. **Поради для телефона показуються після 2 і більше обривів за 7 днів**, якщо це записані `WifiDropped` (крім коду 3) або `GatewaySilent`. Причина: окремого коду «точка доступу зникла» в журналі цього ПК немає, тож розробка тут неточна. Ціна помилки: зайва порада.

## Review Focus

1. **Користувач сам вимкнув Wi-Fi чи ввімкнув «У літаку».** Opti не перепідключає, а в журналі немає «обриву» з автоперепідключенням (Task 1 — тест `user_disconnect_is_not_reconnected`).
2. **Ноутбук заснув на годину й прокинувся.** У журналі немає годинного «Немає інтернету» (Task 1 — `sleep_gap_resets_without_outage`).
3. **Роутер чи телефон не відповідає на пінг узагалі.** Вкладка не каже весь час «Телефон не відповідає» (Task 1 — `silent_gateway_is_skipped`).
4. **ПК без Wi-Fi або на кабелі.** Вкладка не падає, Wi-Fi-картки приховані, сторож працює зі шлюзом та інтернетом (Task 6 — `view_without_wifi_hides_wifi_cards`).
5. **Пошкоджений або чужий `net-journal.json` / `net-backup.json`.** Opti запускається, журнал порожній, відкат недоступний, але без паніки (Task 1 — `broken_journal_loads_empty`, Task 4 — `broken_backup_loads_empty`).

---

### Task 1: Автомат сторожа, журнал і налаштування в opti-core

**Files:**
- Create: `crates/opti-core/src/net/mod.rs`, `crates/opti-core/src/net/watch.rs`, `crates/opti-core/src/net/journal.rs`
- Modify: `crates/opti-core/src/lib.rs` (`pub mod net;`), `crates/opti-core/src/settings.rs` (поле `net: NetSettings`), `crates/opti-core/src/nav.rs`

**Interfaces:**
- Produces:
  - `net::watch::{Watch, Tick, Probe, Kind, Outage, Action, WifiEvent}`;
  - `Watch::new() -> Watch`;
  - `Watch::step(&mut self, tick: Tick) -> Vec<Action>`;
  - `Watch::wifi(&mut self, at: u64, event: WifiEvent) -> Vec<Action>`;
  - `Watch::current(&self) -> Option<(Kind, u64)>` (тип і початок поточного обриву);
  - `Watch::expect_restart(&mut self, until: u64)`.
  - Типи:
    - `Tick { at: u64 /* мс від старту, монотонно */, wall: i64 /* unix-секунди */, wifi_connected: Option<bool>, gateway: Probe, internet: Probe, connection: String /* SSID або назва адаптера */ }`;
    - `enum Probe { Reply(u32 /* мс */), Lost, Skipped }`;
    - `enum Kind { WifiDropped, GatewaySilent, NoInternet, OwnRestart }`;
    - `enum WifiEvent { Connected { profile: String }, Disconnected { profile: String, code: u32, reason: String } }`;
    - `enum Action { Record(Outage), Reconnect { profile: String } }`;
    - `Outage { start: i64, secs: u32, kind: Kind, network: String, next: Option<String> /* профіль, до якого Wi-Fi підключився після обриву, якщо інший */, reason: Option<String>, code: Option<u32>, reconnected: Option<By> }`
  - **Що пишеться в журнал:**
    - відключення з кодами `5`, `11`, `13` (дія користувача, сон, тимчасове) не пишуться зовсім;
    - код `3` пишеться як `WifiDropped` з `next` — так видно, на яку мережу перейшла Windows;
    - решта кодів пишеться як `WifiDropped`.;
    - `enum By { Windows, Opti }`.
  - Сталі: `STEP_MS = 2000`, `MISSES = 3`, `SLEEP_GAP_MS = 10_000`, `WINDOWS_GRACE_MS = 5000`, `RECONNECT_LIMIT_MS = 600_000`, `BACKOFF_MS = [5000, 10_000, 20_000, 40_000, 60_000]` (далі 60 000), `NO_RECONNECT = [3, 5, 11, 13]`.
  - `Watch::internet_via_tcp(&self) -> bool`: ICMP до інтернету в цьому підключенні не відповів жодного разу після `MISSES` кроків.
  - `Watch::gateway_skipped(&self) -> bool`.
  - Журнал:
    - `net::journal::{Journal, Stats}`;
    - `Journal::load(path: &Path) -> Journal`;
    - `Journal::save(&self, path: &Path) -> io::Result<()>`;
    - `Journal::push(&mut self, outage: Outage, now: i64)`, що обрізає до 30 днів / 500;
    - `Journal::entries(&self) -> &[Outage]` (новіші першими);
    - `Journal::stats(&self, now: i64, utc_offset_secs: i32) -> Stats`;
    - `Stats { today: u32, week: u32, top_reason: Option<String> }`;
    - `Journal::clear(&mut self)`.
  - Налаштування: `settings::NetSettings { watch: bool, reconnect: bool }` з `Default` = обидва `true`, поле `Settings::net`.
  - Навігація: `nav::PAGES` = `["home", "sound", "play", "clean", "tweaks", "startup", "procs", "disk", "net", "health"]`.

- [ ] **Step 1: Write the failing tests** (`watch.rs`, `journal.rs`, `nav.rs`, `settings.rs`):

```rust
// watch.rs — допоміжне: tick(at, wifi, gw, inet)
#[test] fn three_lost_gateway_probes_start_gateway_outage() // 2 Lost → current() None; 3-й Lost → current() == Some((GatewaySilent, start of first Lost))
#[test] fn recovery_records_outage_with_duration()          // після 3 Lost шлюзу й Reply → Action::Record(Outage{kind: GatewaySilent, secs: 6, ..})
#[test] fn gateway_ok_internet_lost_is_no_internet()         // gw Reply, inet Lost ×3 → Kind::NoInternet
#[test] fn wifi_drop_suppresses_gateway_and_internet()       // WifiEvent::Disconnected + Lost/Lost → один Record з kind WifiDropped, reason і code з події
#[test] fn user_disconnect_is_not_reconnected()              // для кожного коду 3, 5, 11, 13 — жодного Action::Reconnect протягом 600 с
#[test] fn user_off_codes_are_not_recorded()                 // коди 5, 11, 13 → жодного Action::Record, навіть після повернення через 60 с
#[test] fn switch_records_next_network()                     // Disconnected{profile "iPhone", code 3} + Connected{profile "Home"} → Record з network "iPhone", next Some("Home")
#[test] fn driver_drop_reconnects_after_grace_with_backoff() // code 0: Reconnect на at+5000, далі +5000, +10000, +20000, +40000, +60000, +60000…; нічого після 600 000 мс
#[test] fn windows_reconnect_within_grace_needs_no_opti()    // Connected до 5000 мс → без Reconnect, Record.reconnected == Some(By::Windows)
#[test] fn opti_reconnect_is_credited()                      // Connected після Reconnect → reconnected == Some(By::Opti)
#[test] fn sleep_gap_resets_without_outage()                 // 2 Lost, далі tick через 3 600 000 мс з Lost → без Record і current() None до нових 3 Lost
#[test] fn silent_gateway_is_skipped()                       // нове підключення, шлюз Lost 3 рази й жодного Reply → gateway_skipped() == true, без GatewaySilent
#[test] fn gateway_that_answered_once_is_watched()           // Reply, далі 3 Lost → GatewaySilent
#[test] fn icmp_blocked_internet_switches_to_tcp()           // inet Lost ×3 і жодного Reply у підключенні → internet_via_tcp() == true, без NoInternet
#[test] fn own_restart_is_recorded_as_own()                  // expect_restart(at+30 000); Disconnected code 0 → Record kind OwnRestart, жодного Reconnect
#[test] fn new_connection_resets_skips()                     // Connected з іншим profile → gateway_skipped() і internet_via_tcp() знову false
// journal.rs
#[test] fn push_keeps_newest_first_and_trims_to_500()
#[test] fn push_drops_entries_older_than_30_days()
#[test] fn stats_count_today_and_week_in_local_time()        // utc_offset +7200: запис о 23:30 UTC попередньої доби — це «сьогодні»
#[test] fn stats_top_reason_is_most_frequent()
#[test] fn broken_journal_loads_empty()                      // файл "{oops" → entries() порожній
#[test] fn journal_round_trips()
// nav.rs
#[test] fn net_page_sits_between_disk_and_health()           // PAGES[7] == "disk", PAGES[8] == "net", PAGES[9] == "health"
// settings.rs
#[test] fn net_settings_default_on_and_survive_missing_key() // JSON без "net" → watch і reconnect true
```

Замінити `health_page_is_last` на перевірку, що `"health"` — останній (`PAGES.last() == Some(&"health")` лишається), а `"net"` іде перед ним.

- [ ] **Step 2:** `cargo test -p opti-core net::` — очікувано FAIL (модуля немає).
- [ ] **Step 3:** Реалізувати автомат.
  - Лічильники пропусків рахуються окремо для шлюзу та інтернету.
  - Початок обриву — час першого пропуску серії.
  - `WifiDropped` перекриває решту, поки Wi-Fi не підключиться знову.
  - Розклад перепідключення рахується від `at` події `Disconnected`.
- [ ] **Step 4:** `cargo test -p opti-core` — PASS. `cargo clippy --workspace --all-targets -- -D warnings` — чисто.
- [ ] **Step 5:** Коміт «Мережа: автомат сторожа, журнал обривів і налаштування».

---

### Task 2: Адаптери, маршрут, ICMP і TCP в opti-win

**Files:**
- Create: `crates/opti-win/src/netinfo.rs`
- Modify: `crates/opti-win/src/lib.rs`, `crates/opti-win/Cargo.toml` (фічі за компілятором)

**Interfaces:**
- Produces:
  - `netinfo::{Adapter, AdapterKind}`;
  - `netinfo::adapters() -> Vec<Adapter>`;
  - `Adapter { index: u32, guid: String, name: String, description: String, kind: AdapterKind /* Wifi | Ethernet | Other */, up: bool, link_mbps: Option<u64>, ipv4: Vec<Ipv4Addr>, gateway: Option<Ipv4Addr>, dns: Vec<Ipv4Addr>, dns_manual: bool }`;
  - `netinfo::default_route() -> Option<u32>` (індекс інтерфейсу, ruling 6);
  - `netinfo::ping(addr: Ipv4Addr, timeout_ms: u32) -> Option<u32>` (`IcmpSendEcho2`, мс; `None` — немає відповіді);
  - `netinfo::tcp_reachable(addr: SocketAddrV4, timeout_ms: u32) -> Option<u32>` (`std::net::TcpStream::connect_timeout`);
  - `netinfo::link_warning(adapter: &Adapter) -> bool` (правило старої `link_warnings`: `link_mbps == Some(100)` і опис містить одне з `gbe`, `gigabit`, `2.5g`, `2.5 g`, `10g`, `killer` без урахування регістру).
- `dns_manual` — у `HKLM\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces\{guid}` непорожнє значення `NameServer`.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn adapters_have_names_and_unique_indexes()       // для кожного: !name.is_empty(); індекси унікальні
#[test] fn default_route_points_to_a_listed_adapter()     // якщо Some(i) — i є серед adapters()
#[test] fn loopback_ping_answers()                         // ping(127.0.0.1, 1000).is_some()
#[test] fn unroutable_ping_times_out_quickly()             // ping(192.0.2.1, 300) == None і триває < 1500 мс
#[test] fn link_warning_only_for_fast_card_on_100()        // підставні Adapter: "Realtek PCIe GbE" @100 → true; @1000 → false; "Intel Wi-Fi 6" @100 → false
#[test] fn tcp_to_closed_local_port_is_none()              // tcp_reachable(127.0.0.1:1, 300) == None
```

- [ ] **Step 2:** `cargo test -p opti-win netinfo` — FAIL.
- [ ] **Step 3:** Реалізувати.
  - Адаптери — через `GetAdaptersAddresses` (`GAA_FLAG_INCLUDE_GATEWAYS`).
  - Маршрут — через `GetIpForwardTable2` + `GetIpInterfaceEntry`.
  - Пінг — через `IcmpCreateFile` / `IcmpSendEcho2` / `IcmpCloseHandle`.
- [ ] **Step 4:** Тести й clippy — PASS.
- [ ] **Step 5:** Коміт «Мережа: адаптери, маршрут і пінг через WinAPI».

---

### Task 3: Wi-Fi через wlanapi і події WLAN в opti-win

**Files:**
- Create: `crates/opti-win/src/wlan.rs`
- Modify: `crates/opti-win/src/lib.rs`, `crates/opti-win/Cargo.toml`

**Interfaces:**
- Consumes: формат `WifiEvent` з Task 1 (wlan повертає власний `wlan::Event` з тими самими полями, перетворює `netwatch`).
- Produces:
  - `wlan::current() -> Option<Wifi>`, де `Wifi { guid: String, ssid: String, profile: String, signal: u32 /* % */, mhz: u32, connected: bool, radio_on: bool }`; `None` — Wi-Fi-адаптера немає;
  - `wlan::connect(guid: &str, profile: &str) -> bool` (`WlanConnect`, `wlan_connection_mode_profile`);
  - `wlan::visible(guid: &str) -> Vec<Bss>`, де `Bss { ssid: String, mhz: u32, signal: u32 }` (`WlanGetNetworkBssList`);
  - `wlan::profiles(guid: &str) -> Vec<Profile>`, де `Profile { name: String, auto: bool, all_users: bool }`; `auto` береться з `<connectionMode>` XML;
  - `wlan::set_profile_auto(guid: &str, name: &str, auto: bool) -> Result<(), u32>` (заміна `connectionMode` у XML + `WlanSetProfile`; викликається лише в процесі з правами);
  - `wlan::subscribe(on_event: impl Fn(Event) + Send + 'static) -> Option<Subscription>` (`EvtSubscribe` на канал `Microsoft-Windows-WLAN-AutoConfig/Operational`, запит `*[System[(EventID=8001 or EventID=8003)]]`; `Drop` для `Subscription` закриває підписку);
  - `wlan::Event { Connected { profile: String }, Disconnected { profile: String, code: u32, reason: String } }`;
  - `wlan::parse_event(xml: &str) -> Option<Event>` (чиста, поля `ProfileName`, `ReasonCode`, `Reason` з `EventData`).
  - Діапазон: `wlan::band(mhz: u32) -> u8` (2 / 5 / 6 ГГц; ≥ 5925 → 6, ≥ 4900 → 5, інакше 2).

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn parse_disconnect_event_reads_code_and_reason()  // XML-зразок 8003 з ProfileName "iPhone", ReasonCode "0", Reason "Сеть отключена драйвером." → Disconnected{..}
#[test] fn parse_connect_event_reads_profile()             // зразок 8001
#[test] fn parse_unrelated_event_is_none()                 // EventID 11004
#[test] fn band_by_frequency()                             // 2412→2, 5180→5, 5955→6
#[test] fn connection_mode_is_replaced_once()              // replace_mode("<connectionMode>auto</connectionMode>", false) містить "manual" і не містить "auto</connectionMode>"
#[test] fn current_is_none_or_consistent()                 // якщо Some(w) і w.connected — !w.ssid.is_empty() і w.signal <= 100
#[test] fn subscription_opens_and_closes()                 // subscribe(|_| {}) — Some і drop без зависання (канал читається без прав)
```

XML-зразки взяти з `Get-WinEvent … | % ToXml` на цьому ПК, без SSID користувача: SSID і профіль замінити на `iPhone`.
- [ ] **Step 2:** `cargo test -p opti-win wlan` — FAIL.
- [ ] **Step 3:** Реалізувати. `replace_mode(xml: &str, auto: bool) -> String` — приватна, з тестом вище.
- [ ] **Step 4:** Тести й clippy — PASS.
- [ ] **Step 5:** Коміт «Мережа: Wi-Fi через wlanapi і події WLAN».

---

### Task 4: Виправлення Wi-Fi, відкат і процес `--net-elevated`

**Files:**
- Create: `crates/opti-win/src/wifipower.rs`, `crates/opti-core/src/net/fixes.rs`, `crates/opti-app/src/helperfile.rs`
- Modify: `crates/opti-app/src/healthpage.rs` (ruling 3: перенести функції тимчасових файлів, поведінку не змінювати), `crates/opti-app/src/main.rs` (прапорець `--net-elevated`), `crates/opti-win/Cargo.toml`

**Interfaces:**
- Produces:
  - `wifipower::power_values() -> Vec<SchemeValue>`, де `SchemeValue { scheme: String /* GUID */, ac: u32, dc: u32 }`;
  - `wifipower::set_power(values: &[SchemeValue]) -> Result<(), u32>`;
  - `wifipower::pnp(guid: &str) -> Option<Option<u32>>` (зовнішній `None` — ключ адаптера не знайдено, внутрішній — значення відсутнє);
  - `wifipower::set_pnp(guid: &str, value: Option<u32>) -> Result<(), u32>`;
  - `wifipower::restart_adapter(guid: &str) -> Result<(), u32>` (`CM_Locate_DevNodeW` за instance id адаптера, `CM_Disable_DevNode` + `CM_Enable_DevNode`).
  - Модель відкату:
    - `net::fixes::{Fix, FixState, Backup, Task, TaskResult}`;
    - `enum Fix { Power, DeviceSleep, ProfileAuto { name: String } }`;
    - `FixState { power_ok: bool, sleep_ok: bool }`;
    - `fixes::power_ok(values: &[(u32, u32)]) -> bool` (усі AC і DC == 0);
    - `fixes::sleep_ok(pnp: Option<u32>) -> bool` (`(v & 0x18) == 0x18`);
    - `fixes::sleep_value(pnp: Option<u32>) -> u32` (`pnp.unwrap_or(0) | 0x18`);
    - `Backup { power: Option<Vec<(String, u32, u32)>>, pnp: Option<(String, Option<u32>)>, profiles: Vec<(String, bool)> }`;
    - `Backup::load(path) -> Backup` (зіпсований файл → `Backup::default()`), `Backup::save(&self, path)`.
  - Процес з правами:
    - `Task { fix: Fix, undo: bool, adapter: String /* guid */ }` — JSON у файлі, що його читає `Opti.exe --net-elevated <файл>`;
    - `TaskResult { ok: bool, code: u32, backup: Backup }` — процес пише результат у той самий файл;
    - процес робить: перше застосування → зберегти старі значення в `backup` → застосувати; `undo` → відновити з `backup` → прибрати з нього відповідний пункт; для `DeviceSleep` — після запису ще `restart_adapter`.
  - `helperfile::{temp_file(dir, prefix, pid, n), helper_file_ok(path, prefix), remove_stale(prefix)}` — ті самі правила, що в «Стані ПК».

- [ ] **Step 1: Write the failing tests:**

```rust
// fixes.rs
#[test] fn power_ok_only_when_all_zero()                   // [(0,0),(0,0)] → true; [(0,3)] → false; [] → false
#[test] fn sleep_ok_needs_both_bits()                      // Some(0x18)→true, Some(0x118)→true, Some(0x10)→false, None→false
#[test] fn sleep_value_keeps_other_bits()                  // Some(0x100) → 0x118; None → 0x18
#[test] fn broken_backup_loads_empty()
#[test] fn backup_round_trips_absent_pnp()                 // pnp: Some(("guid", None)) зберігається й читається як None (а не 0)
// wifipower.rs (лише читання)
#[test] fn power_values_cover_active_scheme()              // power_values() непорожній, якщо PowerGetActiveScheme успішний
// helperfile.rs — перенесені тести «Стану ПК» плюс:
#[test] fn net_prefix_files_are_separate_from_health()     // helper_file_ok(шлях "opti-health-…", "opti-net-") == false
```

- [ ] **Step 2:** FAIL.
- [ ] **Step 3:** Реалізувати.
  - Процес `--net-elevated` повторює `run_helper` «Стану ПК»: перевірити назву файлу, прочитати `Task`, виконати, записати `TaskResult` через `write_new` / заміну.
  - Opti читає результат, оновлює `net-backup.json` у своїй теці даних і видаляє тимчасовий файл.
- [ ] **Step 4:** `cargo test --workspace` (зокрема всі тести `healthpage`) і clippy — PASS.
- [ ] **Step 5:** Коміт «Мережа: виправлення Wi-Fi з відкатом і процес з правами».

---

### Task 5: Потік сторожа в opti-app

**Files:**
- Create: `crates/opti-app/src/netwatch.rs`
- Modify: `crates/opti-app/src/main.rs` (запуск після `play::init()`, зупинка перед `handle.shutdown()`), `crates/opti-app/src/state.rs` (якщо потрібен доступ до `settings.net`)

**Interfaces:**
- Consumes: `Watch` (Task 1), `netinfo` (Task 2), `wlan` (Task 3), `Journal` (Task 1).
- Produces:
  - `netwatch::start()` — запускає потік `opti-netwatch`, лише якщо `settings.net.watch`;
  - `netwatch::stop()` — зупиняє й чекає до 3 с;
  - `netwatch::set_enabled(on: bool)` — запуск або зупинка разом із записом налаштування;
  - `netwatch::expect_restart(for_: Duration)` (ruling 5);
  - `netwatch::live() -> Live`, де `Live { connection: String, wifi: Option<Wifi>, gateway: Option<u32>, internet: Option<u32>, current: Option<(Kind, i64)>, history: Vec<(i64, Option<u32>, Option<u32>)> /* останні 5 хв */, gateway_skipped: bool }`;
  - `netwatch::journal() -> Vec<Outage>`;
  - `netwatch::clear_journal()`.
- Потік:
  - кожні 2 с: `default_route` → адаптер → пінг шлюзу (якщо не пропущено) і інтернету (ICMP або TCP за `internet_via_tcp`) → `Watch::step`;
  - події з `wlan::subscribe` → `Watch::wifi`;
  - `Action::Record` → `Journal::push` + `save`;
  - `Action::Reconnect` → `wlan::connect`, якщо `settings.net.reconnect` і мережа є серед `wlan::visible`;
  - після кожного кроку — `ui::refresh_net()` (оновлює вкладку, лише коли її видно).
- Пам'ять: історія 5 хв — кільцевий буфер на 150 кроків, не більше.

- [ ] **Step 1: Write the failing tests** (з підставним `OPTI_DATA_DIR`):

```rust
#[test] fn disabled_watch_does_not_start()                 // settings.net.watch = false → start() не створює потоку; live().history порожній
#[test] fn history_is_capped_at_150()                       // push_history 200 разів → len() == 150
#[test] fn journal_survives_restart()                       // record(Outage) → stop/start → journal() містить запис
```

- [ ] **Step 2:** FAIL.
- [ ] **Step 3:** Реалізувати. Час для `Tick.at` — `Instant` від старту потоку, `wall` — `SystemTime`.
- [ ] **Step 4:** Тести й clippy — PASS. Контролер запускає `build3`, а потім Opti з `--tray` на 10 хв і міряє ЦП процесу: ціль < 0,1 %, пам'ять у треї не росте.
- [ ] **Step 5:** Коміт «Мережа: потік сторожа».

---

### Task 6: Вкладка «Мережа»

**Files:**
- Create: `crates/opti-core/src/net/advice.rs`, `crates/opti-app/src/netpage.rs`, `crates/opti-app/ui/net.slint`, `crates/opti-app/ui/icons/wifi.svg`, `docs/screenshots/net-sample.json`
- Modify:
  - `crates/opti-app/ui/main.slint`: пункт меню після «Диска»; `Ctrl+9` → `net`, `Ctrl+0` → `health`; коментар про перелік сторінок;
  - `crates/opti-app/src/ui.rs`: `enter`, `refresh_net`, `connect`, `fill`, режим знімка;
  - `data/locales/uk.json`, `data/locales/en.json`.

**Interfaces:**
- Consumes: `netwatch` (Task 5), `fixes` і `--net-elevated` (Task 4), `netinfo` (Task 2), `wlan` (Task 3).
- Produces:
  - `advice::chips(input: &AdviceInput) -> Vec<Chip>`, де:
    - `AdviceInput { wifi: bool, fixes: FixState, switched_to: Vec<String> /* `next` записів з кодом 3 за 7 днів, без повторів */, phone_drops: u32 /* WifiDropped (усі записані коди, крім 3) і GatewaySilent за 7 днів */, band_5_available: bool, link_warning: bool }`;
    - `Chip { key: &'static str, card: &'static str }`.
  - Сторінка:
    - **зведення** — підключення, «Зараз: …», «сьогодні N / за 7 днів M, найчастіше — <причина>», чипи;
    - **журнал** — «Очистити журнал»;
    - **пінг наживо** — шлюз та інтернет: зараз, медіана й втрати за 5 хв, графік через `chart.rs`;
    - **швидкість наживо** — `NetMeter`;
    - **адаптери**;
    - **виправлення Wi-Fi** — дві кнопки зі станом і «Повернути як було»; перезапуск адаптера з попередженням `net.fix.sleep.warning`;
    - **інші мережі** — «Не підключатися автоматично» / «Повернути»;
    - **поради для телефона**;
    - **налаштування** — перемикачі «Стежити за з'єднанням» і «Перепідключати Wi-Fi»; другий недоступний, коли перший вимкнено.
  - Wi-Fi-картки приховані, якщо `wlan::current()` == `None`.

- [ ] **Step 1: Write the failing tests:**

```rust
// advice.rs
#[test] fn no_chips_when_all_fine()
#[test] fn power_and_sleep_chips_only_with_wifi()          // wifi=false → жодного чипа виправлень навіть із FixState{false,false}
#[test] fn switched_network_chip_names_network()
#[test] fn phone_tips_after_two_drops()                    // phone_drops 1 → без поради; 2 → порада (поріг — 2 за 7 днів, моє рішення)
#[test] fn band_chip_needs_5ghz()
// netpage.rs
#[test] fn view_without_wifi_hides_wifi_cards()            // підставний Live з wifi None → view.wifi == false, view.fixes порожній
#[test] fn ping_summary_uses_median_and_loss()             // історія [10, 20, None, 30] → медіана 20, втрати 25 %
// nav / розмітка
#[test] fn every_net_key_exists_in_both_locales()           // наявний i18n-тест покриває
```

- [ ] **Step 2:** FAIL.
- [ ] **Step 3:** Реалізувати. Розкладка, стиль і самовимірювання висоти карток — як у `health.slint` (`LinesCard`). Іконку `wifi.svg` намалювати в стилі наявних (24×24, stroke 2, без заливки).
- [ ] **Step 4:** Тести й clippy — PASS. Контролер робить `build3` і знімки `--page net --screenshot` з `net-sample.json` (з Wi-Fi, без Wi-Fi, з журналом) на 1100 і 1400 px, у темній і світлій темі.
- [ ] **Step 5:** Коміт «Мережа: вкладка».

---

### Task 7: Жива перевірка, заміри, журнал (виконує контролер)

- [ ] Розмір exe ≤ 13 631 488. Якщо більше — зупинитися й спитати користувача.
- [ ] ЦП і пам'ять Opti в треї з увімкненим сторожем за 10 хв, порівняно з вимкненим.
- [ ] Лише читання на цьому ПК (на кабелі):
  - вкладка без Wi-Fi-підключення;
  - журнал порожній;
  - пінг шлюзу та інтернету наживо.
- [ ] Висмикнути кабель **лише з дозволу користувача**: у журналі з'являється «Роутер не відповідає» / «Немає інтернету» з правильною тривалістю.
- [ ] Wi-Fi цього ПК до роздачі з телефона, примусове відключення та виправлення з відкатом — **лише з дозволу користувача**. Без дозволу перелічити як неперевірене.
- [ ] Зібрати збірку для ноутбука користувача й описати, що там перевірити:
  - через кілька днів подивитися журнал;
  - натиснути обидва виправлення.
- [ ] Записати в `docs/rewrite-plan.md`:
  - розділ 14 «Етап 6, частина 4а»;
  - рядок етапу 6;
  - відомі дрібниці.
