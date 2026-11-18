//! HTTP(S) через системний WinHTTP: завантаження й віддача для тесту швидкості.
//! Синхронний режим: кожен виклик блокує потік не довше за тайм-аут (10 с) на один крок.

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts, WinHttpWriteData,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

/// Тайм-аут кожного кроку (розв'язання імені, з'єднання, відправлення, отримання), мс.
const TIMEOUT_MS: i32 = 10_000;
/// Найбільший шматок читання й запису.
const CHUNK: usize = 64 * 1024;

/// Дескриптор WinHTTP, що закривається сам.
struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: дескриптор відкрито функцією WinHTTP і закривається один раз.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Дескриптор або код `GetLastError`, якщо WinHTTP повернула null.
fn handle(raw: *mut c_void) -> Result<Handle, u32> {
    if raw.is_null() {
        // SAFETY: без аргументів; читає код помилки потоку.
        Err(unsafe { GetLastError() })
    } else {
        Ok(Handle(raw))
    }
}

/// Результат виклику WinHTTP, що повертає `BOOL`.
fn check(ok: i32) -> Result<(), u32> {
    if ok == 0 {
        // SAFETY: без аргументів; читає код помилки потоку.
        Err(unsafe { GetLastError() })
    } else {
        Ok(())
    }
}

/// Сесія й з'єднання WinHTTP, які переживають багато запитів: WinHTTP сама тримає TCP/TLS
/// відкритими між ними (keep-alive), тож фаза тесту не платить за рукостискання щоразу.
/// Поля в порядку закриття: з'єднання, сесія.
pub struct Client {
    connect: Handle,
    _session: Handle,
    secure: bool,
}

impl Client {
    pub fn new(host: &str, port: u16, secure: bool) -> Result<Client, u32> {
        let agent = crate::wide("Opti");
        // SAFETY: рядки живі й закінчуються нулем; null — «без явного проксі».
        let open = |access| unsafe { WinHttpOpen(agent.as_ptr(), access, null(), null(), 0) };
        // Автоматичного проксі немає в старих Windows — тоді звичайний.
        let mut session = open(WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY);
        if session.is_null() {
            session = open(WINHTTP_ACCESS_TYPE_DEFAULT_PROXY);
        }
        let session = handle(session)?;
        // SAFETY: живий дескриптор сесії.
        check(unsafe { WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS) })?;
        let host = crate::wide(host);
        // SAFETY: живий дескриптор сесії, рядок із нулем.
        let connect = handle(unsafe { WinHttpConnect(session.0, host.as_ptr(), port, 0) })?;
        Ok(Client { connect, _session: session, secure })
    }

    /// GET: читає тіло шматками до 64 КБ і кожен додає до `bytes`. Виходить, щойно `stop`.
    /// `Err` — код `GetLastError` або HTTP-статус від 400.
    pub fn get(&self, path: &str, bytes: &AtomicU64, stop: &AtomicBool) -> Result<(), u32> {
        let request = Request::open(self, "GET", path)?;
        request.send(0)?;
        request.receive()?;
        request.read(Some(bytes), stop)
    }

    /// POST: пише `body` шматками по 64 КБ, кожен додає до `bytes`, потім читає відповідь.
    /// Виходить, щойно `stop`. `Err` — код `GetLastError` або HTTP-статус від 400.
    pub fn post(&self, path: &str, body: &[u8], bytes: &AtomicU64, stop: &AtomicBool) -> Result<(), u32> {
        let request = Request::open(self, "POST", path)?;
        request.send(body.len())?;
        if !request.write(body, bytes, stop)? {
            return Ok(());
        }
        request.receive()?;
        request.read(None, stop)
    }
}

/// Відкритий запит на з'єднанні клієнта (закривається раніше за нього).
struct Request<'a> {
    request: Handle,
    _client: &'a Client,
}

impl<'a> Request<'a> {
    fn open(client: &'a Client, verb: &str, path: &str) -> Result<Request<'a>, u32> {
        let (verb, path) = (crate::wide(verb), crate::wide(path));
        let flags = if client.secure { WINHTTP_FLAG_SECURE } else { 0 };
        // SAFETY: живий дескриптор з'єднання, рядки з нулем; null — HTTP/1.1, без referrer і Accept.
        let request = handle(unsafe {
            WinHttpOpenRequest(client.connect.0, verb.as_ptr(), path.as_ptr(), null(), null(), null(), flags)
        })?;
        Ok(Request { request, _client: client })
    }

    /// Відправляє заголовки; тіло довжини `total` пише потім `write`.
    fn send(&self, total: usize) -> Result<(), u32> {
        let total = u32::try_from(total).unwrap_or(u32::MAX);
        // SAFETY: живий дескриптор запиту; без додаткових заголовків і тіла в цьому виклику.
        check(unsafe { WinHttpSendRequest(self.request.0, null(), 0, null(), 0, total, 0) })
    }

    /// Пише тіло шматками, поки не все або не `stop`. `false` — зупинено.
    fn write(&self, body: &[u8], bytes: &AtomicU64, stop: &AtomicBool) -> Result<bool, u32> {
        for chunk in body.chunks(CHUNK) {
            if stop.load(Ordering::Relaxed) {
                return Ok(false);
            }
            let mut written = 0u32;
            // SAFETY: шматок живий, його довжина не більша за CHUNK, тож вміщується в u32.
            check(unsafe {
                WinHttpWriteData(self.request.0, chunk.as_ptr().cast(), chunk.len() as u32, &mut written)
            })?;
            bytes.fetch_add(u64::from(written), Ordering::Relaxed);
        }
        Ok(true)
    }

    /// Чекає відповідь; HTTP-статус від 400 — помилка.
    fn receive(&self) -> Result<(), u32> {
        // SAFETY: живий дескриптор запиту, заголовки відправлено.
        check(unsafe { WinHttpReceiveResponse(self.request.0, null_mut()) })?;
        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        // SAFETY: буфер — `status` розміром u32; null — запит за номером, без індексу.
        check(unsafe {
            WinHttpQueryHeaders(
                self.request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&raw mut status).cast(),
                &mut size,
                null_mut(),
            )
        })?;
        if status >= 400 {
            return Err(status);
        }
        Ok(())
    }

    /// Читає тіло до кінця або до `stop`; прочитане додає до `bytes`, якщо він є.
    fn read(&self, bytes: Option<&AtomicU64>, stop: &AtomicBool) -> Result<(), u32> {
        let mut buf = vec![0u8; CHUNK];
        while !stop.load(Ordering::Relaxed) {
            let mut read = 0u32;
            // SAFETY: буфер живий і має CHUNK байтів.
            check(unsafe { WinHttpReadData(self.request.0, buf.as_mut_ptr().cast(), CHUNK as u32, &mut read) })?;
            if read == 0 {
                break;
            }
            if let Some(bytes) = bytes {
                bytes.fetch_add(u64::from(read), Ordering::Relaxed);
            }
        }
        Ok(())
    }
}

/// Одноразовий GET (новий клієнт на кожен виклик).
#[cfg(test)]
fn get(host: &str, port: u16, secure: bool, path: &str, bytes: &AtomicU64, stop: &AtomicBool) -> Result<(), u32> {
    Client::new(host, port, secure)?.get(path, bytes, stop)
}

/// Одноразовий POST (новий клієнт на кожен виклик).
#[cfg(test)]
fn post(
    host: &str,
    port: u16,
    secure: bool,
    path: &str,
    body: &[u8],
    bytes: &AtomicU64,
    stop: &AtomicBool,
) -> Result<(), u32> {
    Client::new(host, port, secure)?.post(path, body, bytes, stop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::Ordering;
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    /// Читає запит: заголовки й тіло за `Content-Length`. Повертає довжину отриманого тіла.
    fn read_request(stream: &mut TcpStream) -> u64 {
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if stream.read(&mut byte).expect("заголовки") == 0 {
                return 0;
            }
            head.push(byte[0]);
        }
        let head = String::from_utf8_lossy(&head).to_ascii_lowercase();
        let length: u64 = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .map_or(0, |v| v.trim().parse().expect("довжина"));
        let mut body = stream.take(length);
        std::io::copy(&mut body, &mut std::io::sink()).expect("тіло")
    }

    /// Підставний сервер на одне з'єднання: читає запит і віддає `respond` потік.
    fn serve(respond: impl FnOnce(&mut TcpStream) + Send + 'static) -> (u16, JoinHandle<u64>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("порт");
        let port = listener.local_addr().expect("адреса").port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("з'єднання");
            let received = read_request(&mut stream);
            respond(&mut stream);
            received
        });
        (port, server)
    }

    #[test]
    fn get_counts_body_bytes() {
        let (port, server) = serve(|s| {
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 300000\r\n\r\n");
            let _ = s.write_all(&vec![7u8; 300_000]);
        });
        let bytes = AtomicU64::new(0);
        let stop = AtomicBool::new(false);
        assert_eq!(get("127.0.0.1", port, false, "/down", &bytes, &stop), Ok(()));
        assert_eq!(bytes.load(Ordering::Relaxed), 300_000);
        server.join().expect("сервер");
    }

    #[test]
    fn get_stops_when_asked() {
        let (port, _server) = serve(|s| {
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 50000000\r\n\r\n");
            let chunk = vec![7u8; 16 * 1024];
            // 16 КБ кожні 5 мс: 50 МБ зайняли б ~15 с. Клієнт закрив з'єднання — запис падає, потік виходить.
            for _ in 0..50_000_000 / chunk.len() {
                if s.write_all(&chunk).is_err() {
                    return;
                }
                thread::sleep(Duration::from_millis(5));
            }
        });
        let bytes = AtomicU64::new(0);
        let stop = AtomicBool::new(false);
        let started = Instant::now();
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(200));
                stop.store(true, Ordering::Relaxed);
            });
            let _ = get("127.0.0.1", port, false, "/down", &bytes, &stop);
        });
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
        let got = bytes.load(Ordering::Relaxed);
        assert!(got > 0 && got < 50_000_000, "{got}");
    }

    #[test]
    fn post_counts_sent_bytes() {
        let (port, server) = serve(|s| {
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
        });
        let body = vec![7u8; 1_000_000];
        let bytes = AtomicU64::new(0);
        let stop = AtomicBool::new(false);
        assert_eq!(post("127.0.0.1", port, false, "/up", &body, &bytes, &stop), Ok(()));
        assert_eq!(server.join().expect("сервер"), 1_000_000);
        assert_eq!(bytes.load(Ordering::Relaxed), 1_000_000);
    }

    #[test]
    fn http_error_status_is_err() {
        let (port, server) = serve(|s| {
            let _ = s.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n");
        });
        let bytes = AtomicU64::new(0);
        let stop = AtomicBool::new(false);
        assert_eq!(get("127.0.0.1", port, false, "/down", &bytes, &stop), Err(503));
        server.join().expect("сервер");
    }

    #[test]
    fn refused_connection_is_err() {
        // Порт, який щойно звільнили: на ньому ніхто не слухає.
        let port = TcpListener::bind("127.0.0.1:0").expect("порт").local_addr().expect("адреса").port();
        let bytes = AtomicU64::new(0);
        let stop = AtomicBool::new(false);
        let started = Instant::now();
        assert!(get("127.0.0.1", port, false, "/down", &bytes, &stop).is_err());
        assert!(started.elapsed() < Duration::from_secs(11), "{:?}", started.elapsed());
    }

    #[test]
    fn one_client_reuses_one_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("порт");
        let port = listener.local_addr().expect("адреса").port();
        let server = thread::spawn(move || {
            // Перше з'єднання обслуговує два запити поспіль; потім дивимось, чи не прийшло друге.
            let (mut stream, _) = listener.accept().expect("з'єднання");
            for _ in 0..2 {
                read_request(&mut stream);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nConnection: keep-alive\r\nContent-Length: 2\r\n\r\nok");
            }
            listener.set_nonblocking(true).expect("режим");
            thread::sleep(Duration::from_millis(200));
            1 + u32::from(listener.accept().is_ok())
        });
        let client = Client::new("127.0.0.1", port, false).expect("клієнт");
        let bytes = AtomicU64::new(0);
        let stop = AtomicBool::new(false);
        assert_eq!(client.get("/a", &bytes, &stop), Ok(()));
        assert_eq!(client.get("/b", &bytes, &stop), Ok(()));
        assert_eq!(server.join().expect("сервер"), 1, "обидва запити мали піти одним з'єднанням");
        assert_eq!(bytes.load(Ordering::Relaxed), 4);
    }
}
