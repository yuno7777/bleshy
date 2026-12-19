"""Windows release measurement. Close only the process launched by this script."""

import ctypes
import json
import os
import subprocess
import sys
import time
from ctypes import wintypes
from pathlib import Path
from statistics import median

import psutil

user = ctypes.windll.user32
case = Path("out/m7").resolve() / ("idle-" + str(time.time_ns()))
case.mkdir()
env = dict(os.environ, LOCALAPPDATA=str(case), BLESHY_BRIEF="Teal radio")
start = time.perf_counter()
with subprocess.Popen(
    [sys.argv[1]], env=env, creationflags=subprocess.CREATE_NO_WINDOW
) as app:
    try:
        proc = psutil.Process(app.pid)
        window = []

        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def find(hwnd, _):
            pid = wintypes.DWORD()
            user.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
            if pid.value == app.pid and user.IsWindowVisible(hwnd):
                title = ctypes.create_unicode_buffer(512)
                user.GetWindowTextW(hwnd, title, len(title))
                if "bleshy" in title.value.lower():
                    window.append(hwnd)
            return True

        while not window and time.perf_counter() - start < 30:
            user.EnumWindows(find, 0)
            time.sleep(0.02)
        if not window:
            raise RuntimeError("No app window")
        window_s = time.perf_counter() - start
        while (
            not list(case.glob("Bleshy/Studio/*/ready"))
            and time.perf_counter() - start < 60
        ):
            time.sleep(0.025)
        if not list(case.glob("Bleshy/Studio/*/ready")):
            raise RuntimeError("No completed scene")
        ready_s = time.perf_counter() - start
        time.sleep(1)
        cpu = []
        ram = []
        gpu = []
        for _ in range(5):
            ram.append(proc.memory_info().rss / 2**20)
            cpu.append(proc.cpu_percent(interval=1))
            try:
                text = subprocess.check_output(
                    [
                        "nvidia-smi",
                        "--query-gpu=utilization.gpu,memory.used",
                        "--format=csv,noheader,nounits",
                    ],
                    creationflags=subprocess.CREATE_NO_WINDOW,
                    timeout=3,
                    text=True,
                )
                gpu.append([int(v) for v in text.splitlines()[0].split(",")])
            except (OSError, subprocess.SubprocessError, ValueError):
                pass
        stop = time.perf_counter()
        window.clear()
        user.EnumWindows(find, 0)
        for handle in window:
            if not user.PostMessageW(wintypes.HWND(handle), 0x0010, 0, 0):
                raise RuntimeError("Unable to close Bleshy window")
        app.wait(timeout=15)
        data = {
            "window_s": window_s,
            "ready_s": ready_s,
            "median_idle_mib": median(ram),
            "idle_cpu_one_core_percent": cpu,
            "whole_gpu_percent_used_mib": gpu,
            "close_s": time.perf_counter() - stop,
            "exit_code": app.returncode,
        }
        Path(__file__).with_name("idle.json").write_text(
            json.dumps(data, indent=2) + "\n"
        )
        print(data)
    finally:
        if app.poll() is None:
            app.kill()
