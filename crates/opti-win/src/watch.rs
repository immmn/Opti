//! Стеження без опитування: подія Windows «змінилося активне вікно» й очікування
//! завершення процесів на їхніх дескрипторах. Потік спить, поки нічого не відбувається.

use crate::procs::{self, Foreground, Handle};
use std::cell::RefCell;
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HANDLE, HWND, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{
    GetCurrentThreadId, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MsgWaitForMultipleObjectsEx, PeekMessageW, PostThreadMessageW, TranslateMessage,
    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WM_QUIT,
};

const WM_WATCH: u32 = WM_APP + 1;
/// MsgWaitForMultipleObjects чекає щонайбільше на 63 дескриптори (64 мінус черга повідомлень).
const MAX_WAITS: usize = 63;
/// Процеси, на які не можна чекати (гра з правами адміністратора й захистом), —
/// перевіряємо за таймером навіть під час потоку подій.
const FALLBACK: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Foreground(Foreground),
    Exited { pid: u32, created: u64 },
}

type Callback = Box<dyn Fn(Event) + Send>;

thread_local! {
    static CALLBACK: RefCell<Option<Callback>> = const { RefCell::new(None) };
}

fn emit(event: Event) {
    CALLBACK.with(|c| {
        if let Some(cb) = c.borrow().as_ref() {
            cb(event);
        }
    });
}

unsafe extern "system" fn on_win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if id_object != 0 {
        return; // подія не про саме вікно
    }
    // Згорнуте вікно фокус уже могло отримати, поки було згорнутим (його тоді пропустили):
    // після розгортання питаємо систему, хто попереду.
    let hwnd = if event == EVENT_SYSTEM_MINIMIZEEND { None } else { Some(hwnd) };
    if let Some(fg) = procs::foreground(hwnd) {
        emit(Event::Foreground(fg));
    }
}

/// Хук однієї події WinEvent для цього потоку; нульовий — не вдалося.
fn hook(event: u32) -> HWINEVENTHOOK {
    // SAFETY: функція зворотного виклику — 'static; хук знімається перед виходом з потоку.
    unsafe {
        SetWinEventHook(
            event,
            event,
            null_mut(),
            Some(on_win_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    }
}

pub struct Watcher {
    thread_id: u32,
    queue: Arc<Mutex<Vec<(u32, u64)>>>,
    join: Option<JoinHandle<()>>,
}

impl Watcher {
    /// Запускає потік стеження. Одразу повідомляє, хто зараз на передньому плані.
    pub fn spawn(on_event: impl Fn(Event) + Send + 'static) -> Option<Watcher> {
        let queue: Arc<Mutex<Vec<(u32, u64)>>> = Arc::default();
        let (tx, rx) = mpsc::channel();
        let thread_queue = queue.clone();
        let join = std::thread::Builder::new()
            .name("opti-watch".into())
            .spawn(move || {
                // SAFETY: id поточного потоку; черга повідомлень створюється першим PeekMessageW.
                let id = unsafe {
                    let mut msg: MSG = zeroed();
                    PeekMessageW(&mut msg, null_mut(), 0, 0, 0);
                    GetCurrentThreadId()
                };
                CALLBACK.with(|c| *c.borrow_mut() = Some(Box::new(on_event)));
                let front = hook(EVENT_SYSTEM_FOREGROUND);
                let _ = tx.send((id, !front.is_null()));
                if front.is_null() {
                    return;
                }
                // Без нього гра, розгорнута з панелі завдань, могла б лишитися непоміченою.
                let restored = hook(EVENT_SYSTEM_MINIMIZEEND);
                if let Some(fg) = procs::foreground(None) {
                    emit(Event::Foreground(fg));
                }
                run(&thread_queue);
                // SAFETY: хуки встановлено цим потоком.
                unsafe {
                    UnhookWinEvent(front);
                    if !restored.is_null() {
                        UnhookWinEvent(restored);
                    }
                }
            })
            .ok()?;
        let (thread_id, ok) = rx.recv().ok()?;
        ok.then(|| Watcher { thread_id, queue, join: Some(join) })
    }

    /// Повідомити, коли процес завершиться.
    pub fn watch_exit(&self, pid: u32, created: u64) {
        self.queue.lock().unwrap_or_else(|e| e.into_inner()).push((pid, created));
        // SAFETY: потік стеження живий, поки живий Watcher.
        unsafe { PostThreadMessageW(self.thread_id, WM_WATCH, 0, 0) };
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // SAFETY: просимо потік завершитися й чекаємо на нього.
        unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Цикл потоку: повідомлення (події вікон, нові процеси для стеження) і завершення процесів.
fn run(queue: &Mutex<Vec<(u32, u64)>>) {
    // Процеси, на дескрипторах яких чекаємо, і ті, на які чекати не вийшло.
    let mut waits: Vec<(Handle, u32, u64)> = Vec::new();
    let mut polled: Vec<(u32, u64)> = Vec::new();
    let mut next_poll = None;
    loop {
        let handles: Vec<HANDLE> = waits.iter().map(|(h, _, _)| h.0).collect();
        let timeout = next_poll
            .map_or(u32::MAX, |at: Instant| at.saturating_duration_since(Instant::now()).as_millis() as u32 + 1);
        // MWMO_INPUTAVAILABLE: повідомлення, які лишила в черзі перевірка за таймером, теж будять.
        // SAFETY: масив дескрипторів живе до кінця виклику, усі дескриптори відкриті.
        let r = unsafe {
            MsgWaitForMultipleObjectsEx(
                handles.len() as u32,
                if handles.is_empty() { null() } else { handles.as_ptr() },
                timeout,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
        };
        let n = handles.len() as u32;
        // WAIT_OBJECT_0 + i — завершився i-й процес; WAIT_OBJECT_0 + n — прийшли повідомлення.
        let index = r.wrapping_sub(WAIT_OBJECT_0);
        if index < n {
            let (_, pid, created) = waits.remove(index as usize);
            emit(Event::Exited { pid, created });
        } else if index == n {
            // SAFETY: звичайна вибірка повідомлень цього потоку.
            unsafe {
                let mut msg: MSG = zeroed();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_QUIT {
                        return;
                    }
                    if msg.message != WM_WATCH {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg); // події WinEvent приходять саме так
                    }
                    if next_poll.is_some_and(|at| Instant::now() >= at) {
                        break;
                    }
                }
            }
            let new: Vec<(u32, u64)> = std::mem::take(&mut *queue.lock().unwrap_or_else(|e| e.into_inner()));
            for (pid, created) in new {
                let known =
                    waits.iter().any(|(_, p, c)| (*p, *c) == (pid, created)) || polled.contains(&(pid, created));
                if known {
                    continue;
                }
                // Між двома відкриттями PID міг би перейти до іншого процесу.
                let handle = procs::open(pid, PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION);
                match handle.and_then(|h| Some((procs::created_of(&h)?, h))) {
                    Some((time, _)) if time != created => emit(Event::Exited { pid, created }),
                    Some((_, h)) if waits.len() < MAX_WAITS => waits.push((h, pid, created)),
                    _ => {
                        polled.push((pid, created));
                        next_poll.get_or_insert_with(|| Instant::now() + FALLBACK);
                    }
                }
            }
        } else if r != WAIT_TIMEOUT {
            return; // помилка очікування — краще зупинитися, ніж крутитися вхолосту
        }
        if next_poll.is_some_and(|at| Instant::now() >= at) {
            polled.retain(|&(pid, created)| {
                let alive = procs::created(pid) == Some(created);
                if !alive {
                    emit(Event::Exited { pid, created });
                }
                alive
            });
            next_poll = (!polled.is_empty()).then(|| Instant::now() + FALLBACK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reused_pid_reports_exit_immediately() {
        let (tx, rx) = mpsc::channel();
        let watcher = Watcher::spawn(move |e| {
            if let Event::Exited { pid, created } = e {
                let _ = tx.send((pid, created));
            }
        })
        .expect("стеження");
        let pid = std::process::id();
        let old = procs::created(pid).expect("час") - 1;
        watcher.watch_exit(pid, old);
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)), Ok((pid, old)));
    }

    #[test]
    fn incoming_events_do_not_postpone_fallback_polling() {
        let (tx, rx) = mpsc::channel();
        let watcher = Watcher::spawn(move |e| {
            if let Event::Exited { pid, .. } = e {
                let _ = tx.send(pid);
            }
        })
        .expect("стеження");
        // PID 0 не можна відкрити, тож його перевіряє резервне опитування.
        for _ in 0..7 {
            watcher.watch_exit(0, 1);
            if let Ok(pid) = rx.recv_timeout(Duration::from_secs(1)) {
                assert_eq!(pid, 0);
                return;
            }
        }
        panic!("пропущено опитування");
    }

    #[test]
    fn process_exit_is_reported_without_polling() {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let watcher = Watcher::spawn(move |e| {
            if let Event::Exited { pid, .. } = e {
                let _ = tx.lock().expect("канал").send(pid);
            }
        })
        .expect("потік стеження");
        let mut child =
            std::process::Command::new("cmd").args(["/c", "ping -n 2 127.0.0.1 >nul"]).spawn().expect("cmd");
        let pid = child.id();
        let created = procs::created(pid).expect("час створення");
        watcher.watch_exit(pid, created);
        let got = rx.recv_timeout(Duration::from_secs(10)).expect("подія завершення");
        assert_eq!(got, pid);
        let _ = child.wait();
    }
}
