"""Paired cold launch, end-to-end visible media, PSS and frame samples on fixture builds.
Run with an explicit serial, a running tools/fixtures.py server set to video and adb reverse.
Never touches production app data or changes phone settings.
"""
import argparse
from io import BytesIO
import json
from pathlib import Path
import re
import statistics
import subprocess
import time
from PIL import Image

p = argparse.ArgumentParser()
p.add_argument("serial")
p.add_argument("--pairs",type=int,default=5)
p.add_argument("--tag",default="video")
args = p.parse_args()
out = Path(".work") / args.tag
out.mkdir(exist_ok=True, parents=True)
base = "com.hmerritt.ambient.tv"
apps = { "old":base+".reference", "new":base+".benchmark" }

def adb(*cmd):
    return subprocess.check_output(["adb","-s",args.serial,*cmd],timeout=30)
def shell(cmd):
    return adb("shell",cmd).decode(errors="replace").strip()
def grab(package):
    if package not in shell("dumpsys window | grep 'mCurrentFocus=' || true"):
        raise RuntimeError("Fixture lost focus. Stopped without taking a screenshot.")
    return Image.open(BytesIO(adb("exec-out","screencap","-p"))).convert("RGB")
def pss(pkg):
    match = re.search(r"TOTAL PSS:\s+(\d+)",shell("dumpsys meminfo "+pkg))
    return int(match[1]) if match else None
def frames(pkg):
    layers=shell("dumpsys SurfaceFlinger --list").splitlines()
    candidates=[s for s in layers if pkg in s and "MainActivity" in s and "'" not in s]
    for layer in candidates:
        clean=re.sub(r"^RequestedLayerState\{(.*?#\d+).*",r"\1",layer)
        rows=shell("dumpsys SurfaceFlinger --latency '"+clean+"'").splitlines()
        present=[int(t.split()[1]) for t in rows[1:] if re.fullmatch(r"\d+\s+\d+\s+\d+",t)]
        present=[t for t in present if 0<t<2**63-1]
        intervals=[(b-a)/1e6 for a,b in zip(present,present[1:]) if 0<b-a<1e9]
        if len(intervals)>5:
            return intervals
    return []

def run(which,index):
    pkg=apps[which]
    activity=(pkg if which=="old" else base)+".MainActivity"
    shell("am force-stop "+pkg)
    start=time.monotonic()
    launch=shell(f"am start -W -n {pkg}/{activity}")
    match=re.search(r"TotalTime: (\d+)",launch)
    if not match:
        raise RuntimeError("Launch did not report TotalTime")
    # Observe color from testsrc2, away from the clock. This includes ADB latency.
    observed=None
    while time.monotonic()-start<10:
        im=grab(pkg)
        rgb=im.resize((16,9))
        if sum(max(pixel)-min(pixel)>50 for pixel in rgb.getdata())>65:
            observed=round(1000*(time.monotonic()-start))
            break
    if not observed:
        raise RuntimeError("No color bars")
    time.sleep(5)
    memory=pss(pkg)
    timings=frames(pkg)
    if index==0:
        grab(pkg).save(out/(which+".png"))
    shell("am force-stop "+pkg)
    return dict(app=which,iteration=index,launch_ms=int(match[1]),visible_upper_ms=observed,
                pss_kib=memory,present_ms=timings)

if __name__=="__main__":
    for pkg in apps.values():
        if not shell("pm path "+pkg).startswith("package:"):
            p.error("Missing fixture build "+pkg)
    results=[]
    for index in range(args.pairs):
        for k in (["old","new"] if index%2==0 else ["new","old"]):
            result=run(k,index)
            results.append(result)
            print({k:v for k,v in result.items() if k!="present_ms"},"intervals",len(result["present_ms"]),flush=True)
            (out/"samples.json").write_text(json.dumps(results,indent=2))
    for k in apps:
        samples=[r for r in results if r["app"]==k]
        for metric in ["launch_ms","visible_upper_ms","pss_kib","present_ms"]:
            values=([v for s in samples for v in s[metric]] if metric=="present_ms"
                    else [s[metric] for s in samples if s[metric] is not None])
            if values:
                print(k,metric,"n",len(values),"median",statistics.median(values),
                      "p95",sorted(values)[int(.95*(len(values)-1)+.99999)])

