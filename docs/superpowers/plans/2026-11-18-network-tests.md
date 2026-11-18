# Етап 6, частина 4б: «Мережа» — тест швидкості з пінгом під навантаженням і DNS — план реалізації

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** На вкладці «Мережа» з'являються дві картки, обидві запускаються лише кнопкою:
- **«Тест швидкості»** — 30 с; показує швидкість і те, наскільки зростає пінг під навантаженням, з оцінкою й порадою;
- **«DNS»** — тест серверів, зміна DNS одним кліком і відкат.

**Architecture:**
- **Логіка без Windows** — `opti-core/src/net/`:
  - `speedtest.rs` — статистика фаз, приріст, оцінка;
  - `dns.rs` — пакет DNS, запит через `UdpSocket`, медіана, сортування, перевірка адрес;
  - `fixes.rs` — розширюється пунктом DNS у копії для відкату.
- **Windows** — у `opti-win`:
  - `http.rs` — WinHTTP GET/POST з лічильником байтів і зупинкою;
  - `netcost.rs` — лімітне з'єднання (`INetworkCostManager`);
  - `dnsset.rs` — `SetInterfaceDnsSettings` (завантажується динамічно) і очищення кешу DNS.
- **Застосунок** — в `opti-app`:
  - `speedtest.rs` — потік тесту з трьома фазами;
  - `nettest.rs` — стан і рядки обох карток;
  - `netwatch.rs` — режим «тиша» на час тесту;
  - `netfix.rs` — DNS іде тим самим процесом `--net-elevated`, що й виправлення Wi-Fi;
  - `ui/net.slint` — дві нові картки на основі наявного `RowsCard`.

**Tech Stack:** Rust (workspace `crates/`), Slint 1.18, `windows-sys` 0.61 (нова фіча `Win32_Networking_WinHttp`), `windows` 0.62 (нова фіча `Win32_Networking_NetworkListManager`).

**Spec:** `docs/superpowers/specs/2026-11-18-network-design.md`, розділи «Тест швидкості з пінгом під навантаженням» і «DNS» (частина 4б). Граф зв'язків (частина 5) сюди не входить.

## Global Constraints

- **Жодного `powershell.exe`, `netsh.exe`, `ping.exe`, `ipconfig.exe`, `cmd.exe`.** Єдиний дочірній процес — `Opti.exe --net-elevated`.
- **Бюджет exe ≤ 14 680 064 байтів** (14 МБ — користувач підняв 18.11.2026 під 4б; після 4а — 13 433 856). Фічі самовільно не урізати.
- **Тест швидкості:**
  - сервер `speed.cloudflare.com`, HTTPS; завантаження — `GET /__down?bytes=25000000`, віддача — `POST /__up` шматками по 2 000 000 байтів;
  - три фази по **10 000 мс**: спокій → завантаження → віддача;
  - **4** паралельні з'єднання на фазу;
  - пінг до `1.1.1.1` кожні **100 мс** у кожній фазі, тайм-аут **1000 мс**;
  - перші **2000 мс** фаз завантаження й віддачі (розгін TCP) не входять ні у швидкість, ні в пінг під навантаженням;
  - результат: Мбіт/с завантаження й віддачі; пінг у спокої; медіана й **p95** під завантаженням і під віддачею; приріст = більша з медіан під навантаженням − медіана в спокої;
  - оцінка за приростом: **≤ 30 мс — «добре», ≤ 100 — «помітно», ≤ 300 — «погано», > 300 — «дуже погано»**;
  - **лімітне з'єднання:** перед стартом підтвердження «Тест витратить до 200 МБ мобільного трафіку»; кожна фаза з трафіком закінчується, щойно набрано **100 000 000** байтів;
  - кнопка «Зупинити» спрацьовує будь-коли, вікно не блокується;
  - сам тест ніколи не запускається.
- **DNS:**
  - сервери: поточні DNS активного адаптера плюс провайдери з адресами, як у старій `opti/network.py` `DNS_PROVIDERS`:
    - Cloudflare `1.1.1.1`, `1.0.0.1`;
    - Google `8.8.8.8`, `8.8.4.4`;
    - Quad9 `9.9.9.9`, `149.112.112.112`;
    - AdGuard `94.140.14.14`, `94.140.15.15`;
    - OpenDNS `208.67.222.222`, `208.67.220.220`;
  - домени: `google.com`, `youtube.com`, `wikipedia.org`, `github.com`, `microsoft.com`, `steampowered.com`;
  - **5** запитів на домен до першої адреси сервера, тайм-аут **1500 мс**;
  - відповідь рахується лише з нашим id, бітом відповіді й rcode 0;
  - результат — медіана, якщо відповіли щонайменше половина запитів; інакше «не відповідає»;
  - список відсортовано, найшвидший позначено, «Поточний» позначено;
  - зміна DNS — лише IPv4, на адаптері маршруту за замовчуванням, через UAC; перед першою зміною Opti запам'ятовує, як було (автоматично від DHCP чи вручну, зі списком); є «Повернути як було»; після зміни кеш DNS очищається.
- **Сумісність із Windows 10 1809:** `SetInterfaceDnsSettings` і `DnsFlushResolverCache` брати через `GetProcAddress`, а не імпортом. Імпорт функції, якої немає в старій Windows, не дав би exe навіть запуститися.
- **Тексти.**
  - Коментарі й інтерфейс — українською.
  - Кожен ключ має бути і в `data/locales/uk.json`, і в `data/locales/en.json`.
  - Префікси ключів — `net.test.` і `net.dns.`.
- **Розмітка — як у 4а.**
  - Без `opacity`.
  - Кнопки без обведень.
  - Колір лише для стану (`ok/warn/bad`).
  - Ширина не залежить від чисел.
  - Списки — через `crate::models::bind`.
  - Дві колонки від 900 px.
- **Тести.**
  - Жоден тест не ходить в інтернет, не змінює DNS, мережу чи реєстр.
  - HTTP і DNS перевіряються на підставних серверах `127.0.0.1` (`TcpListener` / `UdpSocket` у тесті).
  - Підставні `OPTI_DATA_DIR`.
- **Збірка й перевірка.**
  - `CARGO_TARGET_DIR=%LOCALAPPDATA%\opti-build`.
  - Перевірка кожної задачі: `cargo test --workspace` і `cargo clippy --workspace --all-targets -- -D warnings`.
  - Форматувати лише свої файли (`rustfmt --edition 2021 <файли>`).
  - `build3.ps1` запускає лише контролер.
- **Коміти** — українською, з рядком `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Rulings (вирішено під час планування)

1. **Обидві картки — це `RowsCard` з 4а.** Результати подано рядками `NetRow`, кнопка запуску — дія в заголовку картки, підтвердження лімітного з'єднання — рядок із двома кнопками. Окремих нових компонентів Slint немає: сторінка Slint — головна вага exe, а запас лише ~198 КБ.
2. **Поки йде тест швидкості, сторож не рахує втрат.** `netwatch::quiet(for_)` перетворює `Lost` на `Skipped`, доки не мине заданий час: тест ставить 40 с на старті й 5 с після кінця. Під навантаженням пінг може перевищити 1000 мс, і без цього в журналі з'явилося б хибне «Немає інтернету». Ціна: справжній обрив під час тесту не потрапить у журнал (тест і так його покаже).
3. **Пінг під навантаженням — один потік** із розкладом кожні 100 мс. Якщо відповідь затрималась, пропущені слоти не надолужуються, тож замірів буде менше, але кожен справжній. Втрачені пінги показуються часткою, у медіану й p95 не входять.
4. **p95 — за найближчим рангом:** `sorted[ceil(0.95·n) − 1]`. Медіана для парної кількості — середнє двох середніх, округлене вгору (як `ping_summary` у `netpage.rs`).
5. **Якщо фаза скінчилася раніше ніж за 500 мс після розгону** (ліміт 100 МБ на швидкому зв'язку, обрив), швидкість рахується від початку фази. Пінг під навантаженням — з усіх замірів фази, якщо після розгону їх менше 10.
6. **Порада за оцінкою** (лише коли оцінка гірша за «добре»): на лімітному з'єднанні — про мобільну мережу, інакше — про SQM/QoS на роутері. Лімітність Windows ставить саме для роздачі з телефона.
7. **Лімітність** — `INetworkCostManager::GetCost` для всієї машини (з Windows 8). Лімітне — якщо стоїть будь-який з бітів `NLM_CONNECTION_COST_FIXED`, `VARIABLE`, `OVERDATALIMIT`, `ROAMING`. Якщо не вдалося визначити, з'єднання вважається лімітним: зайве підтвердження дешевше за витрачений трафік.
8. **Остання відповідь тесту живе лише в пам'яті**, у файл не пишеться. Розробка зберігання не просить.
9. **DNS-тест:** сервери перевіряються паралельно, по потоку на сервер, запити всередині сервера — по черзі. Після **5 тайм-аутів поспіль** сервер позначається «не відповідає» без решти запитів. Так мертвий сервер не тримає тест 45 с.
10. **Рядок «Поточний»:** якщо перша поточна адреса — адреса одного з провайдерів, позначка «Поточний» ставиться на рядок провайдера, без окремого рядка. Інакше «Поточний» — окремий рядок з адресою (роутер чи телефон). Адаптер без IPv4-DNS — без цього рядка.
11. **До першого тесту картка DNS** показує поточні DNS (рядок «info»), рядок відкату, якщо Opti вже змінила DNS цього адаптера, і примітку «Перевірте, який сервер найшвидший». Кнопки «Використати» з'являються лише в рядках провайдерів після тесту.
12. **Відкат DNS — для адаптера маршруту за замовчуванням.** Копії для інших адаптерів лишаються у файлі й показуються, коли той адаптер знову стане активним. Ціна: після переходу з Wi-Fi на кабель відкат Wi-Fi видно не одразу.
13. **Перевірка завдання DNS у процесі з правами:**
    - під час застосування — назва провайдера з `PROVIDERS` (адреси бере процес, а не файл), адаптер є серед `netinfo::adapters()`;
    - під час відкату — від 0 до 8 адрес, кожна розбирається як IPv4 і не є `0.0.0.0`, `255.255.255.255` чи multicast; порожній список означає «автоматично».
14. **Без `SetInterfaceDnsSettings`** (Windows < 10 2004) тест DNS працює. Кнопок «Використати» немає, а примітка каже, що зміна DNS потребує Windows 10 2004 або новішої. Відкат так само неможливий, але й копії на такій системі не з'явиться.

## Review Focus

1. **Тест швидкості при ввімкненому сторожі:** у журналі обривів немає «Немає інтернету» ні під час тесту, ні одразу після (Task 5 — `quiet_turns_losses_into_skips`).
2. **Роздача з телефона (лімітне):** без підтвердження тест не стартує, жодна фаза не бере понад 100 000 000 байтів (Task 5 — `metered_cap_stops_phase`).
3. **Інтернету немає або Cloudflare недоступний:** тест закінчується зрозумілою помилкою за ≤ 15 с на фазу, а не «0 Мбіт/с — добре» (Task 1 — `report_without_replies_has_no_grade`; Task 5 — `failed_transfer_is_an_error`).
4. **DNS-сервер мовчить або відповідає чужим пакетом:** тест не зависає, сервер — «не відповідає», унизу списку (Task 2 — `silent_server_is_none_after_five_timeouts`, `foreign_id_is_ignored`, `rank_puts_silent_last`).
5. **Підмінений файл завдання DNS:** невідомий провайдер, чужий адаптер чи сміттєві адреси для відкату — нічого не записано (Task 4 — `dns_task_rejects_unknown_provider`, `dns_restore_rejects_bad_addresses`).

---

### Task 1: Статистика тесту швидкості в opti-core

**Files:**
- Create: `crates/opti-core/src/net/speedtest.rs`
- Modify: `crates/opti-core/src/net/mod.rs` (`pub mod speedtest;`)

**Interfaces:**
- Produces:
  - сталі: `HOST = "speed.cloudflare.com"`, `DOWN_PATH = "/__down?bytes=25000000"`, `UP_PATH = "/__up"`, `UP_CHUNK = 2_000_000`, `PHASE_MS = 10_000`, `WARMUP_MS = 2000`, `PING_EVERY_MS = 100`, `PING_TIMEOUT_MS = 1000`, `STREAMS = 4`, `METERED_CAP = 100_000_000`, `PING_TARGET = Ipv4Addr::new(1, 1, 1, 1)`;
  - `enum Phase { Idle, Down, Up }`;
  - `struct PhaseRaw { elapsed_ms: u32, bytes: u64, mark: Option<(u32, u64)> /* мс і байти в кінці розгону */, pings: Vec<(u32 /* мс від початку фази */, Option<u32>)> }`;
  - `struct PingStats { median: u32, p95: u32, loss: u32 /* % */ }`;
  - `fn mbps(raw: &PhaseRaw) -> f64` (ruling 5);
  - `fn ping_stats(raw: &PhaseRaw, skip_warmup: bool) -> Option<PingStats>` (`None` — жодної відповіді; ruling 3–5);
  - `enum Grade { Good, Noticeable, Bad, VeryBad }`, `fn grade(rise_ms: u32) -> Grade`;
  - `struct Report { down_mbps: f64, up_mbps: f64, idle: Option<PingStats>, down: Option<PingStats>, up: Option<PingStats>, rise: Option<u32>, grade: Option<Grade>, traffic: u64 }`;
  - `fn report(idle: &PhaseRaw, down: &PhaseRaw, up: &PhaseRaw) -> Report` (`rise`, `grade` — `None`, якщо немає медіани в спокої або обох медіан під навантаженням).

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn grade_bounds()                                   // 0→Good, 30→Good, 31→Noticeable, 100→Noticeable, 101→Bad, 300→Bad, 301→VeryBad
#[test] fn p95_is_nearest_rank()                            // replies 1..=100 → p95 95, median 51 (50,5 вгору); 1..=20 → p95 19
#[test] fn lost_pings_count_as_loss_not_latency()           // [10, None, 30, None] → median 20, p95 30, loss 50
#[test] fn warmup_pings_are_skipped_for_load_phases()       // 15 пінгів до 2000 мс по 500, 15 після по 40 → skip_warmup: median 40
#[test] fn few_pings_after_warmup_use_whole_phase()          // 20 до 2000 мс, 5 після → береться всі 25
#[test] fn mbps_counts_from_mark()                           // elapsed 10 000, bytes 125 000 000, mark (2000, 25 000 000) → 100.0
#[test] fn short_phase_counts_from_start()                   // elapsed 2300, mark (2000, …) → bytes·8/2.3 c/1e6
#[test] fn rise_uses_worse_loaded_median()                   // idle 20, down 45, up 130 → rise 110, Bad
#[test] fn report_without_replies_has_no_grade()             // idle без відповідей → rise None, grade None; traffic = down.bytes + up.bytes
```

- [ ] **Step 2:** `cargo test -p opti-core speedtest` — FAIL (модуля немає).
- [ ] **Step 3:** Реалізувати чисті функції з `Interfaces`.
- [ ] **Step 4:** `cargo test -p opti-core` і clippy — PASS.
- [ ] **Step 5:** Коміт «Мережа: статистика тесту швидкості».

---

### Task 2: DNS у opti-core — пакет, запит, медіана, сортування

**Files:**
- Create: `crates/opti-core/src/net/dns.rs`
- Modify: `crates/opti-core/src/net/mod.rs`

**Interfaces:**
- Produces:
  - `PROVIDERS: [(&str, [Ipv4Addr; 2]); 5]` і `TEST_DOMAINS: [&str; 6]` (значення — у Global Constraints), `QUERIES = 5`, `TIMEOUT_MS = 1500`, `GIVE_UP_AFTER = 5`;
  - `fn build_query(domain: &str, id: u16) -> Vec<u8>` (заголовок `id, 0x0100, 1, 0, 0, 0`, тип A, клас IN — як стара `build_query`);
  - `fn parse_response(data: &[u8], id: u16) -> Option<u8>` (rcode; `None` — не відповідь на наш запит);
  - `fn query_ms(server: SocketAddrV4, domain: &str, timeout_ms: u32) -> Option<u32>` — `std::net::UdpSocket`; чужі пакети пропускаються до тайм-ауту; `Some` лише при rcode 0;
  - `fn measure(server: SocketAddrV4, stop: &AtomicBool, query: impl FnMut(SocketAddrV4, &str) -> Option<u32>) -> Option<u32>` — `QUERIES` разів по `TEST_DOMAINS`; після `GIVE_UP_AFTER` тайм-аутів поспіль — `None`; медіана, якщо відповіли ≥ половини (ruling 9);
  - `fn provider_of(addr: Ipv4Addr) -> Option<&'static str>`;
  - `fn servers_of(name: &str) -> Option<[Ipv4Addr; 2]>`;
  - `fn restore_ok(servers: &[String]) -> bool` (ruling 13);
  - `struct Measured { name: String /* провайдер або адреса */, addr: Ipv4Addr, ms: Option<u32>, current: bool, provider: bool }`;
  - `fn rank(list: Vec<Measured>) -> Vec<Measured>` (за `ms`, `None` унизу, порядок рівних стабільний);
  - `fn targets(current: &[Ipv4Addr]) -> Vec<Measured>` (ruling 10: перша поточна адреса або позначає провайдера, або йде окремим рядком першою; `ms: None`).

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn query_packet_matches_old_format()            // build_query("google.com", 0x1234) == заголовок + 6google3com0 + 00 01 00 01
#[test] fn response_needs_our_id_and_answer_bit()       // id інший → None; без 0x8000 → None; rcode 3 → Some(3)
#[test] fn query_to_local_fake_server_answers()         // UdpSocket на 127.0.0.1:0 у потоці відповідає копією запиту з flags |= 0x8180 → Some(_)
#[test] fn foreign_id_is_ignored()                      // фейк спершу шле пакет з іншим id, потім правильний → Some(_)
#[test] fn silent_server_is_none_after_five_timeouts()   // measure з query, що завжди None, — рівно 5 викликів, результат None
#[test] fn median_needs_half_answers()                   // 30 запитів: 15 відповідей → Some(медіана); 14 → None
#[test] fn rank_puts_silent_last()                       // [None, 30, 12] → [12, 30, None]
#[test] fn current_provider_is_marked_not_duplicated()   // targets([1.1.1.1]) — 5 рядків, Cloudflare current
#[test] fn current_router_is_its_own_row()               // targets([192.168.1.1]) — 6 рядків, перший current і !provider
#[test] fn restore_ok_rules()                            // [] → true; ["1.2.3.4"] → true; ["0.0.0.0"], ["255.255.255.255"], ["224.0.0.1"], ["x"], 9 адрес → false
```

- [ ] **Step 2:** `cargo test -p opti-core dns` — FAIL.
- [ ] **Step 3:** Реалізувати.
- [ ] **Step 4:** Тести й clippy — PASS.
- [ ] **Step 5:** Коміт «Мережа: тест DNS у ядрі».

---

### Task 3: WinHTTP і лімітне з'єднання в opti-win

**Files:**
- Create: `crates/opti-win/src/http.rs`, `crates/opti-win/src/netcost.rs`
- Modify: `crates/opti-win/src/lib.rs`, `crates/opti-win/Cargo.toml` (`Win32_Networking_WinHttp` у `windows-sys`, `Win32_Networking_NetworkListManager` у `windows`)

**Interfaces:**
- Produces:
  - `http::get(host: &str, port: u16, secure: bool, path: &str, bytes: &AtomicU64, stop: &AtomicBool) -> Result<(), u32>` — читає тіло шматками до 64 КБ; кожен шматок додає до `bytes`; виходить, щойно `stop`;
  - `http::post(host: &str, port: u16, secure: bool, path: &str, body: &[u8], bytes: &AtomicU64, stop: &AtomicBool) -> Result<(), u32>` — `WinHttpSendRequest` з повною довжиною, далі `WinHttpWriteData` шматками по 64 КБ з додаванням до `bytes` і перевіркою `stop`, потім читає відповідь;
  - усі тайм-аути (`WinHttpSetTimeouts`) — 10 000 мс; проксі — `WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY`; User-Agent `Opti`; `Err` — код `GetLastError` або HTTP-статус ≥ 400;
  - `netcost::metered() -> bool` — ruling 7 (COM у потоці, що викликає: `CoInitializeEx` MTA / `CoUninitialize`, якщо ініціалізував сам).

- [ ] **Step 1: Write the failing tests** (підставний сервер — `TcpListener` на `127.0.0.1:0` у потоці, що читає запит і відповідає `HTTP/1.1 200` з `Content-Length`):

```rust
#[test] fn get_counts_body_bytes()                // тіло 300 000 байтів → bytes == 300 000, Ok
#[test] fn get_stops_when_asked()                 // сервер шле 50 МБ повільно; stop через 200 мс → Ok/Err за < 2 с, bytes < 50 МБ
#[test] fn post_counts_sent_bytes()               // body 1 000 000 → сервер отримав 1 000 000, bytes == 1 000 000
#[test] fn http_error_status_is_err()             // відповідь 503 → Err(503)
#[test] fn refused_connection_is_err()            // порт, на якому ніхто не слухає → Err(_) за < 11 с
#[test] fn metered_answers_without_panic()        // metered() повертає bool (значення залежить від ПК)
```

- [ ] **Step 2:** `cargo test -p opti-win http` — FAIL.
- [ ] **Step 3:** Реалізувати. Дескриптори WinHTTP закриваються в `Drop` обгортки.
- [ ] **Step 4:** Тести й clippy — PASS.
- [ ] **Step 5:** Коміт «Мережа: WinHTTP і лімітне з'єднання».

---

### Task 4: Зміна DNS з відкатом через `--net-elevated`

**Files:**
- Create: `crates/opti-win/src/dnsset.rs`
- Modify:
  - `crates/opti-win/src/lib.rs`, `crates/opti-win/Cargo.toml` (за компілятором);
  - `crates/opti-core/src/net/fixes.rs` — новий варіант, поле копії, функції;
  - `crates/opti-app/src/netfix.rs` — `execute` і `write`.

**Interfaces:**
- Consumes: `dns::{servers_of, restore_ok}` (Task 2), `netinfo::adapters()` (4а).
- Produces:
  - `dnsset::supported() -> bool` (у `iphlpapi.dll` є `SetInterfaceDnsSettings`);
  - `dnsset::set(guid: &str, servers: &[Ipv4Addr]) -> Result<(), u32>` — `DNS_INTERFACE_SETTINGS` версії 1, `Flags = DNS_SETTING_NAMESERVER`, `NameServer` — адреси через кому; порожній список — `""`, тобто автоматично;
  - `dnsset::flush_cache()` (`DnsFlushResolverCache` з `dnsapi.dll`, збій ігнорується);
  - обидві функції завантажуються через `GetProcAddress`;
  - у `fixes.rs`:
    - `Fix::Dns { provider: String }` (при відкаті `provider` не читається);
    - `Backup.dns: Vec<DnsSaved>`, де `DnsSaved { adapter: String, manual: bool, servers: Vec<String> }`;
    - `Change::Dns { adapter: String, servers: Vec<String> }` (порожньо — автоматично);
    - `fixes::apply_dns(backup: &mut Backup, adapter: &str, manual: bool, current: &[String], new: [Ipv4Addr; 2]) -> Change` — у копію лише перший раз для адаптера; для `manual == false` зберігаються порожні `servers`;
    - `fixes::undo` для `Fix::Dns` повертає `Change::Dns` зі збереженими значеннями (`manual == false` → порожньо) і копію без запису цього адаптера.
  - `netfix::execute`: для `Fix::Dns` адаптер звіряється з `netinfo::adapters()` (будь-який тип) замість `wlan::interfaces()`; провайдер — через `servers_of` (невідомий → `ERROR_INVALID_DATA`); відкат — через `restore_ok`; без `supported()` — `ERROR_NOT_SUPPORTED` (50).
  - `netfix::write`: `Change::Dns` → `dnsset::set`, далі `flush_cache`.

- [ ] **Step 1: Write the failing tests:**

```rust
// fixes.rs
#[test] fn dns_first_apply_saves_auto_as_empty()         // manual false, current ["192.168.1.1"] → DnsSaved{manual false, servers []}; Change servers ["1.1.1.1","1.0.0.1"]
#[test] fn dns_second_apply_keeps_first_saved()
#[test] fn dns_undo_restores_manual_list()               // manual true ["9.9.9.9"] → Change::Dns{servers ["9.9.9.9"]}, запис прибрано
#[test] fn dns_undo_auto_is_empty_list()
#[test] fn old_backup_without_dns_loads()                // JSON без "dns" → dns порожній, решта як була
// netfix.rs (лише перевірка, без запису: винести перевірку в `fn check_dns(task: &Task, adapters: &[String]) -> Result<Option<[Ipv4Addr; 2]>, u32>`)
#[test] fn dns_task_rejects_unknown_provider()           // provider "Evil" → Err(13)
#[test] fn dns_task_rejects_absent_adapter()             // адаптер не з переліку → Err(13)
#[test] fn dns_restore_rejects_bad_addresses()           // undo з копією ["0.0.0.0"] → Err(13)
// dnsset.rs
#[test] fn supported_is_true_on_this_windows()           // тест ПК — Windows 11 (не змінює систему)
```

- [ ] **Step 2:** FAIL.
- [ ] **Step 3:** Реалізувати. Старі виправлення Wi-Fi поводяться як раніше: їхні наявні тести мають пройти без змін.
- [ ] **Step 4:** `cargo test --workspace` і clippy — PASS.
- [ ] **Step 5:** Коміт «Мережа: зміна DNS з відкатом через процес з правами».

---

### Task 5: Потік тесту швидкості й тиша сторожа

**Files:**
- Create: `crates/opti-app/src/speedtest.rs`
- Modify: `crates/opti-app/src/netwatch.rs` (`quiet`), `crates/opti-app/src/main.rs` (`mod speedtest;`)

**Interfaces:**
- Consumes: `speedtest` з Task 1, `http` і `netcost` з Task 3, `netinfo::ping`.
- Produces:
  - `netwatch::quiet(for_: Duration)` — доки не мине, у `step` `Lost` → `Skipped` і для шлюзу, і для інтернету (ruling 2); `Duration::ZERO` знімає тишу;
  - `speedtest::State { Idle, Confirm /* лімітне, чекає підтвердження */, Running { phase: Phase, elapsed_ms: u32, mbps: f64, ping: Option<u32> }, Done(Report), Failed(u32) }`;
  - `speedtest::state() -> State` (знімок під `Mutex`);
  - `speedtest::start(confirmed: bool)` — фоновий потік `opti-net-speed`: `metered()`; лімітне й `!confirmed` → `Confirm`; інакше три фази; поки працює — `crate::ui::refresh_net()` раз на 250 мс; повторний виклик, поки тест іде, нічого не робить;
  - `speedtest::stop()` — зупиняє тест, стан стає `Idle`, частковий результат не показується;
  - `speedtest::cancel_confirm()` — `Confirm` → `Idle`;
  - фаза для тестів: `fn run_phase(phase: Phase, cap: Option<u64>, stop: &AtomicBool, transfer: impl Fn(&AtomicU64, &AtomicBool) -> Result<(), u32> + Sync, ping: impl FnMut() -> Option<u32>, clock: impl Fn() -> u32) -> Result<PhaseRaw, u32>` — `STREAMS` потоків `transfer` (для `Idle` — жодного); фаза закінчується через `PHASE_MS`, на `cap`, на `stop` або коли всі потоки завершилися з помилкою; помилка всіх потоків без жодного байта — `Err(код)`.
  - Справжній `transfer`:
    - для `Down` — `http::get(HOST, 443, true, DOWN_PATH, …)` по колу до кінця фази;
    - для `Up` — `http::post(HOST, 443, true, UP_PATH, &[0; UP_CHUNK], …)` по колу. Тіло з нулів годиться, бо WinHTTP тіло запиту не стискає.

- [ ] **Step 1: Write the failing tests** (підставні `transfer`, `ping` і годинник; без мережі):

```rust
#[test] fn quiet_turns_losses_into_skips()     // з `quiet(40 с)` крок із втратами дає Probe::Skipped; після `quiet(ZERO)` — Lost
#[test] fn idle_phase_has_no_transfer()        // Phase::Idle: transfer не викликано, bytes 0, pings ≈ PHASE_MS / PING_EVERY_MS
#[test] fn metered_cap_stops_phase()           // transfer додає по 10 МБ; cap Some(100 000 000) → фаза скінчилась, bytes < 100 000 000 + STREAMS·10 МБ
#[test] fn stop_ends_phase_early()             // stop через 300 мс годинника → elapsed_ms < PHASE_MS
#[test] fn failed_transfer_is_an_error()       // усі transfer → Err(12029) без байтів → Err(12029)
#[test] fn mark_is_set_at_warmup()             // mark == Some((≥ WARMUP_MS, bytes на той момент))
```

- [ ] **Step 2:** FAIL.
- [ ] **Step 3:** Реалізувати. Сторож отримує `quiet(40 с)` на старті тесту й `quiet(5 с)` наприкінці, зокрема після зупинки чи помилки.
- [ ] **Step 4:** Тести й clippy — PASS.
- [ ] **Step 5:** Коміт «Мережа: потік тесту швидкості».

---

### Task 6: Картки «Тест швидкості» і «DNS» на вкладці

**Files:**
- Create: `crates/opti-app/src/nettest.rs`
- Modify:
  - `crates/opti-app/ui/net.slint` — властивості й колбеки в `Net`; дві `RowsCard` у сітці: «Тест швидкості» — ліва колонка одразу після «Швидкість наживо»; «DNS» — права колонка між «Адаптерами» й «Налаштуваннями»;
  - `crates/opti-app/src/netpage.rs`:
    - `fill` — нові властивості;
    - `connect` — нові колбеки;
    - `fix_of` — `"dns:<провайдер>"` → `Fix::Dns`;
    - `act` для `Fix::Dns` бере GUID адаптера маршруту, а не Wi-Fi;
    - знімок — нові поля зразка;
  - `crates/opti-app/src/main.rs` (`mod nettest;`);
  - `data/locales/uk.json`, `data/locales/en.json`;
  - `docs/screenshots/net-sample.json` (поля `speed_test` і `dns`).

**Interfaces:**
- Consumes: `speedtest::{state, start, stop, cancel_confirm}` (Task 5), `dns::{targets, measure, query_ms, rank}` (Task 2), `dnsset::supported` (Task 4), `netfix::backup()`, `Slow::route_adapter()`.
- Produces:
  - `Net`:
    - `in property <[NetRow]> test-rows; in property <string> test-note; in property <string> test-action; callback test-action();`
    - `in property <[NetRow]> dns-rows; in property <string> dns-note; in property <string> dns-action; in property <bool> dns-action-enabled; callback dns-test();`
  - `nettest::test_view(state: &speedtest::State, metered: bool) -> (Vec<NetRow>, String /* note */, String /* action */)`:
    - `Idle` — немає рядків, примітка `net.test.hint`, дія «Почати тест»;
    - `Confirm` — рядок id `test:confirm`: `button` «Почати», `undo` «Скасувати», текст `net.test.metered`;
    - `Running` — рядок «Фаза N з 3: …» з наживо Мбіт/с і пінгом, дія «Зупинити»;
    - `Done` — рядки:
      - «Завантаження — X Мбіт/с»;
      - «Віддача — Y Мбіт/с»;
      - «Пінг у спокої — медіана»;
      - «Під завантаженням — медіана, гірші 5 % — p95 (+приріст)», рівень за оцінкою;
      - «Під віддачею — …»;
      - оцінка з порадою (ruling 6);
      примітка — витрачений трафік; дія «Почати знову»;
    - `Failed` — рядок «bad» з кодом, дія «Спробувати ще»;
  - `nettest::dns_view(input: &DnsInput) -> (Vec<NetRow>, String, String)`, де `DnsInput { current: Vec<Ipv4Addr>, results: Option<Vec<Measured>>, running: bool, supported: bool, saved: Option<DnsSaved> /* для адаптера маршруту */, busy: Option<String>, statuses }`:
    - рядки провайдерів після тесту мають id `dns:<назва>` і кнопку «Використати», крім поточного;
    - рядок відкату — id `dns:undo`, `undo` «Повернути як було»;
    - рівень `ok` — найшвидший, `info` — решта, `bad` — «не відповідає».
  - Рівні рядків тесту: `Good` → `ok`, `Noticeable` → `warn`, `Bad`/`VeryBad` → `bad`.
  - Тексти (uk; en — переклад):
    - `net.test.metered` = «Тест витратить до 200 МБ мобільного трафіку»;
    - `net.test.grade.good` / `.noticeable` / `.bad` / `.very_bad` = «добре» / «помітно» / «погано» / «дуже погано»;
    - `net.test.advice.router` = «Увімкніть на роутері SQM або QoS, якщо він їх має: це прибирає затримку під навантаженням.»;
    - `net.test.advice.phone` = «Це мобільна мережа — з комп'ютера не лікується. Для гри не завантажуйте нічого паралельно.»;
    - `net.dns.old_windows` = «Змінити DNS з Opti можна у Windows 10 2004 і новіших.»

- [ ] **Step 1: Write the failing tests** (`nettest.rs`, чисті функції видів):

```rust
#[test] fn idle_shows_start_only()                     // Idle → rows порожні, action == t("net.test.start")
#[test] fn confirm_row_has_start_and_cancel()          // Confirm → один рядок id "test:confirm", button і undo непорожні
#[test] fn done_rows_carry_grade_level()               // Report з rise 110 → рядок оцінки level "bad", текст містить p95
#[test] fn done_without_grade_says_ping_unknown()      // grade None → рядок level "unknown" і жодної поради
#[test] fn advice_depends_on_metered()                 // Noticeable, metered → net.test.advice.phone; не metered → .router; Good → без поради
#[test] fn dns_before_test_has_no_use_buttons()        // results None → жодного рядка з id "dns:<провайдер>"
#[test] fn dns_after_test_offers_all_but_current()     // поточний Cloudflare → «Використати» в 4 рядках, не в Cloudflare
#[test] fn dns_without_support_has_no_buttons()        // supported false → кнопок немає, note == t("net.dns.old_windows")
#[test] fn dns_undo_row_when_saved()                   // saved Some → рядок "dns:undo" з undo
// netpage.rs
#[test] fn dns_fix_id_maps_to_provider()               // fix_of("dns:Quad9") == Some(Fix::Dns{provider "Quad9"})
```

  Тест, що кожен ключ є в обох мовах, уже є: він покриває нові ключі.
- [ ] **Step 2:** FAIL.
- [ ] **Step 3:** Реалізувати.
  - DNS-тест — фоновий потік `opti-net-dns`: по потоку на сервер (ruling 9), результат через `invoke_from_event_loop`.
  - Клік «Використати» → `act("dns:<назва>", false)`, «Повернути як було» → `act("dns:undo", true)`. Обидва йдуть тим самим `netfix::apply`, після чого `collect()`.
  - «Почати» в рядку `test:confirm` → `speedtest::start(true)`, «Скасувати» → `cancel_confirm()`.
- [ ] **Step 4:** Тести й clippy — PASS.
  - Контролер робить `build3` і знімки `--page net --screenshot` зі зразком на 1100 і 1400 px, у темній і світлій темі.
  - Стани на знімках: тест не запускали; підтвердження; результат «погано»; DNS до тесту; DNS після тесту з позначкою відкату.
- [ ] **Step 5:** Коміт «Мережа: картки тесту швидкості й DNS».

---

### Task 7: Жива перевірка, заміри, журнал (виконує контролер)

- [ ] Розмір exe ≤ 14 680 064 (бюджет 14 МБ, погоджено користувачем 18.11.2026).
- [ ] Користувач 18.11.2026 дозволив на цьому ПК справжній тест швидкості, тест DNS і зміну DNS з відкатом.
- [ ] У треї зі сторожем за 10 хв ЦП і пам'ять не гірші, ніж після 4а (0,08 % одного ядра, 3,1–3,35 МБ). Код тесту в треї не працює.
- [ ] **Тест швидкості** на цьому ПК (кабель, не лімітне; трафік до ~1 ГБ на 100 Мбіт/с) — **лише з дозволу користувача**. Перевірити: числа, оцінку, «Зупинити» посеред фази, і що в журналі обривів після тесту нічого не з'явилося.
- [ ] **Тест DNS** — лише читання (запити до чужих серверів). Теж за дозволом користувача, бо це звернення до зовнішніх серверів. Перевірити сортування й позначки.
- [ ] **Зміна DNS і «Повернути як було»** на цьому ПК — **лише з дозволу користувача**. Без дозволу записати як неперевірене.
- [ ] Записати в `docs/rewrite-plan.md`:
  - розділ 14 «Етап 6, частина 4б»;
  - рядок етапу 6;
  - відомі дрібниці;
  - що перевірити на ноутбуці на роздачі з телефона (підтвердження лімітного й ліміт 100 МБ).
