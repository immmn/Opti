//! Проби редактора: чернетку пише в конфіг фоновий потік, тож вікно не чекає, поки Equalizer APO
//! відпустить файл. Чекає лише остання чернетка: проміжні, яких не встигли записати, не потрібні.
//!
//! Будь-яка інша зміна звуку (збереження, скасування, клавіші, сцени) спершу бере чергу через
//! [`Previews::stop`], тож старша за неї проба вже не звучить.

use std::sync::{Condvar, Mutex, MutexGuard};

pub struct Previews<T> {
    state: Mutex<State<T>>,
    changed: Condvar,
}

struct State<T> {
    /// Остання чернетка, яку ще не почали писати.
    pending: Option<T>,
    /// Конфіг зараз пишуть: потік проб або дія, що тримає [`Turn`].
    writing: bool,
    /// Дії, що чекають кінця запису: вони йдуть перед новішими пробами.
    actions: usize,
    /// Потік проб працює. Без проб його немає: у треї він лише займав би пам'ять.
    running: bool,
}

/// Черга писати конфіг; поки вона є, жодна проба не пишеться.
#[must_use]
pub struct Turn<'a, T>(&'a Previews<T>);

impl<T> Drop for Turn<'_, T> {
    fn drop(&mut self) {
        self.0.lock().writing = false;
        self.0.changed.notify_all();
    }
}

impl<T> Previews<T> {
    pub fn new() -> Self {
        let state = State { pending: None, writing: false, actions: 0, running: false };
        Previews { state: Mutex::new(state), changed: Condvar::new() }
    }

    fn lock(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State<T>>) -> MutexGuard<'a, State<T>> {
        self.changed.wait(state).unwrap_or_else(|e| e.into_inner())
    }

    /// Ставить чернетку замість тієї, що ще чекає. `true` — потоку проб немає, запустіть [`Self::work`].
    #[must_use]
    pub fn submit(&self, draft: T) -> bool {
        let mut state = self.lock();
        state.pending = Some(draft);
        !std::mem::replace(&mut state.running, true)
    }

    /// Потік проб: пише чернетки, доки вони є. `write` викликається без замка черги.
    pub fn work(&self, write: impl Fn(&T)) {
        loop {
            let mut state = self.lock();
            while state.writing || state.actions > 0 {
                state = self.wait(state);
            }
            let Some(draft) = state.pending.take() else {
                state.running = false;
                return;
            };
            state.writing = true;
            drop(state);
            let _turn = Turn(self);
            write(&draft);
        }
    }

    /// Відкидає чернетку, що чекає, і дочікується тієї, яку вже пишуть. Чернетка, подана, поки
    /// [`Turn`] живий, новіша за цю дію — її запишуть після неї.
    pub fn stop(&self) -> Turn<'_, T> {
        let mut state = self.lock();
        state.pending = None;
        state.actions += 1;
        while state.writing {
            state = self.wait(state);
        }
        state.actions -= 1;
        state.writing = true;
        Turn(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tweakstate::tests::TempDir;
    use opti_core::audio::{Engine, Library};
    use std::sync::mpsc::{channel, Receiver, Sender};

    /// Потік проб, запис якого тримає тест: `started` каже, що саме пишеться, `finish` відпускає.
    struct Slow {
        started: Receiver<i32>,
        finish: Sender<()>,
    }

    /// Запускає проби, що «пишуть» у `log`, і тіло тесту поруч.
    fn with_slow_writes(body: impl FnOnce(&Previews<i32>, &Mutex<Vec<i32>>, &Slow)) -> Vec<i32> {
        let (previews, log) = (Previews::new(), Mutex::new(Vec::new()));
        let (started_tx, started) = channel();
        let (finish, finish_rx) = channel::<()>();
        std::thread::scope(|scope| {
            assert!(previews.submit(1), "потоку ще немає");
            let (previews, log) = (&previews, &log);
            scope.spawn(move || {
                previews.work(|draft| {
                    started_tx.send(*draft).expect("тест слухає");
                    finish_rx.recv().expect("тест відпускає");
                    log.lock().expect("журнал").push(*draft);
                })
            });
            body(previews, log, &Slow { started, finish });
        });
        let written = log.into_inner().expect("журнал");
        assert!(previews.submit(0), "без проб потік закінчується");
        written
    }

    /// Чекає, доки дія стане в чергу за записом, що триває.
    fn until_an_action_waits(previews: &Previews<i32>) {
        while previews.lock().actions == 0 {
            std::thread::yield_now();
        }
    }

    #[test]
    fn only_the_latest_waiting_draft_is_written() {
        let written = with_slow_writes(|previews, _, slow| {
            assert_eq!(slow.started.recv(), Ok(1));
            for draft in 2..=9 {
                assert!(!previews.submit(draft), "потік уже є");
            }
            slow.finish.send(()).expect("запис 1");
            assert_eq!(slow.started.recv(), Ok(9));
            slow.finish.send(()).expect("запис 9");
        });
        assert_eq!(written, [1, 9]);
    }

    #[test]
    fn an_action_drops_the_waiting_draft_and_waits_for_the_one_being_written() {
        let written = with_slow_writes(|previews, log, slow| {
            assert_eq!(slow.started.recv(), Ok(1));
            assert!(!previews.submit(2));
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    let _turn = previews.stop();
                    log.lock().expect("журнал").push(100);
                });
                until_an_action_waits(previews);
                assert!(log.lock().expect("журнал").is_empty(), "дія чекає на запис");
                slow.finish.send(()).expect("запис 1");
            });
        });
        assert_eq!(written, [1, 100]);
    }

    #[test]
    fn a_draft_newer_than_the_action_is_written_after_it() {
        let written = with_slow_writes(|previews, log, slow| {
            assert_eq!(slow.started.recv(), Ok(1));
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    let _turn = previews.stop();
                    log.lock().expect("журнал").push(100);
                });
                until_an_action_waits(previews);
                assert!(!previews.submit(2));
                slow.finish.send(()).expect("запис 1");
                assert_eq!(slow.started.recv(), Ok(2));
                slow.finish.send(()).expect("запис 2");
            });
        });
        assert_eq!(written, [1, 100, 2]);
    }

    #[test]
    fn no_draft_is_written_while_an_action_holds_the_turn() {
        let previews = Previews::new();
        let turn = previews.stop();
        assert!(previews.submit(1));
        let written = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            scope.spawn(|| previews.work(|draft| written.lock().expect("журнал").push(*draft)));
            written.lock().expect("журнал").push(100);
            drop(turn);
        });
        assert_eq!(written.into_inner().expect("журнал"), [100, 1]);
    }

    /// Як «Скасувати» посеред проби: відновлений пресет лишається, пізня проба його не затирає.
    #[test]
    fn the_restored_preset_stays_in_the_config() {
        let temp = TempDir::new("preview-cancel");
        let (engine, library) = (Engine::new(&temp.0), Library::builtin());
        let apply = |id: &str| engine.apply(library.get(id).expect("вбудований")).expect("запис");
        apply("voice");
        let (previews, started) = (Previews::new(), channel());
        assert!(previews.submit("bass"));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                previews.work(|id| {
                    started.0.send(()).expect("тест слухає");
                    apply(id);
                })
            });
            started.1.recv().expect("проба почалась");
            assert!(!previews.submit("warm"));
            let _turn = previews.stop();
            assert_eq!(engine.current().as_deref(), Some("bass"));
            apply("voice");
        });
        assert_eq!(engine.current().as_deref(), Some("voice"));
    }
}
