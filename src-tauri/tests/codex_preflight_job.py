"""Run only the fixture client and its descendants in a bounded Windows job."""
import ctypes
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time
from ctypes import wintypes

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from release_job import OwnedJob


class Accounting(ctypes.Structure):
    _fields_ = [(name, ctypes.c_int64) for name in (
        "user_time", "kernel_time", "period_user_time", "period_kernel_time",
    )] + [(name, wintypes.DWORD) for name in (
        "page_faults", "total_processes", "active_processes", "terminated_processes",
    )]


def stop_tree(job):
    kernel = job.k
    kernel.TerminateJobObject.argtypes = [wintypes.HANDLE, wintypes.UINT]
    kernel.QueryInformationJobObject.argtypes = [
        wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD, ctypes.c_void_p,
    ]
    if not kernel.TerminateJobObject(job.handle, 1):
        raise ctypes.WinError(ctypes.get_last_error())
    until = time.monotonic() + 10
    info = Accounting()
    while kernel.QueryInformationJobObject(job.handle, 1, ctypes.byref(info), ctypes.sizeof(info), None):
        if info.active_processes == 0:
            return
        if time.monotonic() >= until:
            raise TimeoutError("fixture descendants still active")
        time.sleep(0.05)
    raise ctypes.WinError(ctypes.get_last_error())


def main():
    fixture, producer = sys.argv[1:]
    node = shutil.which("node")
    if not node:
        raise RuntimeError("node unavailable")
    script = Path(__file__).with_name("codex_preflight.mjs")
    job = OwnedJob([node, str(script), fixture, producer], cwd=fixture, env=os.environ.copy(),
                   stdout=None, stderr=None)
    try:
        return job.process.wait(timeout=50)
    except subprocess.TimeoutExpired:
        raise TimeoutError("Codex preflight timed out") from None
    finally:
        try:
            stop_tree(job)
        finally:
            job.close()


if __name__ == "__main__":
    sys.exit(main())
