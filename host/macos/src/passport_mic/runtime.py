"""Receiver lifecycle, shared by the menu bar app and foreground mode."""
import asyncio
import fcntl
import os
import threading

from .service import DATA, LOGS

_lock_file = None


def acquire_instance() -> None:
    global _lock_file
    DATA.mkdir(parents=True, exist_ok=True)
    _lock_file = (DATA / "receiver.lock").open("w")
    try:
        fcntl.flock(_lock_file, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        raise SystemExit("AI Passport is already running; use its menu bar menu") from None
    _lock_file.write(str(os.getpid()))
    _lock_file.flush()


def configure_logs() -> None:
    """App launches have no Terminal. Keep operational logs (rotated at app launch), never PCM."""
    import sys

    LOGS.mkdir(parents=True, exist_ok=True)
    path = LOGS / "receiver.log"
    if path.exists() and path.stat().st_size > 2 * 1024 * 1024:
        path.replace(LOGS / "receiver.previous.log")
    stream = path.open("a", buffering=1)
    sys.stdout = sys.stderr = stream
    print(f"\nAI Passport started, pid={os.getpid()}", flush=True)


async def receive_forever(args, status=lambda message: None) -> None:
    from .receiver import async_main

    while True:
        try:
            status("正在连接 Passport…")
            await async_main(args, status)
            status("设备已断开，等待重连")
        except asyncio.CancelledError:
            raise
        except Exception as error:
            status(str(error))
            print(f"receiver: {type(error).__name__}: {error}", flush=True)
        await asyncio.sleep(5)


class Controller:
    def __init__(self, args):
        self.args = args
        self.thread = None
        self.loop = None
        self.task = None
        self.guard = threading.Lock()
        self.stop_requested = False
        self.status = "已停止接收"

    def set_status(self, message):
        with self.guard:
            self.status = message

    def snapshot(self):
        with self.guard:
            return self.status

    def start(self):
        if self.thread and self.thread.is_alive():
            return
        self.stop_requested = False
        self.thread = threading.Thread(target=self._worker, daemon=True)
        self.thread.start()

    def _worker(self):
        async def run():
            with self.guard:
                self.loop = asyncio.get_running_loop()
                self.task = asyncio.create_task(receive_forever(self.args, self.set_status))
                if self.stop_requested:
                    self.task.cancel()
                task = self.task
            try:
                await task
            except asyncio.CancelledError:
                pass
            finally:
                with self.guard:
                    self.task = self.loop = None
        asyncio.run(run())
        self.set_status("已停止接收")

    def stop(self):
        with self.guard:
            self.stop_requested = True
            if self.loop and self.task:
                self.loop.call_soon_threadsafe(self.task.cancel)
