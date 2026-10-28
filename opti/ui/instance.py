"""Одна копія програми: друга копія просить першу показати вікно (або почати видалення) й завершується.

Перша копія слухає локальний порт лише на 127.0.0.1 (ззовні недоступний).
"""

import socket
import threading

PORT = 47613
MESSAGE = b"opti:show"
UNINSTALL = b"opti:uninstall"


def activate_existing(message=MESSAGE):
    """True, якщо Opti вже запущено (і йому передано message)."""
    try:
        with socket.create_connection(("127.0.0.1", PORT), timeout=0.6) as s:
            s.sendall(message)
        return True
    except OSError:
        return False


class Server:
    def __init__(self, on_show, on_uninstall=None):
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.sock.bind(("127.0.0.1", PORT))
        self.sock.listen(2)
        self.on_show = on_show
        self.on_uninstall = on_uninstall
        threading.Thread(target=self._loop, daemon=True).start()

    def _loop(self):
        while True:
            try:
                conn, _ = self.sock.accept()
            except OSError:
                return
            with conn:
                conn.settimeout(1)
                try:
                    message = conn.recv(32)
                    if message == MESSAGE:
                        self.on_show()
                    elif message == UNINSTALL and self.on_uninstall:
                        self.on_uninstall()
                except OSError:
                    pass

    def close(self):
        try:
            self.sock.close()
        except OSError:
            pass
