//! Equalizer APO на пристрої: знімок реєстру, виконання плану змін і резервна копія.
//!
//! План складає `opti_core::audio::fx`, тут — лише читання й запис. Ключі лежать у
//! справжньому `HKLM` або, коли `OPTI_FX_SANDBOX=1`, у пісочниці
//! `HKCU\Software\Opti\sandbox\fx\<той самий шлях без «HKLM\»>` — для розробки й тестів.
//! Права на ключі Opti не змінює: не вдалося записати — повертає текст помилки.

use crate::devices::{flow_key, CHILD_APOS};
use crate::reg::{self, Hive, Value};
use opti_core::audio::apo::device_pattern;
use opti_core::audio::fx::{self, Flow, Key, Op, Snapshot};
use serde_json::json;
use windows_sys::Win32::System::Registry::{REG_EXPAND_SZ, REG_MULTI_SZ, REG_SZ};

/// Змінна середовища: `1` — працювати в пісочниці замість справжнього реєстру.
pub const SANDBOX_ENV: &str = "OPTI_FX_SANDBOX";
/// Пісочниця в `HKCU`: під нею повторюються шляхи `HKLM`.
pub const SANDBOX: &str = r"Software\Opti\sandbox\fx";

/// Де лежать ключі. Тести передають корінь явно й не чіпають змінних середовища.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Root {
    Real,
    /// Шлях у `HKCU`, під яким повторюються шляхи `HKLM`.
    Sandbox(String),
}

impl Root {
    /// Корінь за змінною [`SANDBOX_ENV`].
    pub fn current() -> Root {
        if std::env::var_os(SANDBOX_ENV).is_some_and(|value| value == "1") {
            Root::Sandbox(SANDBOX.to_string())
        } else {
            Root::Real
        }
    }

    /// Шлях у `HKLM` → вулик і шлях у цьому корені.
    fn locate(&self, path: &str) -> (Hive, String) {
        match self {
            Root::Real => (Hive::LocalMachine, path.to_string()),
            Root::Sandbox(base) => (Hive::CurrentUser, format!(r"{base}\{path}")),
        }
    }

    pub(crate) fn open(&self, path: &str) -> Option<reg::Key> {
        let (hive, path) = self.locate(path);
        reg::open(hive, &path, false)
    }

    /// Повний шлях для повідомлень і резервної копії.
    fn describe(&self, path: &str) -> String {
        match self.locate(path) {
            (Hive::LocalMachine, path) => format!(r"HKLM\{path}"),
            (Hive::CurrentUser, path) => format!(r"HKCU\{path}"),
        }
    }
}

/// Ключі одного пристрою з перевіреним `{guid}`.
struct Device {
    /// `…\MMDevices\Audio\<Render|Capture>\{guid}`.
    path: String,
    /// `{guid}` у нижньому регістрі.
    guid: String,
}

impl Device {
    /// `None` — `guid` не має вигляду `{xxxxxxxx-…}`: з таким не читаємо й не пишемо нічого.
    fn new(flow: Flow, guid: &str) -> Option<Device> {
        // Та сама умова, що й для рядка `Device:` у конфігу, але без префікса кінцевої точки:
        // інакше `{x}\..\Run` чи `{0.0.1…}.{guid}` вказали б не на той ключ.
        let guid = device_pattern(guid).filter(|pattern| pattern.eq_ignore_ascii_case(guid))?;
        Some(Device { path: format!(r"{}\{guid}", flow_key(flow)), guid })
    }

    fn key(&self, key: &Key) -> String {
        match key {
            Key::Fx => format!(r"{}\FxProperties", self.path),
            Key::Child => format!(r"{CHILD_APOS}\{}", self.guid),
            Key::ChildRoot => CHILD_APOS.to_string(),
        }
    }
}

/// Ті самі байти для плану, копії й відкату.
pub struct Backup<'a> {
    root: &'a Root,
    flow: Flow,
    device: Device,
    fx: Option<Vec<reg::RawValue>>,
    child: Option<Vec<reg::RawValue>>,
    child_root: bool,
    pub snapshot: Snapshot,
}

pub fn backup_at<'a>(root: &'a Root, flow: Flow, guid: &str) -> Result<Backup<'a>, String> {
    let device = Device::new(flow, guid).ok_or_else(|| format!("Неправильний ідентифікатор пристрою: {guid}"))?;
    let read = |path: &str| {
        let (hive, full) = root.locate(path);
        reg::read_values(hive, &full)
            .map_err(|code| format!("{}: {}", root.describe(path), std::io::Error::from_raw_os_error(code as i32)))
    };
    let fx = read(&device.key(&Key::Fx))?;
    let child = read(&device.key(&Key::Child))?;
    let parent = read(CHILD_APOS)?;
    let properties = read(&format!(r"{}\Properties", device.path))?;
    let mut snapshot = Snapshot::default();
    if let Some(raw) = &fx {
        read_fx(reg::decode_values(raw.clone()), &mut snapshot);
    }
    snapshot.combined = properties.iter().flatten().any(|(n, ..)| n.eq_ignore_ascii_case(fx::COMBINED));
    snapshot.legacy_child = parent.iter().flatten().any(|(n, ..)| n.eq_ignore_ascii_case(&device.guid));
    snapshot.child = child.as_ref().map(|raw| {
        reg::decode_values(raw.clone())
            .into_iter()
            .filter_map(|(name, value)| match value {
                Value::Str(text) => Some((name, text)),
                _ => None,
            })
            .collect()
    });
    Ok(Backup { root, flow, device, fx, child, child_root: parent.is_some(), snapshot })
}

fn read_fx(values: Vec<(String, Value)>, s: &mut Snapshot) {
    s.fx_exists = true;
    for (name, value) in values {
        let name = name.to_ascii_lowercase();
        match value {
            Value::Str(text) => {
                s.fx.insert(name.clone(), text);
            }
            // Windows пише сюди 1, коли «Покращення звуку» вимикають, і 0 або нічого — коли вмикають.
            Value::Dword(flag) if flag != 0 && name.eq_ignore_ascii_case(fx::DISABLE_ENHANCEMENTS) => {
                s.effects_off = true;
            }
            _ => {}
        }
        s.fx_names.insert(name);
    }
}

/// Чи стоїть Equalizer APO на пристрої ([`fx::installed`]) — та сама умова, що й у плані
/// увімкнення/вимкнення. Читається лише `FxProperties`, тож це дешево й для списку пристроїв.
/// Запис у `Child APOs` без Equalizer APO в `FxProperties` (увімкнення зупинилося посередині)
/// — не встановлено. Неправильний `guid` — `false`.
pub fn installed_at(root: &Root, flow: Flow, guid: &str) -> bool {
    fx::installed(flow, &fx_only_at(root, flow, guid))
}

/// Знімок лише з `FxProperties` — для списку пристроїв: стан Equalizer APO і чи Windows
/// його обходить. Неправильний `guid` — порожній знімок.
pub(crate) fn fx_only_at(root: &Root, flow: Flow, guid: &str) -> Snapshot {
    let mut s = Snapshot::default();
    if let Some(device) = Device::new(flow, guid) {
        if let Some(key) = root.open(&device.key(&Key::Fx)) {
            read_fx(key.values(), &mut s);
        }
    }
    s
}

/// Чи є в реєстрі сам пристрій (`…\MMDevices\Audio\<Render|Capture>\{guid}`).
/// Неправильний `guid` — `false`.
pub fn endpoint_exists_at(root: &Root, flow: Flow, guid: &str) -> bool {
    Device::new(flow, guid).is_some_and(|device| root.open(&device.path).is_some())
}

#[derive(Debug)]
pub enum ApplyError {
    Write(String),
    Incomplete(String),
}

impl Backup<'_> {
    pub fn unusual(&self) -> bool {
        self.fx
            .iter()
            .flatten()
            .any(|(name, kind, _)| *kind != REG_SZ && fx::APO_NAMES.iter().any(|slot| name.eq_ignore_ascii_case(slot)))
    }

    pub fn apply(&self, ops: &[Op]) -> Result<(), ApplyError> {
        if self.unusual() || ops.contains(&Op::DeleteKey(Key::ChildRoot)) {
            return Err(ApplyError::Write(self.device.path.clone()));
        }
        execute(ops, |op| run(self.root, &self.device, op), |op| self.undo(op))
    }

    fn undo(&self, op: &Op) -> Result<(), u32> {
        let (key, name) = location(op);
        let (hive, path) = self.root.locate(&self.device.key(key));
        let values = match key {
            Key::Fx => self.fx.as_deref(),
            Key::Child => self.child.as_deref(),
            Key::ChildRoot => self.child_root.then_some(&[][..]),
        };
        if let Some(name) = name {
            return match values.unwrap_or_default().iter().find(|(n, ..)| n.eq_ignore_ascii_case(name)) {
                Some((n, kind, data)) => reg::set_value(hive, &path, n, *kind, data),
                None => reg::delete_value(hive, &path, name),
            };
        }
        match (op, values) {
            (Op::CreateKey(_), None) => delete_if_empty(hive, &path),
            (Op::DeleteKey(_) | Op::DeleteKeyIfEmpty(_), Some(values)) => {
                reg::create_key(hive, &path)?;
                for (name, kind, data) in values {
                    reg::set_value(hive, &path, name, *kind, data)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

fn execute(
    ops: &[Op],
    mut run: impl FnMut(&Op) -> Result<(), String>,
    mut undo: impl FnMut(&Op) -> Result<(), u32>,
) -> Result<(), ApplyError> {
    for (index, op) in ops.iter().enumerate() {
        if let Err(error) = run(op) {
            let mut failure = None;
            for done in ops[..index].iter().rev() {
                if let Err(code) = undo(done) {
                    failure = Some(code);
                }
            }
            return Err(match failure {
                Some(code) => ApplyError::Incomplete(format!("{error}, rollback: {code}")),
                None => ApplyError::Write(error),
            });
        }
    }
    Ok(())
}

fn delete_if_empty(hive: Hive, path: &str) -> Result<(), u32> {
    if reg::empty_key(hive, path)? {
        reg::delete_key(hive, path)
    } else {
        Ok(())
    }
}

fn location(op: &Op) -> (&Key, Option<&str>) {
    match op {
        Op::CreateKey(key) | Op::DeleteKey(key) | Op::DeleteKeyIfEmpty(key) => (key, None),
        Op::SetString { key, name, .. } | Op::SetMulti { key, name, .. } | Op::DeleteValue { key, name } => {
            (key, Some(name.as_str()))
        }
    }
}

fn run(root: &Root, device: &Device, op: &Op) -> Result<(), String> {
    let (key, name) = location(op);
    let path = device.key(key);
    let (hive, full) = root.locate(&path);
    let result = match op {
        Op::CreateKey(_) => reg::create_key(hive, &full),
        Op::SetString { name, value, .. } => reg::set_value(hive, &full, name, REG_SZ, &utf16z(value)),
        Op::SetMulti { name, values, .. } => reg::set_value(hive, &full, name, REG_MULTI_SZ, &multi_sz(values)),
        Op::DeleteValue { name, .. } => reg::delete_value(hive, &full, name),
        // Копія охоплює лише значення ключа. Вкладені ключі видаляти не можна.
        Op::DeleteKey(_) => reg::delete_key(hive, &full),
        Op::DeleteKeyIfEmpty(_) => delete_if_empty(hive, &full),
    };
    result.map_err(|code| {
        let place = match name {
            Some(name) => format!("{} ({name})", root.describe(&path)),
            None => root.describe(&path),
        };
        format!("{place}: {}", std::io::Error::from_raw_os_error(code as i32))
    })
}

/// Рядок для `REG_SZ`: UTF-16 LE із завершальним нулем.
fn utf16z(text: &str) -> Vec<u8> {
    crate::wide(text).into_iter().flat_map(u16::to_le_bytes).collect()
}

/// Список для `REG_MULTI_SZ`: рядки з нулями й ще один нуль у кінці.
fn multi_sz(values: &[String]) -> Vec<u8> {
    let mut data: Vec<u8> = values.iter().flat_map(|value| utf16z(value)).collect();
    data.extend([0, 0]);
    data
}

impl Backup<'_> {
    pub fn json(&self) -> serde_json::Value {
        let keys: Vec<_> = [(Key::Fx, &self.fx), (Key::Child, &self.child)]
            .into_iter()
            .map(|(key, raw)| {
                let path = self.device.key(&key);
                let values = raw.as_ref().map(|values| {
                    values
                        .iter()
                        .map(|(name, kind, data)| {
                            let hex: String = data.iter().map(|byte| format!("{byte:02x}")).collect();
                            let mut value = json!({ "name": name, "type": kind, "hex": hex });
                            if *kind == REG_SZ || *kind == REG_EXPAND_SZ {
                                value["text"] = reg::utf16_string(data).into();
                            }
                            value
                        })
                        .collect::<Vec<_>>()
                });
                json!({ "path": self.root.describe(&path), "values": values })
            })
            .collect();
        json!({ "flow": self.flow, "guid": self.device.guid, "keys": keys })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opti_core::audio::fx::{MFX, MODES, SFX};
    use windows_sys::Win32::System::Registry::{REG_BINARY, REG_DWORD};

    fn snapshot_at(root: &Root, flow: Flow, guid: &str) -> Snapshot {
        backup_at(root, flow, guid).expect("копія").snapshot
    }

    fn apply_at(root: &Root, flow: Flow, guid: &str, ops: &[Op]) -> Result<(), ApplyError> {
        backup_at(root, flow, guid).map_err(ApplyError::Write)?.apply(ops)
    }

    const NV_SFX: &str = "{C9453E73-8C5C-4463-9984-AF8BAB2F5447}";
    const NV_MFX: &str = "{13AB3EBD-137E-4903-9D89-60BE8277FD17}";
    const AUDIO: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio";
    const CHILD_ROOT: &str = r"SOFTWARE\EqualizerAPO\Child APOs";

    /// Власне піддерево пісочниці для одного тесту: паралельні тести не заважають один одному.
    /// Прибирається й тоді, коли тест упав.
    struct Sandbox {
        path: String,
        root: Root,
        // Tests share the sandbox key: one test's cleanup must not delete it under another's write
        // (ERROR_KEY_DELETED, 1018), so sandboxes take turns.
        _turn: std::sync::MutexGuard<'static, ()>,
    }

    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    impl Sandbox {
        fn new(test: &str) -> Sandbox {
            let turn = TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let path = format!(r"{SANDBOX}\test-{test}-{}", std::process::id());
            reg::delete_tree(Hive::CurrentUser, &path).expect("старі залишки");
            Sandbox { root: Root::Sandbox(path.clone()), path, _turn: turn }
        }

        /// Шлях `HKLM` → шлях у цій пісочниці.
        fn at(&self, path: &str) -> String {
            format!(r"{}\{path}", self.path)
        }

        fn write(&self, path: &str, name: &str, kind: u32, data: &[u8]) {
            reg::set_value(Hive::CurrentUser, &self.at(path), name, kind, data).expect("запис у пісочницю");
        }

        fn exists(&self, path: &str) -> bool {
            reg::key_exists(Hive::CurrentUser, &self.at(path))
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = reg::delete_tree(Hive::CurrentUser, &self.path);
            // Спільний ключ пісочниці — лише якщо в ньому вже нічого немає (інші тести не зачіпаються).
            let _ = reg::delete_key(Hive::CurrentUser, SANDBOX);
        }
    }

    fn sz(text: &str) -> Vec<u8> {
        text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
    }

    fn device(flow: Flow, guid: &str) -> String {
        let kind = if flow == Flow::Render { "Render" } else { "Capture" };
        format!(r"{AUDIO}\{kind}\{guid}")
    }

    fn lower(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_ascii_lowercase()).collect()
    }

    #[test]
    fn sandbox_round_trip_restores_the_device() {
        let sandbox = Sandbox::new("round-trip");
        // (напрям, guid, підготовка реєстру, режими, які лишає вимкнення)
        type Setup = fn(&Sandbox, &str);
        let cases: [(Flow, &str, Setup, &[&str]); 4] = [
            // Вивід NVIDIA як у `backup_NVIDIA…reg`: SFX і MFX драйвера.
            (
                Flow::Render,
                "{00000000-0000-0000-0000-0000000000a1}",
                |s, fx_key| {
                    s.write(fx_key, SFX, REG_SZ, &sz(NV_SFX));
                    s.write(fx_key, MFX, REG_SZ, &sz(NV_MFX));
                    s.write(fx_key, "{1b5c2483-0839-4523-ba87-95f89d27bd8c},3", REG_DWORD, &1u32.to_le_bytes());
                },
                &[MODES[0], MODES[2]],
            ),
            // Мікрофон цього ПК: ключ є, APO немає.
            (
                Flow::Capture,
                "{00000000-0000-0000-0000-0000000000a2}",
                |s, fx_key| s.write(fx_key, "{9e6136e0-57ab-4949-b57a-3627be142855},100", REG_SZ, &sz("SWD\\X")),
                &[MODES[0]],
            ),
            // Ключа `FxProperties` немає зовсім.
            (
                Flow::Render,
                "{00000000-0000-0000-0000-0000000000a3}",
                |s, fx_key| {
                    let properties = fx_key.replace("FxProperties", "Properties");
                    s.write(&properties, "{a45c254e-df1c-4efd-8020-67d146a850e0},2", REG_SZ, &sz("Динаміки"));
                },
                &[],
            ),
            // Об'єднаний Bluetooth-пристрій: порожній `FxProperties`, `COMBINED` у `Properties`.
            (
                Flow::Render,
                "{00000000-0000-0000-0000-0000000000a4}",
                |s, fx_key| {
                    reg::create_key(Hive::CurrentUser, &s.at(fx_key)).expect("порожній ключ");
                    let properties = fx_key.replace("FxProperties", "Properties");
                    s.write(&properties, fx::COMBINED, REG_BINARY, &[1, 0]);
                },
                &[MODES[0], MODES[1]],
            ),
        ];
        for (flow, guid, setup, modes_left) in cases {
            let fx_key = format!(r"{}\FxProperties", device(flow, guid));
            setup(&sandbox, &fx_key);
            let before = snapshot_at(&sandbox.root, flow, guid);
            assert!(before.fx.keys().all(|name| before.fx_names.contains(name)), "{guid}");
            assert!(!fx::installed(flow, &before), "{guid}");

            let ops = fx::install(flow, &before).expect("план увімкнення");
            apply_at(&sandbox.root, flow, guid, &ops).expect("увімкнення в пісочниці");
            let on = snapshot_at(&sandbox.root, flow, guid);
            assert!(fx::installed(flow, &on), "{guid}: {on:?}");
            assert_eq!(on.child.as_ref().expect("запис у Child APOs")["Version"], fx::VERSION);
            assert!(sandbox.exists(&format!(r"{CHILD_ROOT}\{guid}")), "{guid}");
            // Режим обробки (у SFX / MFX / EFX) записано як REG_MULTI_SZ з одним рядком.
            for mode in modes_left {
                let written = reg::read_raw(Hive::CurrentUser, &sandbox.at(&fx_key), mode);
                assert_eq!(written, Some((REG_MULTI_SZ, [sz(fx::DEFAULT_MODE), vec![0, 0]].concat())), "{guid}");
            }

            let ops = fx::uninstall(flow, &on).expect("план вимкнення");
            apply_at(&sandbox.root, flow, guid, &ops).expect("вимкнення в пісочниці");
            let after = snapshot_at(&sandbox.root, flow, guid);
            assert_eq!(after.fx_exists, before.fx_exists, "{guid}");
            assert_eq!(after.fx, before.fx, "{guid}");
            assert_eq!(after.child, None, "{guid}");
            assert_eq!(after.combined, before.combined, "{guid}");
            // Як і `DeviceSelector`, вимкнення лишає додані режими обробки (задача 4).
            let mut expected = before.fx_names.clone();
            expected.extend(lower(modes_left));
            assert_eq!(after.fx_names, expected, "{guid}");
            assert!(!sandbox.exists(CHILD_ROOT), "порожній `Child APOs` прибрано");
        }
        let combined = snapshot_at(&sandbox.root, Flow::Render, "{00000000-0000-0000-0000-0000000000a4}");
        assert!(combined.combined);
        drop(sandbox);
        assert!(!reg::key_exists(Hive::CurrentUser, &format!(r"{SANDBOX}\test-round-trip-{}", std::process::id())));
    }

    #[test]
    fn orphan_child_record_is_listed_as_off_and_removed_by_uninstall() {
        let sandbox = Sandbox::new("orphan");
        let (orphan, on) = ("{00000000-0000-0000-0000-0000000000a9}", "{00000000-0000-0000-0000-0000000000aa}");
        for (guid, name) in [(orphan, "Fifine"), (on, "Гарнітура")] {
            let path = device(Flow::Capture, guid);
            sandbox.write(&path, "DeviceState", REG_DWORD, &1u32.to_le_bytes());
            sandbox.write(
                &format!(r"{path}\Properties"),
                "{a45c254e-df1c-4efd-8020-67d146a850e0},2",
                REG_SZ,
                &sz(name),
            );
            sandbox.write(
                &format!(r"{path}\FxProperties"),
                "{e4870e26-3cc5-4cd2-ba46-ca0a9a70ed04},0",
                REG_SZ,
                &sz(name),
            );
        }
        // Гарнітура увімкнена повністю.
        let ops = fx::install(Flow::Capture, &snapshot_at(&sandbox.root, Flow::Capture, on)).expect("план увімкнення");
        apply_at(&sandbox.root, Flow::Capture, on, &ops).expect("увімкнення");
        // Увімкнення мікрофона зупинилося після запису в `Child APOs`: у `FxProperties` нічого.
        let ops = fx::install(Flow::Capture, &snapshot_at(&sandbox.root, Flow::Capture, orphan)).expect("план");
        let child_only: Vec<Op> = ops
            .into_iter()
            .filter(|op| !matches!(op, Op::SetString { key: Key::Fx, .. } | Op::SetMulti { key: Key::Fx, .. }))
            .collect();
        apply_at(&sandbox.root, Flow::Capture, orphan, &child_only).expect("запис у Child APOs");
        assert!(sandbox.exists(&format!(r"{CHILD_ROOT}\{orphan}")));

        let listed: Vec<(String, bool)> = crate::devices::endpoints_at(&sandbox.root, Flow::Capture, true)
            .into_iter()
            .map(|d| (d.name, d.apo))
            .collect();
        assert_eq!(listed, [("Fifine".to_string(), false), ("Гарнітура".to_string(), true)]);
        assert!(!installed_at(&sandbox.root, Flow::Capture, orphan));
        assert!(installed_at(&sandbox.root, Flow::Capture, on));
        // Від'єднану гарнітуру (стан 8) теж ураховано: секція мікрофона чекає на неї в конфігу.
        sandbox.write(&device(Flow::Capture, on), "DeviceState", REG_DWORD, &8u32.to_le_bytes());
        assert!(crate::devices::capture_apo_any_at(&sandbox.root));

        // Вимкнення прибирає сирітський запис; `FxProperties` і запис гарнітури не зачеплено.
        let before = snapshot_at(&sandbox.root, Flow::Capture, orphan);
        let ops = fx::uninstall(Flow::Capture, &before).expect("план прибирання");
        apply_at(&sandbox.root, Flow::Capture, orphan, &ops).expect("прибирання");
        let after = snapshot_at(&sandbox.root, Flow::Capture, orphan);
        assert_eq!(after.child, None);
        assert_eq!((after.fx_exists, &after.fx, &after.fx_names), (before.fx_exists, &before.fx, &before.fx_names));
        assert!(sandbox.exists(&format!(r"{CHILD_ROOT}\{on}")));
        assert!(installed_at(&sandbox.root, Flow::Capture, on));
    }

    #[test]
    fn snapshot_reads_names_in_lower_case_and_the_legacy_record() {
        let sandbox = Sandbox::new("snapshot");
        let guid = "{00000000-0000-0000-0000-0000000000B5}";
        let fx_key = format!(r"{}\FxProperties", device(Flow::Capture, guid));
        sandbox.write(&fx_key, "{D04E05A6-594B-4FB6-A80D-01AF5EED7D1D},5", REG_SZ, &sz(NV_SFX));
        sandbox.write(&fx_key, "{D3993A3F-99C2-4402-B5EC-A92A0367664B},5", REG_MULTI_SZ, &sz("a"));
        sandbox.write(&format!(r"{CHILD_ROOT}\{guid}"), "Version", REG_SZ, &sz("2"));
        sandbox.write(&format!(r"{CHILD_ROOT}\{guid}"), "Flag", REG_DWORD, &[0; 4]);
        sandbox.write(CHILD_ROOT, &guid.to_ascii_lowercase(), REG_SZ, &sz("x"));

        let s = snapshot_at(&sandbox.root, Flow::Capture, guid);
        assert!(s.fx_exists);
        assert_eq!(s.fx.get(&SFX.to_ascii_lowercase()).map(String::as_str), Some(NV_SFX));
        assert_eq!(s.fx_names.iter().cloned().collect::<Vec<_>>(), lower(&[SFX, MODES[0]]));
        // У записі `Child APOs` — лише рядки, імена як у реєстрі.
        assert_eq!(s.child, Some([("Version".to_string(), "2".to_string())].into()));
        assert!(s.legacy_child);
        assert!(!s.combined);
        // Інший напрям — інший ключ.
        assert!(!snapshot_at(&sandbox.root, Flow::Render, guid).fx_exists);
    }

    #[test]
    fn windows_effects_off_is_read_and_cleared_by_install() {
        let sandbox = Sandbox::new("effects-off");
        let guid = "{00000000-0000-0000-0000-0000000000b9}";
        let path = device(Flow::Capture, guid);
        sandbox.write(&path, "DeviceState", REG_DWORD, &1u32.to_le_bytes());
        sandbox.write(
            &format!(r"{path}\Properties"),
            "{a45c254e-df1c-4efd-8020-67d146a850e0},2",
            REG_SZ,
            &sz("Мікрофон"),
        );
        let fx_key = format!(r"{path}\FxProperties");
        sandbox.write(&fx_key, "{e4870e26-3cc5-4cd2-ba46-ca0a9a70ed04},0", REG_SZ, &sz("Мікрофон"));
        let ops = fx::install(Flow::Capture, &snapshot_at(&sandbox.root, Flow::Capture, guid)).expect("план");
        apply_at(&sandbox.root, Flow::Capture, guid, &ops).expect("увімкнення");
        let listed = |root: &Root| -> Vec<(bool, bool)> {
            crate::devices::endpoints_at(root, Flow::Capture, true)
                .into_iter()
                .map(|d| (d.apo, d.effects_off))
                .collect()
        };
        assert_eq!(listed(&sandbox.root), [(true, false)]);

        // Так пише Windows, коли в налаштуваннях звуку вимикають «Покращення звуку».
        sandbox.write(&fx_key, fx::DISABLE_ENHANCEMENTS, REG_DWORD, &1u32.to_le_bytes());
        assert!(snapshot_at(&sandbox.root, Flow::Capture, guid).effects_off);
        assert_eq!(listed(&sandbox.root), [(true, true)]);
        // Нуль — ефекти ввімкнено.
        sandbox.write(&fx_key, fx::DISABLE_ENHANCEMENTS, REG_DWORD, &0u32.to_le_bytes());
        assert!(!snapshot_at(&sandbox.root, Flow::Capture, guid).effects_off);

        // Повторне ввімкнення прибирає прапорець, решту не чіпає.
        sandbox.write(&fx_key, fx::DISABLE_ENHANCEMENTS, REG_DWORD, &1u32.to_le_bytes());
        let before = snapshot_at(&sandbox.root, Flow::Capture, guid);
        let ops = fx::install(Flow::Capture, &before).expect("план повторного ввімкнення");
        apply_at(&sandbox.root, Flow::Capture, guid, &ops).expect("повторне ввімкнення");
        let after = snapshot_at(&sandbox.root, Flow::Capture, guid);
        assert!(!after.effects_off && !after.fx_names.contains(&fx::DISABLE_ENHANCEMENTS.to_ascii_lowercase()));
        assert_eq!((&after.fx, &after.child), (&before.fx, &before.child));
        assert_eq!(listed(&sandbox.root), [(true, false)]);
    }

    #[test]
    fn invalid_guid_is_rejected() {
        let sandbox = Sandbox::new("invalid-guid");
        let ops = [Op::CreateKey(Key::Fx), Op::SetString { key: Key::Child, name: "x".into(), value: "y".into() }];
        for guid in [
            "{x}\\..\\Run",
            "{00000000-0000-0000-0000-0000000000a1}\\..\\x",
            "{0.0.1.00000000}.{00000000-0000-0000-0000-0000000000a1}",
            "00000000-0000-0000-0000-0000000000a1",
            "",
        ] {
            assert!(apply_at(&sandbox.root, Flow::Render, guid, &ops).is_err(), "{guid}");
            assert!(backup_at(&sandbox.root, Flow::Render, guid).is_err(), "{guid}");
        }
        assert!(!reg::key_exists(Hive::CurrentUser, &sandbox.path), "у реєстрі нічого");
    }

    #[test]
    fn unusual_apo_slot_type_is_refused_without_writing() {
        let sandbox = Sandbox::new("unusual");
        let guid = "{00000000-0000-0000-0000-0000000000a6}";
        let fx_key = format!(r"{}\FxProperties", device(Flow::Render, guid));
        sandbox.write(&fx_key, MFX, REG_SZ, &sz(NV_MFX));
        assert!(!backup_at(&sandbox.root, Flow::Render, guid).expect("копія").unusual());
        // SFX драйвера записано не рядком: план його не бачить, а вимкнення стерло б.
        sandbox.write(&fx_key, SFX, REG_BINARY, &[1, 2, 3]);
        assert!(backup_at(&sandbox.root, Flow::Render, guid).expect("копія").unusual());

        let s = snapshot_at(&sandbox.root, Flow::Render, guid);
        let ops = fx::install(Flow::Render, &s).expect("план увімкнення");
        assert!(apply_at(&sandbox.root, Flow::Render, guid, &ops).is_err());
        assert_eq!(snapshot_at(&sandbox.root, Flow::Render, guid), s, "нічого не змінено");
        assert!(!sandbox.exists(CHILD_ROOT));
    }

    #[test]
    fn deleting_the_whole_child_apos_key_is_refused_without_writing() {
        let sandbox = Sandbox::new("child-root");
        let other = format!(r"{CHILD_ROOT}\{{00000000-0000-0000-0000-0000000000b8}}");
        sandbox.write(&other, "Version", REG_SZ, &sz("2"));
        let guid = "{00000000-0000-0000-0000-0000000000a8}";
        let ops = [
            Op::CreateKey(Key::Child),
            Op::SetString { key: Key::Child, name: "Version".into(), value: "2".into() },
            Op::DeleteKey(Key::ChildRoot),
        ];
        assert!(apply_at(&sandbox.root, Flow::Render, guid, &ops).is_err());
        assert!(sandbox.exists(&other), "запис іншого пристрою лишився");
        assert!(!sandbox.exists(&format!(r"{CHILD_ROOT}\{guid}")), "жодна операція не виконана");
    }

    #[test]
    fn rollback_continues_after_an_error_and_reports_incomplete_setup() {
        let ops = [Op::CreateKey(Key::Child), Op::CreateKey(Key::Fx), Op::DeleteKey(Key::Child)];
        let mut undone = Vec::new();
        let result = execute(
            &ops,
            |op| if op == &ops[2] { Err("write".into()) } else { Ok(()) },
            |op| {
                undone.push(op.clone());
                if op == &ops[1] {
                    Err(5)
                } else {
                    Ok(())
                }
            },
        );
        assert!(matches!(result, Err(ApplyError::Incomplete(_))));
        assert_eq!(undone, [ops[1].clone(), ops[0].clone()]);
    }

    #[test]
    fn failed_mfx_restores_sfx_and_child_values() {
        let sandbox = Sandbox::new("rollback");
        let guid = "{00000000-0000-0000-0000-0000000000af}";
        let path = device(Flow::Render, guid);
        sandbox.write(&format!(r"{path}\FxProperties"), SFX, REG_SZ, &sz(NV_SFX));
        sandbox.write(&format!(r"{path}\Properties"), fx::COMBINED, REG_DWORD, &[1, 0, 0, 0]);
        let root = &sandbox.root;
        let before = backup_at(root, Flow::Render, guid).expect("копія");
        let ops = fx::install(Flow::Render, &before.snapshot).expect("план");
        let fail_mfx = |op: &Op| {
            if location(op) == (&Key::Fx, Some(MFX)) {
                return Err("MFX".into());
            }
            run(root, &before.device, op)
        };
        assert!(matches!(execute(&ops, fail_mfx, |op| before.undo(op)), Err(ApplyError::Write(_))));
        assert_eq!(backup_at(root, Flow::Render, guid).expect("копія").json(), before.json());

        let result =
            execute(&ops, fail_mfx, |op| if location(op) == (&Key::Fx, Some(SFX)) { Err(5) } else { before.undo(op) });
        assert!(matches!(result, Err(ApplyError::Incomplete(_))));
        let after = snapshot_at(root, Flow::Render, guid);
        assert!(!fx::installed(Flow::Render, &after));
        assert_eq!(fx::install(Flow::Render, &after), Err(fx::Refusal::Incomplete));
    }

    #[test]
    fn backup_keeps_every_value_with_its_type() {
        let sandbox = Sandbox::new("backup");
        let guid = "{00000000-0000-0000-0000-0000000000a7}";
        let fx_key = format!(r"{}\FxProperties", device(Flow::Render, guid));
        sandbox.write(&fx_key, SFX, REG_SZ, &sz(NV_SFX));
        sandbox.write(&fx_key, "big", REG_BINARY, &vec![0xab; 70_000]);
        sandbox.write(&fx_key, "flag", REG_DWORD, &7u32.to_le_bytes());

        let backup = backup_at(&sandbox.root, Flow::Render, guid).expect("копія").json();
        assert_eq!(backup["flow"], "Render");
        assert_eq!(backup["guid"], guid);
        let keys = backup["keys"].as_array().expect("ключі");
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0]["path"], format!(r"HKCU\{}", sandbox.at(&fx_key)));
        let values = keys[0]["values"].as_array().expect("значення FxProperties");
        let sfx = values.iter().find(|v| v["name"] == SFX).expect("SFX");
        assert_eq!(sfx["type"], REG_SZ);
        assert_eq!(sfx["text"], NV_SFX);
        let big = values.iter().find(|v| v["name"] == "big").expect("дані");
        assert_eq!(big["hex"], "ab".repeat(70_000));
        let flag = values.iter().find(|v| v["name"] == "flag").expect("flag");
        assert_eq!((flag["type"].clone(), flag["hex"].clone()), (REG_DWORD.into(), "07000000".into()));
        // Запису в `Child APOs` немає — `values: null`.
        assert_eq!(keys[1]["path"], format!(r"HKCU\{}", sandbox.at(&format!(r"{CHILD_ROOT}\{guid}"))));
        assert!(keys[1]["values"].is_null());
    }
}
