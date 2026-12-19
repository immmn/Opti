//! Розпізнавання ігор і журнал зіграного.
//!
//! Гра — це програма з теки відомої бібліотеки (Steam, Epic, …) або додана вручну.
//! Повноекранна програма поза бібліотеками стає лише «схожою на гру»: користувач
//! підтверджує її одним кліком, а не Opti вгадує за нього.

use crate::fsutil::{read_journal, write_json};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;
use std::sync::Mutex;

/// Частини шляху бібліотек ігор (нижній регістр). Після частини йде тека самої гри.
const LIBRARIES: &[&str] = &[
    "\\steamapps\\common\\",
    "\\epic games\\",
    "\\riot games\\",
    "\\xboxgames\\",
    "\\gog games\\",
    "\\gog galaxy\\games\\",
    "\\ea games\\",
    "\\ubisoft game launcher\\games\\",
    "\\battle.net\\games\\",
    "\\games\\",
];

/// Допоміжні програми поруч з іграми — самі не гра (частина назви файлу).
const NOT_GAME: &[&str] = &[
    "launcher",
    "client",
    "crash",
    "helper",
    "update",
    "setup",
    "install",
    "anticheat",
    "easyanticheat",
    "battleye",
    "redist",
    "dxsetup",
    "uninst",
    "unins000",
    "webhelper",
    "overlay",
    "report",
    "bootstrap",
    "service",
    // працюють постійно, хоч і лежать у бібліотеці Steam
    "wallpaper",
    "lossless",
    "vrserver",
    "vrmonitor",
    "vrcompositor",
    "soundpad",
];

/// Програми, які часто розгортаються на весь екран, але точно не гра.
const NEVER_GAME: &[&str] = &[
    "explorer.exe",
    "applicationframehost.exe",
    "searchhost.exe",
    "startmenuexperiencehost.exe",
    "lockapp.exe",
    "shellexperiencehost.exe",
    "textinputhost.exe",
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "opera.exe",
    "brave.exe",
    "vivaldi.exe",
    "yandex.exe",
    "vlc.exe",
    "mpc-hc64.exe",
    "mpc-hc.exe",
    "mpc-be64.exe",
    "potplayermini64.exe",
    "potplayer.exe",
    "wmplayer.exe",
    "video.ui.exe",
    "mpv.exe",
    "powerpnt.exe",
    "winword.exe",
    "excel.exe",
    "acrobat.exe",
    "acrord32.exe",
    "obs64.exe",
    "discord.exe",
    "telegram.exe",
    "spotify.exe",
    "code.exe",
    "devenv.exe",
    "opti.exe",
    "opti3.exe",
    "mstsc.exe",
    "vmware.exe",
    "virtualboxvm.exe",
    "steam.exe",
    "steamwebhelper.exe",
    "epicgameslauncher.exe",
    "taskmgr.exe",
];

/// Фонові програми, яким на час гри знижуємо пріоритет (не закриваємо!).
pub const BACKGROUND: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "opera.exe",
    "brave.exe",
    "vivaldi.exe",
    "onedrive.exe",
    "googledrivefs.exe",
    "dropbox.exe",
    "steamwebhelper.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "battle.net.exe",
    "eadesktop.exe",
    "ms-teams.exe",
    "teams.exe",
    "searchindexer.exe",
    "msedgewebview2.exe",
];

/// Шлях у вигляді для порівнянь: нижній регістр, зворотні скісні.
pub fn normalize(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

fn file_name(normalized: &str) -> &str {
    normalized.rsplit('\\').next().unwrap_or(normalized)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Game,
    /// На весь екран, але не з бібліотеки — запропонувати користувачу.
    Candidate,
    No,
}

/// Списки користувача: додані вручну ігри й те, що він позначив «не гра».
#[derive(Debug, Clone, Copy)]
pub struct Lists<'a> {
    pub extra: &'a [String],
    pub excluded: &'a [String],
}

pub fn classify(path: &str, fullscreen: bool, lists: Lists) -> Verdict {
    let low = normalize(path);
    let has = |list: &[String]| list.iter().any(|p| normalize(p) == low);
    if has(lists.excluded) {
        return Verdict::No;
    }
    if has(lists.extra) {
        return Verdict::Game;
    }
    let name = file_name(&low);
    if !name.ends_with(".exe") || NEVER_GAME.contains(&name) {
        return Verdict::No;
    }
    // «-Shipping» — випускна збірка гри на Unreal Engine («FortniteClient-Win64-Shipping.exe»):
    // це сама гра, хоч у назві й трапляється «client».
    let helper = !name.contains("-shipping") && NOT_GAME.iter().any(|w| name.contains(w));
    if !helper && LIBRARIES.iter().any(|lib| low.contains(lib)) {
        return Verdict::Game;
    }
    if fullscreen && !helper && !low.contains("\\windows\\") {
        return Verdict::Candidate;
    }
    Verdict::No
}

/// Назва гри для людей: тека гри в бібліотеці («Counter-Strike Global Offensive»),
/// а не назва файлу («cs2»). Поза бібліотекою — `None`: тоді беремо опис файлу.
pub fn library_title(path: &str) -> Option<String> {
    let original = path.replace('/', "\\");
    // `to_lowercase()` змінює довжину («İ» → «i̇»: 2 байти → 3), тож індекс із малого регістру
    // не годиться для зрізу оригіналу. Будуємо малий регістр самі й пам'ятаємо, якому
    // байту оригіналу відповідає кожен його байт.
    let mut low = String::with_capacity(original.len());
    let mut origin = Vec::with_capacity(original.len() + 1);
    for (i, c) in original.char_indices() {
        let before = low.len();
        low.extend(c.to_lowercase());
        origin.resize(origin.len() + low.len() - before, i);
    }
    origin.push(original.len());
    // Найдовший збіг: «\gog galaxy\games\» точніший за «\games\».
    let (start, lib) =
        LIBRARIES.iter().filter_map(|lib| low.find(lib).map(|i| (origin[i], *lib))).max_by_key(|(_, lib)| lib.len())?;
    // Бібліотеки — ASCII, тож довжина збігу в оригіналі така сама.
    let rest = &original[start + lib.len()..];
    let folder = rest.split('\\').next()?;
    // Файл лежить просто в теці бібліотеки — теки гри немає.
    (!folder.is_empty() && rest.contains('\\')).then(|| folder.to_string())
}

/// Назва з імені файлу: «Cyberpunk2077.exe» → «Cyberpunk2077».
pub fn file_title(path: &str) -> String {
    let name = path.replace('/', "\\");
    let name = name.rsplit('\\').next().unwrap_or(&name);
    name.strip_suffix(".exe").or_else(|| name.strip_suffix(".EXE")).unwrap_or(name).to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub path: String,
    pub title: String,
    pub sessions: u32,
    pub seconds: u64,
    /// Час останньої гри (Unix, с).
    pub last: u64,
    /// Ще не підтверджена користувачем «схожа на гру».
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub candidate: bool,
}

/// Журнал ігор (`games.json`): скільки й коли грали, схожі на ігри.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GameLog {
    pub games: Vec<Record>,
}

/// Скільки «схожих на гру» пам'ятати: старіші витісняються.
const MAX_CANDIDATES: usize = 6;

impl GameLog {
    pub fn load(path: &Path) -> io::Result<Self> {
        read_journal(path)
    }

    /// Спостерігач і вікно мають читати вже записані зміни одне одного.
    /// Результат для сповіщення не визначає, чи треба записати оновлений час.
    pub fn update(path: &Path, change: impl FnOnce(&mut Self) -> bool) -> io::Result<bool> {
        static UPDATING: Mutex<()> = Mutex::new(());
        let _guard = UPDATING.lock().unwrap_or_else(|e| e.into_inner());
        let original = Self::load(path)?;
        let mut log = original.clone();
        let notify = change(&mut log);
        if log != original {
            write_json(path, &log)?;
        }
        Ok(notify)
    }

    fn find(&mut self, path: &str) -> Option<&mut Record> {
        let low = normalize(path);
        self.games.iter_mut().find(|r| normalize(&r.path) == low)
    }

    /// Додає зіграну сесію.
    pub fn record(&mut self, path: &str, title: &str, seconds: u64, now: u64) {
        match self.find(path) {
            Some(r) => {
                r.sessions += 1;
                r.seconds += seconds;
                r.last = now;
                r.title = title.to_string();
                r.candidate = false;
            }
            None => self.games.push(Record {
                path: path.to_string(),
                title: title.to_string(),
                sessions: 1,
                seconds,
                last: now,
                candidate: false,
            }),
        }
    }

    /// Запам'ятовує «схожу на гру». Повертає `true`, якщо вона нова.
    pub fn suggest(&mut self, path: &str, title: &str, now: u64) -> bool {
        if let Some(r) = self.find(path) {
            if r.candidate {
                r.last = now;
            }
            return false;
        }
        self.games.push(Record {
            path: path.to_string(),
            title: title.to_string(),
            sessions: 0,
            seconds: 0,
            last: now,
            candidate: true,
        });
        let mut candidates: Vec<(u64, String)> =
            self.games.iter().filter(|r| r.candidate).map(|r| (r.last, normalize(&r.path))).collect();
        if candidates.len() > MAX_CANDIDATES {
            candidates.sort();
            let drop = candidates[0].1.clone();
            self.games.retain(|r| !(r.candidate && normalize(&r.path) == drop));
        }
        true
    }

    /// «Схожа на гру» стала грою, або гру додали вручну (ще не грали).
    pub fn confirm(&mut self, path: &str, title: &str, now: u64) {
        match self.find(path) {
            Some(r) => r.candidate = false,
            None => self.games.push(Record {
                path: path.to_string(),
                title: title.to_string(),
                sessions: 0,
                seconds: 0,
                last: now,
                candidate: false,
            }),
        }
    }

    /// Прибирає запис (користувач сказав «не гра» або «забути»).
    pub fn forget(&mut self, path: &str) {
        let low = normalize(path);
        self.games.retain(|r| normalize(&r.path) != low);
    }

    /// Підтверджені ігри, найсвіжіші першими.
    pub fn recent(&self) -> Vec<&Record> {
        let mut list: Vec<&Record> = self.games.iter().filter(|r| !r.candidate).collect();
        list.sort_by_key(|r| std::cmp::Reverse(r.last));
        list
    }

    pub fn candidates(&self) -> Vec<&Record> {
        let mut list: Vec<&Record> = self.games.iter().filter(|r| r.candidate).collect();
        list.sort_by_key(|r| std::cmp::Reverse(r.last));
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    const NONE: Lists = Lists { extra: &[], excluded: &[] };

    #[test]
    fn library_games_are_recognized() {
        for path in [
            r"D:\SteamLibrary\steamapps\common\Counter-Strike Global Offensive\game\bin\win64\cs2.exe",
            // «client» у назві, але це сама гра (збірка Unreal «-Shipping»)
            r"C:\Program Files\Epic Games\Fortnite\FortniteGame\Binaries\Win64\FortniteClient-Win64-Shipping.exe",
            r"C:\XboxGames\Forza Horizon 5\Content\ForzaHorizon5.exe",
            r"c:/riot games/VALORANT/live/VALORANT.exe",
        ] {
            assert_eq!(classify(path, false, NONE), Verdict::Game, "{path}");
        }
    }

    #[test]
    fn helpers_next_to_games_are_not_games() {
        for path in [
            r"C:\Riot Games\Riot Client\RiotClientServices.exe",
            r"D:\steamapps\common\Game\EasyAntiCheat\EasyAntiCheat_Setup.exe",
            r"D:\steamapps\common\Wallpaper Engine\wallpaper64.exe",
            r"D:\steamapps\common\Game\UnityCrashHandler64.exe",
        ] {
            assert_eq!(classify(path, true, NONE), Verdict::No, "{path}");
        }
    }

    #[test]
    fn fullscreen_unknown_program_is_only_a_candidate() {
        assert_eq!(classify(r"D:\Emulators\RetroArch\retroarch.exe", true, NONE), Verdict::Candidate);
        assert_eq!(classify(r"D:\Emulators\RetroArch\retroarch.exe", false, NONE), Verdict::No);
        // браузер на весь екран (відео) і системні вікна — ні
        assert_eq!(classify(r"C:\Program Files\Google\Chrome\Application\chrome.exe", true, NONE), Verdict::No);
        assert_eq!(classify(r"C:\Windows\System32\LogonUI.exe", true, NONE), Verdict::No);
    }

    #[test]
    fn user_lists_win_over_rules() {
        let extra = vec![r"D:\Emulators\RetroArch\retroarch.exe".to_string()];
        let excluded = vec![r"D:\STEAMAPPS\common\Tool\tool.exe".to_string()];
        let lists = Lists { extra: &extra, excluded: &excluded };
        assert_eq!(classify(r"d:\emulators\retroarch\RetroArch.exe", false, lists), Verdict::Game);
        assert_eq!(classify(r"D:\steamapps\common\Tool\tool.exe", false, lists), Verdict::No);
    }

    #[test]
    fn title_with_dotted_capital_i_does_not_panic() {
        // «İ» у нижньому регістрі довша на байт — зріз оригіналу за чужим індексом ламався.
        assert_eq!(
            library_title(r"D:\İİİ\SteamLibrary\steamapps\common\Моя Гра\bin\game.exe").as_deref(),
            Some("Моя Гра")
        );
    }

    #[test]
    fn titles_come_from_the_game_folder() {
        assert_eq!(
            library_title(r"D:\SteamLibrary\steamapps\common\Counter-Strike Global Offensive\game\bin\win64\cs2.exe")
                .as_deref(),
            Some("Counter-Strike Global Offensive")
        );
        assert_eq!(
            library_title(r"C:\GOG Galaxy\Games\The Witcher 3\bin\x64\witcher3.exe").as_deref(),
            Some("The Witcher 3")
        );
        assert_eq!(library_title(r"D:\Games\game.exe"), None);
        assert_eq!(library_title(r"D:\Tools\tool.exe"), None);
        assert_eq!(file_title(r"D:\Games\Cyberpunk2077.exe"), "Cyberpunk2077");
    }

    #[test]
    fn log_counts_sessions_and_time() {
        let mut log = GameLog::default();
        log.record(r"D:\g\a.exe", "A", 600, 100);
        log.record(r"d:\G\A.EXE", "A", 300, 200);
        log.record(r"D:\g\b.exe", "B", 60, 150);
        let recent = log.recent();
        assert_eq!(recent[0].title, "A");
        assert_eq!((recent[0].sessions, recent[0].seconds, recent[0].last), (2, 900, 200));
        assert_eq!(recent[1].title, "B");
    }

    #[test]
    fn candidates_are_limited_and_confirmed_by_playing() {
        let mut log = GameLog::default();
        for i in 0..8u64 {
            assert!(log.suggest(&format!(r"D:\x\{i}.exe"), "x", i));
        }
        assert!(!log.suggest(r"D:\x\7.exe", "x", 9));
        assert_eq!(log.candidates().len(), MAX_CANDIDATES);
        assert!(log.candidates().iter().all(|r| r.last >= 2), "найстаріші витіснено");
        log.record(r"D:\x\7.exe", "x", 10, 20);
        assert_eq!(log.candidates().len(), MAX_CANDIDATES - 1);
        log.confirm(r"D:\x\6.exe", "x", 21);
        log.confirm(r"D:\new.exe", "N", 22);
        assert_eq!(log.candidates().len(), MAX_CANDIDATES - 2);
        assert_eq!(log.recent().len(), 3);
        log.forget(r"D:\x\6.exe");
        log.forget(r"D:\new.exe");
        assert_eq!(log.recent().len(), 1);
        log.forget(r"D:\x\7.exe");
        assert!(log.recent().is_empty());
    }

    #[test]
    fn repeated_candidate_is_saved_without_a_second_notification() {
        let dir = TempDir::new("opti-games-recent");
        let path = dir.path().join("games.json");
        let suggest =
            |id, now| GameLog::update(&path, |log| log.suggest(&format!("{id}.exe"), "x", now)).expect("запис");
        for id in 1..=6 {
            assert!(suggest(id, id));
        }
        assert!(!suggest(1, 7));
        assert!(suggest(7, 8));
        let mut saved = GameLog::load(&path).expect("журнал");
        assert_eq!(saved.find("1.exe").map(|r| r.last), Some(7));
        assert!(saved.find("2.exe").is_none());
    }

    #[test]
    fn broken_game_log_is_not_replaced() {
        let dir = TempDir::new("opti-games-broken");
        let path = dir.path().join("games.json");
        std::fs::write(&path, "{").expect("запис");
        let result = GameLog::update(&path, |log| log.suggest("a.exe", "A", 1));
        assert_eq!(result.expect_err("зіпсований журнал").kind(), io::ErrorKind::InvalidData);
        assert_eq!(std::fs::read(&path).expect("журнал"), b"{");
    }

    #[cfg(windows)]
    #[test]
    fn locked_game_log_blocks_changes() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = TempDir::new("opti-games-locked");
        let path = dir.path().join("games.json");
        std::fs::write(&path, br#"{"games":[]}"#).expect("запис");
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).expect("замок");
        let result = GameLog::update(&path, |log| {
            drop(lock);
            log.suggest("a.exe", "A", 1)
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).expect("журнал"), br#"{"games":[]}"#);
    }

    #[test]
    fn concurrent_game_updates_keep_both_entries() {
        let dir = TempDir::new("opti-games-concurrent");
        let path = dir.path().join("games.json");
        std::thread::scope(|scope| {
            let (started, ready) = std::sync::mpsc::channel();
            let file = &path;
            scope.spawn(move || {
                GameLog::update(file, |log| {
                    started.send(()).expect("сигнал");
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    log.record("a.exe", "A", 60, 1);
                    true
                })
                .expect("сесія");
            });
            ready.recv().expect("сигнал");
            GameLog::update(&path, |log| {
                log.confirm("b.exe", "B", 2);
                true
            })
            .expect("підтвердження");
        });
        assert_eq!(GameLog::load(&path).expect("журнал").recent().len(), 2);
    }

    #[test]
    fn log_survives_save_and_load() {
        let path = std::env::temp_dir().join(format!("opti-games-{}", std::process::id())).join("games.json");
        let mut log = GameLog::default();
        log.record(r"D:\g\a.exe", "A", 5, 1);
        log.suggest(r"D:\g\c.exe", "C", 2);
        GameLog::update(&path, |saved| {
            *saved = log.clone();
            true
        })
        .expect("запис");
        assert_eq!(GameLog::load(&path).expect("журнал"), log);
        let _ = std::fs::remove_dir_all(path.parent().expect("тека"));
    }
}
