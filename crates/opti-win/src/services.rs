//! Служби Windows: перезапуск через диспетчер служб (SCM).

use crate::wide;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    GetLastError, ERROR_MORE_DATA, ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_CANNOT_ACCEPT_CTRL,
    ERROR_SERVICE_NOT_ACTIVE, ERROR_TIMEOUT,
};
use windows_sys::Win32::System::Services::{
    ChangeServiceConfigW, CloseServiceHandle, ControlService, EnumDependentServicesW, OpenSCManagerW, OpenServiceW,
    QueryServiceStatus, StartServiceW, ENUM_SERVICE_STATUSW, SC_HANDLE, SC_MANAGER_CONNECT, SERVICE_ACTIVE,
    SERVICE_CHANGE_CONFIG, SERVICE_CONTROL_STOP, SERVICE_ENUMERATE_DEPENDENTS, SERVICE_NO_CHANGE, SERVICE_QUERY_STATUS,
    SERVICE_RUNNING, SERVICE_START, SERVICE_START_PENDING, SERVICE_STATUS, SERVICE_STOP, SERVICE_STOPPED,
    SERVICE_STOP_PENDING,
};

/// Sets how a service or driver starts (0 boot … 4 disabled) through the service manager, so it
/// and the registry agree at once. `Err` — a Windows error code (5 — no rights).
pub fn set_start(name: &str, start: u32) -> Result<(), u32> {
    let service = Handle::scm()?.service(name, SERVICE_CHANGE_CONFIG)?;
    // SAFETY: the handle is open with the right to change the configuration; null — "no change".
    let ok = unsafe {
        ChangeServiceConfigW(
            service.0,
            SERVICE_NO_CHANGE,
            start,
            SERVICE_NO_CHANGE,
            null(),
            null(),
            null_mut(),
            null(),
            null(),
            null(),
            null(),
        )
    };
    if ok == 0 {
        Err(last_error())
    } else {
        Ok(())
    }
}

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
    let mut dependents = Vec::new();
    let stop = stop_all(&scm, &service, access, deadline, &mut dependents);
    // Запускаємо й після невдалої зупинки: служби не мають лишитися вимкненими. Служба, що
    // не встигла зупинитись, отримує ще стільки ж часу (див. [`Handle::start`]).
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.into());
    let start = service.start(deadline);
    let started = dependents.iter().rev().map(|handle| handle.start(deadline)).fold(Ok(()), Result::and);
    stop.and(start).and(started)
}

/// Зупиняє запущені залежні служби, потім саму службу. Кожна залежна потрапляє в `dependents`
/// ще до зупинки: навіть якщо дочекатися не вдалося, її треба буде запустити знову
/// (запуск служби, що працює, нічого не робить).
fn stop_all(
    scm: &Handle,
    service: &Handle,
    access: u32,
    deadline: Instant,
    dependents: &mut Vec<Handle>,
) -> Result<(), u32> {
    for name in service.active_dependents()? {
        dependents.push(scm.service(&name, access)?);
        if let Some(dependent) = dependents.last() {
            dependent.stop(deadline)?;
        }
    }
    service.stop(deadline)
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
        loop {
            // SAFETY: дескриптор відкрито з правом SERVICE_STOP; статус — локальна змінна.
            if unsafe { ControlService(self.0, SERVICE_CONTROL_STOP, &mut status) } != 0 {
                break;
            }
            match last_error() {
                ERROR_SERVICE_NOT_ACTIVE => return Ok(()),
                // Команд не приймає служба, що саме запускається або зупиняється. Запуск
                // дочікуємо й просимо зупинитись знову; зупинку просто дочікуємо нижче.
                ERROR_SERVICE_CANNOT_ACCEPT_CTRL => match self.settle(SERVICE_START_PENDING, deadline)? {
                    SERVICE_STOP_PENDING | SERVICE_STOPPED => break,
                    _ if Instant::now() >= deadline => return Err(ERROR_TIMEOUT),
                    _ => std::thread::sleep(POLL),
                },
                error => return Err(error),
            }
        }
        loop {
            match self.settle(SERVICE_STOP_PENDING, deadline)? {
                SERVICE_STOPPED => return Ok(()),
                // Інший стан одразу після команди «зупинитись» — ще не встиг змінитися.
                _ if Instant::now() >= deadline => return Err(ERROR_TIMEOUT),
                _ => std::thread::sleep(POLL),
            }
        }
    }

    /// Запускає службу. Службу, що ще зупиняється, спершу дочікує (до `deadline`): інакше
    /// Windows відповіла б «уже працює», а служба за мить зупинилася б і лишилася вимкненою.
    fn start(&self, deadline: Instant) -> Result<(), u32> {
        self.settle(SERVICE_STOP_PENDING, deadline)?;
        // SAFETY: дескриптор відкрито з правом SERVICE_START; аргументів немає.
        if unsafe { StartServiceW(self.0, 0, null()) } == 0 {
            let error = last_error();
            if error != ERROR_SERVICE_ALREADY_RUNNING {
                return Err(error);
            }
        }
        confirm_start(self.settle(SERVICE_START_PENDING, deadline))
    }

    /// Чекає, поки служба вийде зі стану `pending` (до `deadline`), і повертає новий стан.
    fn settle(&self, pending: u32, deadline: Instant) -> Result<u32, u32> {
        wait_pending(pending, deadline, || {
            let mut status = SERVICE_STATUS::default();
            // SAFETY: дескриптор відкрито з правом SERVICE_QUERY_STATUS; статус — локальна змінна.
            if unsafe { QueryServiceStatus(self.0, &mut status) } == 0 {
                return Err(last_error());
            }
            Ok(status.dwCurrentState)
        })
    }
}

fn wait_pending(pending: u32, deadline: Instant, mut query: impl FnMut() -> Result<u32, u32>) -> Result<u32, u32> {
    loop {
        let state = query()?;
        if state != pending {
            return Ok(state);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ERROR_TIMEOUT);
        }
        std::thread::sleep(POLL.min(left));
    }
}

fn confirm_start(settled: Result<u32, u32>) -> Result<(), u32> {
    match settled? {
        SERVICE_RUNNING => Ok(()),
        _ => Err(ERROR_SERVICE_NOT_ACTIVE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_requires_running_after_the_pending_state() {
        for (state, expected) in [(SERVICE_RUNNING, Ok(())), (SERVICE_STOPPED, Err(ERROR_SERVICE_NOT_ACTIVE))] {
            let mut states = [SERVICE_START_PENDING, state].into_iter();
            let settled = wait_pending(SERVICE_START_PENDING, Instant::now() + Duration::from_secs(1), || {
                Ok(states.next().expect("стан"))
            });
            assert_eq!(confirm_start(settled), expected);
        }
        let stuck = wait_pending(SERVICE_START_PENDING, Instant::now(), || Ok(SERVICE_START_PENDING));
        assert_eq!(confirm_start(stuck), Err(ERROR_TIMEOUT));
    }

    #[test]
    fn missing_service_is_an_error_not_a_hang() {
        // Справжню службу тести не зупиняють; неіснуюча — безпечна перевірка шляху помилки.
        assert_eq!(restart("OptiNoSuchService", 100), Err(1060)); // ERROR_SERVICE_DOES_NOT_EXIST
    }
}
