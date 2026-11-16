//! Служби Windows: перезапуск через диспетчер служб (SCM).

use crate::wide;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    GetLastError, ERROR_MORE_DATA, ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_CANNOT_ACCEPT_CTRL,
    ERROR_SERVICE_NOT_ACTIVE, ERROR_TIMEOUT,
};
use windows_sys::Win32::System::Services::{
    CloseServiceHandle, ControlService, EnumDependentServicesW, OpenSCManagerW, OpenServiceW, QueryServiceStatus,
    StartServiceW, ENUM_SERVICE_STATUSW, SC_HANDLE, SC_MANAGER_CONNECT, SERVICE_ACTIVE, SERVICE_CONTROL_STOP,
    SERVICE_ENUMERATE_DEPENDENTS, SERVICE_QUERY_STATUS, SERVICE_START, SERVICE_STATUS, SERVICE_STOP, SERVICE_STOPPED,
};

/// Як часто питати, чи служба вже зупинилась.
const POLL: Duration = Duration::from_millis(100);

/// Перезапускає службу: зупиняє, чекає зупинки не довше `timeout_ms`, запускає знову.
/// `Err` — код помилки Windows (5 — немає прав, 1460 — не зупинилась вчасно).
///
/// Служба, від якої залежать запущені служби, сама не зупиняється
/// (`ERROR_DEPENDENT_SERVICES_RUNNING`; так `Audiosrv` тримає, наприклад, служба драйвера
/// Realtek). Тому залежні зупиняються першими — у порядку, який дає SCM, — а після запуску
/// служби запускаються знову у зворотному порядку, як це робить «Служби» Windows.
pub fn restart(name: &str, timeout_ms: u32) -> Result<(), u32> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.into());
    let access = SERVICE_STOP | SERVICE_START | SERVICE_QUERY_STATUS;
    let scm = Handle::scm()?;
    let service = scm.service(name, access | SERVICE_ENUMERATE_DEPENDENTS)?;
    let mut stopped = Vec::new();
    let stop = (|| {
        for dependent in service.active_dependents()? {
            let handle = scm.service(&dependent, access)?;
            handle.stop(deadline)?;
            stopped.push(handle);
        }
        service.stop(deadline)
    })();
    // Запускаємо й після невдалої зупинки: служби не мають лишитися вимкненими.
    let start = service.start();
    let dependents = stopped.iter().rev().map(Handle::start).fold(Ok(()), Result::and);
    stop.and(start).and(dependents)
}

/// Дескриптор диспетчера служб чи служби; закривається сам.
struct Handle(SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: дескриптор отримано від SCM і закривається рівно раз.
        unsafe {
            CloseServiceHandle(self.0);
        }
    }
}

/// Код останньої помилки Windows.
fn last_error() -> u32 {
    // SAFETY: лише читає код помилки потоку.
    unsafe { GetLastError() }
}

impl Handle {
    fn scm() -> Result<Handle, u32> {
        // SAFETY: нульові вказівники — локальний комп'ютер і стандартна база служб.
        let handle = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT) };
        if handle.is_null() {
            Err(last_error())
        } else {
            Ok(Handle(handle))
        }
    }

    fn service(&self, name: &str, access: u32) -> Result<Handle, u32> {
        let name = wide(name);
        // SAFETY: дескриптор SCM відкритий, рядок живий.
        let handle = unsafe { OpenServiceW(self.0, name.as_ptr(), access) };
        if handle.is_null() {
            Err(last_error())
        } else {
            Ok(Handle(handle))
        }
    }

    /// Імена запущених залежних служб у порядку, в якому їх треба зупиняти.
    fn active_dependents(&self) -> Result<Vec<String>, u32> {
        let (mut needed, mut count) = (0u32, 0u32);
        // SAFETY: порожній буфер дозволено — так дізнаємось потрібний розмір.
        let none = unsafe { EnumDependentServicesW(self.0, SERVICE_ACTIVE, null_mut(), 0, &mut needed, &mut count) };
        if none != 0 {
            return Ok(Vec::new());
        }
        let error = last_error();
        if error != ERROR_MORE_DATA {
            return Err(error);
        }
        let size = size_of::<ENUM_SERVICE_STATUSW>();
        // Буфер із записів, а не з байтів: так він вирівняний; рядки SCM кладе в його кінець.
        let mut buffer = vec![ENUM_SERVICE_STATUSW::default(); (needed as usize).div_ceil(size)];
        // SAFETY: буфер живий, розмір у байтах передано точно.
        let ok = unsafe {
            EnumDependentServicesW(
                self.0,
                SERVICE_ACTIVE,
                buffer.as_mut_ptr(),
                (buffer.len() * size) as u32,
                &mut needed,
                &mut count,
            )
        };
        if ok == 0 {
            return Err(last_error());
        }
        let names = buffer[..count as usize]
            .iter()
            .map(|entry| {
                // SAFETY: SCM записав рядок із нулем у межах цього ж буфера.
                unsafe {
                    let len = (0..).take_while(|&i| *entry.lpServiceName.add(i) != 0).count();
                    String::from_utf16_lossy(std::slice::from_raw_parts(entry.lpServiceName, len))
                }
            })
            .collect();
        Ok(names)
    }

    /// Зупиняє службу й чекає, поки вона зупиниться (до `deadline`).
    fn stop(&self, deadline: Instant) -> Result<(), u32> {
        let mut status = SERVICE_STATUS::default();
        // SAFETY: дескриптор відкрито з правом SERVICE_STOP; статус — локальна змінна.
        if unsafe { ControlService(self.0, SERVICE_CONTROL_STOP, &mut status) } == 0 {
            match last_error() {
                ERROR_SERVICE_NOT_ACTIVE => return Ok(()),
                // Уже зупиняється — просто чекаємо.
                ERROR_SERVICE_CANNOT_ACCEPT_CTRL => {}
                error => return Err(error),
            }
        }
        loop {
            // SAFETY: дескриптор відкрито з правом SERVICE_QUERY_STATUS.
            if unsafe { QueryServiceStatus(self.0, &mut status) } == 0 {
                return Err(last_error());
            }
            if status.dwCurrentState == SERVICE_STOPPED {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(ERROR_TIMEOUT);
            }
            std::thread::sleep(POLL);
        }
    }

    fn start(&self) -> Result<(), u32> {
        // SAFETY: дескриптор відкрито з правом SERVICE_START; аргументів немає.
        if unsafe { StartServiceW(self.0, 0, null()) } != 0 {
            return Ok(());
        }
        match last_error() {
            ERROR_SERVICE_ALREADY_RUNNING => Ok(()),
            error => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_service_is_an_error_not_a_hang() {
        // Справжню службу тести не зупиняють; неіснуюча — безпечна перевірка шляху помилки.
        assert_eq!(restart("OptiNoSuchService", 100), Err(1060)); // ERROR_SERVICE_DOES_NOT_EXIST
    }
}
