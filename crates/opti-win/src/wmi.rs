//! Тонкий шар WMI: один запит — поля, які попросили, без PowerShell і `wmic`.
//! Одна `Session` — один потік (COM ініціалізується для потоку, тип не `Send`).

use std::cell::RefCell;
use std::marker::PhantomData;

use windows::core::{BSTR, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Variant::{
    VariantClear, VARIANT, VT_BOOL, VT_BSTR, VT_EMPTY, VT_I2, VT_I4, VT_I8, VT_NULL, VT_UI1, VT_UI2, VT_UI4,
};
use windows::Win32::System::Wmi::{
    IEnumWbemClassObject, IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_CONNECT_USE_MAX_WAIT,
    WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_S_TIMEDOUT,
};

/// Скільки чекаємо наступний рядок результату, мс. Довше — помилка запиту, а не порожній список.
const NEXT_TIMEOUT_MS: i32 = 10_000;
/// `RPC_E_CHANGED_MODE`: потік уже ініціалізовано як STA; COM придатний, але `CoUninitialize` не наш.
const RPC_E_CHANGED_MODE: i32 = 0x8001_0106_u32 as i32;
/// Помилка тайм-ауту очікування рядка (`WBEM_S_TIMEDOUT` — це успішний код, тож потрібен свій).
const ERR_TIMEOUT: i32 = 0x8004_1032_u32 as i32; // WBEM_E_CALL_CANCELLED

/// Значення поля WMI.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Text(String),
}

/// Рядок результату: пари «поле — значення» у порядку запиту.
#[derive(Debug, Clone, PartialEq)]
pub struct Row(pub Vec<(String, Value)>);

impl Row {
    fn get(&self, field: &str) -> Option<&Value> {
        self.0.iter().find(|(name, _)| name.eq_ignore_ascii_case(field)).map(|(_, v)| v)
    }

    pub fn text(&self, field: &str) -> Option<&str> {
        match self.get(field)? {
            Value::Text(s) => Some(s),
            _ => None,
        }
    }

    /// Число; `uint64` WMI віддає рядком, тож розбираємо і його.
    pub fn int(&self, field: &str) -> Option<i64> {
        match self.get(field)? {
            Value::Int(n) => Some(*n),
            Value::Text(s) => s.trim().parse().ok(),
            _ => None,
        }
    }

    pub fn bool(&self, field: &str) -> Option<bool> {
        match self.get(field)? {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

/// COM цього потоку (MTA): `CoInitializeEx` при створенні, `CoUninitialize` при знищенні.
pub struct Session {
    /// `Option`, щоб звільнити інтерфейс до `CoUninitialize`.
    locator: Option<IWbemLocator>,
    /// Одне з'єднання на простір імен: повторні запити не під'єднуються наново.
    services: RefCell<Vec<(String, IWbemServices)>>,
    /// Чи наш `CoInitializeEx` вдався (тоді `CoUninitialize` потрібен).
    owns_init: bool,
    /// Робить тип не `Send` і не `Sync`.
    _thread: PhantomData<*const ()>,
}

impl Session {
    pub fn start() -> Option<Session> {
        // SAFETY: звичайна ініціалізація COM для поточного потоку.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let owns_init = hr.is_ok();
        if !owns_init && hr.0 != RPC_E_CHANGED_MODE {
            return None;
        }
        // SAFETY: CLSID відомий, COM у потоці ініціалізовано.
        let locator: windows::core::Result<IWbemLocator> =
            unsafe { CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER) };
        match locator {
            Ok(locator) => {
                Some(Session { locator: Some(locator), services: RefCell::default(), owns_init, _thread: PhantomData })
            }
            Err(_) => {
                if owns_init {
                    // SAFETY: парний до успішного `CoInitializeEx` вище.
                    unsafe { CoUninitialize() };
                }
                None
            }
        }
    }

    /// З'єднання з простором імен: збережене або нове. `WBEM_FLAG_CONNECT_USE_MAX_WAIT` — служба,
    /// що не відповідає, дає помилку за ~2 хв, а не висить без кінця.
    fn services(&self, namespace: &str) -> Result<IWbemServices, i32> {
        if let Some((_, services)) =
            self.services.borrow().iter().find(|(name, _)| name.eq_ignore_ascii_case(namespace))
        {
            return Ok(services.clone());
        }
        let locator = self.locator.as_ref().ok_or(ERR_TIMEOUT)?;
        // SAFETY: звичайні методи COM на живому локаторі цієї сесії.
        let services: IWbemServices = unsafe {
            let flags = WBEM_FLAG_CONNECT_USE_MAX_WAIT.0;
            let services = locator
                .ConnectServer(
                    &BSTR::from(namespace),
                    &BSTR::new(),
                    &BSTR::new(),
                    &BSTR::new(),
                    flags,
                    &BSTR::new(),
                    None,
                )
                .map_err(|e| e.code().0)?;
            CoSetProxyBlanket(
                &services,
                10, // RPC_C_AUTHN_WINNT
                0,  // RPC_C_AUTHZ_NONE
                PCWSTR::null(),
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )
            .map_err(|e| e.code().0)?;
            services
        };
        self.services.borrow_mut().push((namespace.to_string(), services.clone()));
        Ok(services)
    }

    /// Скільки з'єднань тримає сесія.
    #[cfg(test)]
    fn connections(&self) -> usize {
        self.services.borrow().len()
    }

    /// `namespace` — напр. `root\SecurityCenter2`; `fields` — поля, які взяти з кожного рядка.
    pub fn query(&self, namespace: &str, wql: &str, fields: &[&str]) -> Result<Vec<Row>, i32> {
        let services = self.services(namespace)?;
        // SAFETY: усі виклики — звичайні методи COM на живих інтерфейсах цієї сесії.
        unsafe {
            let rows: IEnumWbemClassObject = services
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from(wql),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .map_err(|e| e.code().0)?;
            let mut result = Vec::new();
            loop {
                let mut object = [None::<IWbemClassObject>];
                let mut returned = 0u32;
                let hr = rows.Next(NEXT_TIMEOUT_MS, &mut object, &mut returned);
                if hr.0 == WBEM_S_TIMEDOUT.0 {
                    return Err(ERR_TIMEOUT);
                }
                if hr.is_err() {
                    return Err(hr.0);
                }
                let Some(object) = object[0].take() else { break };
                if returned == 0 {
                    break;
                }
                result.push(read_row(&object, fields));
            }
            Ok(result)
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.services.get_mut().clear();
        self.locator = None;
        if self.owns_init {
            // SAFETY: парний до успішного `CoInitializeEx` у `start`, на тому ж потоці.
            unsafe { CoUninitialize() };
        }
    }
}

/// Бере з об'єкта названі поля; недоступне поле — `Null`.
///
/// # Safety
/// `object` має бути живим інтерфейсом WMI.
unsafe fn read_row(object: &IWbemClassObject, fields: &[&str]) -> Row {
    let mut row = Vec::with_capacity(fields.len());
    for field in fields {
        let name: Vec<u16> = field.encode_utf16().chain(std::iter::once(0)).collect();
        let mut variant = VARIANT::default();
        // SAFETY: `name` — рядок із нулем у кінці, `variant` — порожній, нульовий.
        let got = unsafe { object.Get(PCWSTR(name.as_ptr()), 0, &mut variant, None, None) };
        let value = if got.is_ok() { variant_value(&variant) } else { Value::Null };
        // SAFETY: звільняємо те, що заповнив `Get`.
        unsafe { VariantClear(&mut variant).ok() };
        row.push(((*field).to_string(), value));
    }
    Row(row)
}

fn variant_value(variant: &VARIANT) -> Value {
    // SAFETY: тег `vt` визначає, яке поле об'єднання дійсне; читаємо лише його.
    unsafe {
        let v = &variant.Anonymous.Anonymous;
        match v.vt {
            VT_BSTR => Value::Text(v.Anonymous.bstrVal.to_string()),
            VT_I4 => Value::Int(i64::from(v.Anonymous.lVal)),
            VT_UI4 => Value::Int(i64::from(v.Anonymous.ulVal)),
            VT_I2 => Value::Int(i64::from(v.Anonymous.iVal)),
            VT_UI2 => Value::Int(i64::from(v.Anonymous.uiVal)),
            VT_UI1 => Value::Int(i64::from(v.Anonymous.bVal)),
            VT_I8 => Value::Int(v.Anonymous.llVal),
            VT_BOOL => Value::Bool(v.Anonymous.boolVal.as_bool()),
            VT_NULL | VT_EMPTY => Value::Null,
            _ => Value::Null, // масиви й решта нам не потрібні
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_operating_system() {
        let session = Session::start().expect("COM");
        let rows = session
            .query(
                r"root\cimv2",
                "SELECT Caption, TotalVisibleMemorySize FROM Win32_OperatingSystem",
                &["Caption", "TotalVisibleMemorySize"],
            )
            .expect("query");
        assert_eq!(rows.len(), 1);
        assert!(rows[0].text("Caption").is_some_and(|c| c.contains("Windows")));
        assert!(rows[0].int("TotalVisibleMemorySize").is_some_and(|kb| kb > 0));
        // uint64 → рядок
    }

    #[test]
    fn one_connection_per_namespace() {
        let session = Session::start().expect("COM");
        for _ in 0..3 {
            session.query(r"root\cimv2", "SELECT Caption FROM Win32_OperatingSystem", &["Caption"]).expect("query");
        }
        assert_eq!(session.connections(), 1);
    }

    #[test]
    fn unknown_namespace_is_an_error() {
        let session = Session::start().expect("COM");
        assert!(session.query(r"root\NoSuchNamespace", "SELECT * FROM X", &[]).is_err());
    }

    #[test]
    fn row_int_parses_text() {
        let row = Row(vec![("Size".into(), Value::Text("42".into()))]);
        assert_eq!(row.int("Size"), Some(42));
    }
}
