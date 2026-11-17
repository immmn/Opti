//! Налаштування Discord, через яке пресети мікрофона там не чути.
//!
//! «Bypass System Audio Input Processing» («Голос і відео», розширені налаштування) — Discord відкриває мікрофон «сирим» потоком,
//! у якому Windows не запускає APO, тож і Equalizer APO (див. `docs/sound-per-device-plan.md`, 10.4).
//! Значення лежить у сховищі Discord (`Local Storage\leveldb`, запис `MediaEngineStore`) — JSON
//! з контекстами `default` (голос) і `stream` (трансляція); важить лише `default`. Записи leveldb
//! бувають у журналі `.log` (як є) і в таблицях `.ldb` (блоки стиснуто snappy); діє запис із
//! найбільшим порядковим номером.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Кінець ключа запису: `_https://discord.com\0\x01MediaEngineStore`.
const KEY_END: &[u8] = b"\x00\x01MediaEngineStore";
/// Теки встановлень Discord у `%APPDATA%`.
const INSTALLS: [&str; 3] = ["discord", "discordptb", "discordcanary"];
/// Не частіше: сторінка оновлюється часто, а файли сховища — до кількох мегабайтів.
const RECHECK: Duration = Duration::from_secs(15);

thread_local! {
    static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
}

/// Чи Discord зараз обходить обробку Windows для голосу (хоч в одному встановленні). Немає
/// Discord чи значення не знайдено — `false`: даремно не лякаємо.
pub fn bypasses() -> bool {
    if let Some((at, value)) = CACHE.with(Cell::get) {
        if at.elapsed() < RECHECK {
            return value;
        }
    }
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    let value = appdata.is_some_and(|dir| {
        INSTALLS.iter().any(|name| setting_in(&dir.join(name).join("Local Storage").join("leveldb")) == Some(true))
    });
    CACHE.with(|c| c.set(Some((Instant::now(), value))));
    value
}

/// Значення для голосу в теці leveldb: з найсвіжішого запису `MediaEngineStore`.
fn setting_in(dir: &Path) -> Option<bool> {
    let mut latest: Option<(u64, Vec<u8>)> = None;
    for path in std::fs::read_dir(dir).ok()?.filter_map(|entry| Some(entry.ok()?.path())) {
        // Discord тримає файли відкритими на запис; std відкриває їх зі спільним доступом.
        let found = match path.extension().and_then(|ext| ext.to_str()) {
            Some("log") => std::fs::read(&path).ok().and_then(|data| in_log(&data)),
            Some("ldb") => std::fs::read(&path).ok().and_then(|data| in_table(&data)),
            _ => None,
        };
        if let Some((seq, value)) = found {
            if latest.as_ref().is_none_or(|(best, _)| seq > *best) {
                latest = Some((seq, value));
            }
        }
    }
    voice_bypass(&latest?.1)
}

/// `default.bypassSystemInputProcessing` зі значення запису. Chromium пише перед рядком байт
/// кодування: 0 — UTF-16LE, 1 — Latin-1.
fn voice_bypass(value: &[u8]) -> Option<bool> {
    let text: String = match value.split_first()? {
        (0, rest) => char::decode_utf16(rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])))
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect(),
        (1, rest) => rest.iter().map(|&b| char::from(b)).collect(),
        _ => return None,
    };
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    let state = json.get("_state").unwrap_or(&json);
    state.get("default")?.get("bypassSystemInputProcessing")?.as_bool()
}

fn varint(data: &[u8], pos: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *data.get(*pos)?;
        *pos += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn take<'a>(data: &'a [u8], pos: &mut usize, len: usize) -> Option<&'a [u8]> {
    let slice = data.get(*pos..pos.checked_add(len)?)?;
    *pos += len;
    Some(slice)
}

/// Останній запис `MediaEngineStore` у журналі: (номер, значення). Журнал — блоки по 32 КБ із
/// фрагментів (заголовок: CRC 4, довжина 2, тип 1), фрагменти складаються в пакети записів.
fn in_log(data: &[u8]) -> Option<(u64, Vec<u8>)> {
    const BLOCK: usize = 32 * 1024;
    let (mut pos, mut batch, mut found) = (0, Vec::new(), None);
    while pos + 7 <= data.len() {
        let left = BLOCK - pos % BLOCK;
        if left < 7 {
            pos += left;
            continue;
        }
        let len = usize::from(u16::from_le_bytes([data[pos + 4], data[pos + 5]]));
        let kind = data[pos + 6];
        let Some(fragment) = data.get(pos + 7..pos + 7 + len) else { break };
        pos += 7 + len;
        match kind {
            1 => batch = fragment.to_vec(),
            2 => {
                batch = fragment.to_vec();
                continue;
            }
            3 => {
                batch.extend_from_slice(fragment);
                continue;
            }
            4 => batch.extend_from_slice(fragment),
            _ => continue,
        }
        if let Some(entry) = in_batch(&batch) {
            found = Some(entry);
        }
    }
    found
}

/// Пакет: номер 8, кількість 4, далі записи (тег 1 — ключ і значення, 0 — видалення).
fn in_batch(batch: &[u8]) -> Option<(u64, Vec<u8>)> {
    let seq = u64::from_le_bytes(batch.get(..8)?.try_into().ok()?);
    let mut pos = 12;
    let mut found = None;
    let mut index = 0;
    while pos < batch.len() {
        let tag = batch[pos];
        pos += 1;
        let key_len = usize::try_from(varint(batch, &mut pos)?).ok()?;
        let key = take(batch, &mut pos, key_len)?;
        let value = if tag == 1 {
            let len = usize::try_from(varint(batch, &mut pos)?).ok()?;
            Some(take(batch, &mut pos, len)?)
        } else {
            None
        };
        if key.ends_with(KEY_END) {
            found = value.map(|v| (seq + index, v.to_vec()));
        }
        index += 1;
    }
    found
}

/// Найсвіжіший запис `MediaEngineStore` у таблиці `.ldb`: кінцівка файлу (48 байтів) вказує на
/// блок-покажчик, той — на блоки даних. Внутрішній ключ — ключ і 8 байтів (номер << 8 | тип).
fn in_table(data: &[u8]) -> Option<(u64, Vec<u8>)> {
    let footer = data.get(data.len().checked_sub(48)?..)?;
    let mut pos = 0;
    varint(footer, &mut pos)?;
    varint(footer, &mut pos)?;
    let index = block(data, varint(footer, &mut pos)?, varint(footer, &mut pos)?)?;
    let mut found: Option<(u64, Vec<u8>)> = None;
    for (_, handle) in entries(&index)? {
        let mut pos = 0;
        let contents = block(data, varint(&handle, &mut pos)?, varint(&handle, &mut pos)?)?;
        for (key, value) in entries(&contents)? {
            let Some((user, tail)) = key.split_at_checked(key.len().checked_sub(8)?) else { continue };
            let tag = u64::from_le_bytes(tail.try_into().ok()?);
            if tag & 0xff == 1 && user.ends_with(KEY_END) && found.as_ref().is_none_or(|(seq, _)| tag >> 8 > *seq) {
                found = Some((tag >> 8, value));
            }
        }
    }
    found
}

/// Вміст блоку таблиці; після блоку — байт стиснення (0 — немає, 1 — snappy) і CRC.
fn block(data: &[u8], offset: u64, size: u64) -> Option<Vec<u8>> {
    let mut pos = usize::try_from(offset).ok()?;
    let raw = take(data, &mut pos, usize::try_from(size).ok()?)?;
    match data.get(pos)? {
        0 => Some(raw.to_vec()),
        1 => unsnappy(raw),
        _ => None,
    }
}

/// Записи блоку: (спільна частина з попереднім ключем, решта ключа, довжина значення), далі
/// ключ і значення; в кінці — точки перезапуску (u32) і їх кількість.
fn entries(block: &[u8]) -> Option<Vec<(Vec<u8>, Vec<u8>)>> {
    let restarts = u32::from_le_bytes(block.get(block.len().checked_sub(4)?..)?.try_into().ok()?);
    let end = block.len().checked_sub(4 + 4 * usize::try_from(restarts).ok()?)?;
    let (mut pos, mut key, mut out) = (0, Vec::new(), Vec::new());
    while pos < end {
        let shared = usize::try_from(varint(block, &mut pos)?).ok()?;
        let own = usize::try_from(varint(block, &mut pos)?).ok()?;
        let len = usize::try_from(varint(block, &mut pos)?).ok()?;
        key.truncate(shared);
        key.extend_from_slice(take(block, &mut pos, own)?);
        out.push((key.clone(), take(block, &mut pos, len)?.to_vec()));
    }
    Some(out)
}

/// Розпаковує snappy: довжина, далі теги — літерал або копія з уже розпакованого.
fn unsnappy(data: &[u8]) -> Option<Vec<u8>> {
    let mut pos = 0;
    let total = usize::try_from(varint(data, &mut pos)?).ok()?;
    let mut out = Vec::with_capacity(total);
    while pos < data.len() {
        let tag = data[pos];
        pos += 1;
        let (len, offset) = match tag & 3 {
            0 => {
                let mut len = usize::from(tag >> 2);
                if len >= 60 {
                    let bytes = take(data, &mut pos, len - 59)?;
                    len = bytes.iter().rev().fold(0, |acc, &b| (acc << 8) | usize::from(b));
                }
                out.extend_from_slice(take(data, &mut pos, len + 1)?);
                continue;
            }
            1 => (
                usize::from((tag >> 2) & 7) + 4,
                (usize::from(tag >> 5) << 8) | usize::from(*take(data, &mut pos, 1)?.first()?),
            ),
            2 => {
                (usize::from(tag >> 2) + 1, usize::from(u16::from_le_bytes(take(data, &mut pos, 2)?.try_into().ok()?)))
            }
            _ => (
                usize::from(tag >> 2) + 1,
                usize::try_from(u32::from_le_bytes(take(data, &mut pos, 4)?.try_into().ok()?)).ok()?,
            ),
        };
        let start = out.len().checked_sub(offset).filter(|_| offset > 0)?;
        // Копія може перекривати саму себе (повтор) — побайтово.
        for i in 0..len {
            out.push(out[start + i]);
        }
    }
    (out.len() == total).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &[u8] = b"_https://discord.com\x00\x01MediaEngineStore";

    fn value(voice: bool, stream: bool) -> Vec<u8> {
        let json = format!(
            r#"{{"default":{{"inputDeviceId":"default","bypassSystemInputProcessing":{voice}}},"stream":{{"bypassSystemInputProcessing":{stream}}}}}"#
        );
        [&[1u8][..], json.as_bytes()].concat()
    }

    fn put_varint(out: &mut Vec<u8>, mut v: usize) {
        while v >= 0x80 {
            out.push((v as u8) | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
    }

    /// Журнал з одним пакетом; `split` — розбити пакет на два фрагменти (FIRST + LAST).
    fn log(seq: u64, entries: &[(&[u8], Option<&[u8]>)], split: bool) -> Vec<u8> {
        let mut batch = seq.to_le_bytes().to_vec();
        batch.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        for (key, value) in entries {
            batch.push(u8::from(value.is_some()));
            put_varint(&mut batch, key.len());
            batch.extend_from_slice(key);
            if let Some(value) = value {
                put_varint(&mut batch, value.len());
                batch.extend_from_slice(value);
            }
        }
        let fragment = |kind: u8, part: &[u8]| {
            let mut out = vec![0; 4];
            out.extend_from_slice(&(part.len() as u16).to_le_bytes());
            out.push(kind);
            out.extend_from_slice(part);
            out
        };
        if split {
            let (a, b) = batch.split_at(batch.len() / 2);
            [fragment(2, a), fragment(4, b)].concat()
        } else {
            fragment(1, &batch)
        }
    }

    /// Таблиця з одним нестиснутим блоком даних.
    fn table(entries: &[(&[u8], u64, &[u8])]) -> Vec<u8> {
        let block = |items: &[(Vec<u8>, Vec<u8>)]| {
            let mut out = Vec::new();
            for (key, value) in items {
                put_varint(&mut out, 0);
                put_varint(&mut out, key.len());
                put_varint(&mut out, value.len());
                out.extend_from_slice(key);
                out.extend_from_slice(value);
            }
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&1u32.to_le_bytes());
            out
        };
        let data: Vec<_> = entries
            .iter()
            .map(|(key, seq, value)| ([*key, &((seq << 8) | 1).to_le_bytes()[..]].concat(), value.to_vec()))
            .collect();
        let data = block(&data);
        let mut file = data.clone();
        file.extend_from_slice(&[0, 0, 0, 0, 0]);
        let mut handle = Vec::new();
        put_varint(&mut handle, 0);
        put_varint(&mut handle, data.len());
        let index = block(&[(b"z".to_vec(), handle)]);
        let index_at = file.len();
        file.extend_from_slice(&index);
        file.extend_from_slice(&[0, 0, 0, 0, 0]);
        let mut footer = Vec::new();
        put_varint(&mut footer, 0);
        put_varint(&mut footer, 0);
        put_varint(&mut footer, index_at);
        put_varint(&mut footer, index.len());
        footer.resize(48, 0);
        file.extend_from_slice(&footer);
        file
    }

    #[test]
    fn only_the_voice_context_counts() {
        assert_eq!(voice_bypass(&value(false, true)), Some(false));
        assert_eq!(voice_bypass(&value(true, false)), Some(true));
        let wrapped = br#"{"_state":{"default":{"bypassSystemInputProcessing":true}}}"#;
        assert_eq!(voice_bypass(&[&[1u8][..], wrapped].concat()), Some(true));
        let utf16: Vec<u8> = std::iter::once(0)
            .chain(r#"{"default":{"bypassSystemInputProcessing":true}}"#.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(voice_bypass(&utf16), Some(true));
        assert_eq!(voice_bypass(b"\x01{\"default\":{}}"), None);
        assert_eq!(voice_bypass(b"\x01not json"), None);
        assert_eq!(voice_bypass(b""), None);
    }

    #[test]
    fn the_log_gives_its_last_record() {
        let first = value(true, true);
        let second = value(false, true);
        let data = [
            log(10, &[(b"_https://discord.com\x00\x01Other", Some(b"\x01{}")), (KEY, Some(&first))], false),
            log(20, &[(KEY, Some(&second))], true),
        ]
        .concat();
        assert_eq!(in_log(&data), Some((20, second)));
        // Обірваний останній фрагмент — береться попередній запис.
        let cut = &data[..data.len() - 3];
        assert_eq!(in_log(cut), Some((11, first)));
        assert_eq!(in_log(&log(5, &[(KEY, None)], false)), None);
        assert_eq!(in_log(b""), None);
    }

    #[test]
    fn the_table_gives_its_newest_record() {
        let (old, new) = (value(true, false), value(false, false));
        let data = table(&[(b"_https://discord.com\x00\x01A", 90, b"\x01{}"), (KEY, 50, &old), (KEY, 70, &new)]);
        assert_eq!(in_table(&data), Some((70, new)));
        assert_eq!(in_table(&data[..40]), None);
    }

    #[test]
    fn snappy_literals_and_copies() {
        // «abcd» літералом, далі копія 8 байтів з відступом 4 (перекривається), далі «!».
        let data = [13, 3 << 2, b'a', b'b', b'c', b'd', 1 | (4 << 2), 4, 0, b'!'];
        assert_eq!(unsnappy(&data).as_deref(), Some(&b"abcdabcdabcd!"[..]));
        // Копія з двобайтовим відступом і довгий літерал (довжина в наступному байті).
        let mut long = vec![70, 60 << 2, 64];
        long.extend(std::iter::repeat_n(b'x', 65));
        long.extend_from_slice(&[2 | (4 << 2), 65, 0]);
        assert_eq!(unsnappy(&long), Some(vec![b'x'; 70]));
        assert_eq!(unsnappy(&[5, 1 | (1 << 2), 9]), None);
    }

    #[test]
    fn the_newest_record_across_files_wins() {
        let dir = std::env::temp_dir().join(format!("opti-discord-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("тека");
        let write = |name: &str, data: Vec<u8>| std::fs::write(dir.join(name), data).expect("файл");
        write("000005.ldb", table(&[(KEY, 300, &value(true, false))]));
        write("000006.log", log(200, &[(KEY, Some(&value(false, true)))], false));
        write("LOCK", value(false, false));
        assert_eq!(setting_in(&dir), Some(true));
        write("000007.log", log(400, &[(KEY, Some(&value(false, true)))], false));
        assert_eq!(setting_in(&dir), Some(false));
        assert_eq!(setting_in(&dir.join("missing")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
