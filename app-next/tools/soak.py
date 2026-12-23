"""Run a mixed-feed endurance check on a disposable, dedicated TV emulator."""
from pathlib import Path
import argparse
import json
import re
import subprocess
import threading
import time
from fixtures import Handler, ThreadingHTTPServer, mode

p = argparse.ArgumentParser()
p.add_argument("serial")
p.add_argument("--hours", type=float, default=8)
p.add_argument("--shutdown-emulator", action="store_true")
args = p.parse_args()
if not re.fullmatch(r"emulator-\d+", args.serial):
    p.error("Use a disposable emulator")
pkg = "com.hmerritt.ambient.tv.next"
out = Path(".work")
stop = out / "stop-soak"
if stop.exists():
    p.error("Remove .work/stop-soak before starting a new run")

def adb(*cmd):
    return subprocess.check_output(["adb", "-s", args.serial, *cmd],
                                   text=True, errors="replace", timeout=20).strip()
def shell(cmd):
    return adb("shell", cmd)

assert shell("getprop ro.kernel.qemu") == "1"
assert shell("getprop ro.build.version.sdk") == "36"
boot = shell("cat /proc/sys/kernel/random/boot_id")
if not boot:
    p.error("Cannot identify emulator boot")
assert pkg in shell("run-as " + pkg + " pwd")
before = mode.read_text()
server = ThreadingHTTPServer(("127.0.0.1", 8765), Handler)
threading.Thread(target=server.serve_forever, daemon=True).start()
had_reverse = "tcp:8765 tcp:8765" in adb("reverse","--list")
samples = []
try:
    if not had_reverse:
        adb("reverse", "--no-rebind", "tcp:8765", "tcp:8765")
    mode.write_text("mixed")
    shell("am force-stop " + pkg)
    shell(f"am start -W -n {pkg}/com.hmerritt.ambient.tv.MainActivity")
    pid = shell("pidof " + pkg)
    start = time.monotonic()
    with (out/"soak.jsonl").open("w") as report:
        while time.monotonic()-start < args.hours*3600 and not stop.exists():
            elapsed = int(time.monotonic()-start)
            offline = elapsed % 1800 >= 1680
            mode.write_text("offline" if offline else "mixed")
            assert pid and shell("pidof " + pkg) == pid, "Process restarted"
            logs = shell(f"logcat -d --pid={pid} -s RustFrame:I AndroidRuntime:E")
            assert "FATAL EXCEPTION" not in logs
            live = re.findall(r"Decoders live=(\d+)",logs)
            ready = re.findall(r"Ready (video|photo) id=(\d+)",logs)
            mem = shell("dumpsys meminfo " + pkg)
            pss = int(re.search(r"TOTAL PSS:\s+(\d+)",mem)[1])
            surfaces = sum(pkg in line for line in shell("dumpsys SurfaceFlinger --list").splitlines())
            sample = dict(seconds=elapsed, pss_kib=pss, surfaces=surfaces, offline=offline,
                          last_ready=ready[-1] if ready else None,
                          decoders=int(live[-1]) if live else None)
            print(json.dumps(sample),file=report,flush=True)
            samples.append(sample)
            if len(samples) >= 5 and not offline and sample["last_ready"]:
                assert len({str(s["last_ready"]) for s in samples[-5:]})>1, "Slideshow stalled"
            time.sleep(30)
    warm = [s["pss_kib"] for s in samples if s["seconds"] >= 600]
    stats = dict(stopped=stop.exists(), readings=len(samples), elapsed=int(time.monotonic()-start))
    if warm:
        import statistics
        stats.update(first_hour_kib=statistics.median(warm[:120]),
                     last_hour_kib=statistics.median(warm[-120:]), peak_kib=max(warm))
    (out/"soak-summary.json").write_text(json.dumps(stats,indent=2))
finally:
    server.shutdown()
    server.server_close()
    mode.write_text(before)
    if shell("cat /proc/sys/kernel/random/boot_id") == boot:
        shell("am force-stop " + pkg)
        if not had_reverse:
            adb("reverse","--remove","tcp:8765")
        if args.shutdown_emulator:
            adb("emu","kill")
