"""Check all Android ABI libraries, native entry points and test APK alignment."""
import argparse
from pathlib import Path
import os
import re
import subprocess
import zipfile

p = argparse.ArgumentParser()
p.add_argument("--bundle", type=Path,default=Path("android/app/build/outputs/bundle/release/app-release.aab"))
p.add_argument("--bundletool",type=Path,default=Path(".work/bundletool.jar"))
args = p.parse_args()
sdk=Path(os.environ["ANDROID_HOME"])
win=os.name=="nt"
ndk=sdk/"ndk/29.0.14206865/toolchains/llvm/prebuilt"
host=ndk/("windows-x86_64" if win else "linux-x86_64")
tools=host/"bin"
out=Path(".work/verified")
out.mkdir(exist_ok=True,parents=True)
abis={"arm64-v8a":"aarch64-linux-android","armeabi-v7a":"arm-linux-androideabi",
      "x86":"i686-linux-android","x86_64":"x86_64-linux-android"}
def run(*args):
    return subprocess.check_output(args,text=True,errors="replace")
def symbols(lib):
    return run(tools/"llvm-readelf","--dyn-syms","--wide",lib).splitlines()
def bundletool(*cmd):
    return run("java","-jar",args.bundletool,*cmd,"--bundle="+str(args.bundle))

manifest=bundletool("dump","manifest")
assert 'package="com.hmerritt.ambient.tv"' in manifest
for name in ("MainActivity","AmbientDreamService","android.permission.BIND_DREAM_SERVICE",
             'android:scheme="ambient-tv"',
             "android.intent.category.LEANBACK_LAUNCHER",'android:minSdkVersion="24"'):
    assert name in manifest,name
config=bundletool("dump","config")
assert "PAGE_ALIGNMENT_16K" in config
with zipfile.ZipFile(args.bundle) as z,zipfile.ZipFile(out/"symbols.zip","w",zipfile.ZIP_DEFLATED) as sym:
    names=z.namelist()
    # Validate the exact asset shipped by this bundle, including when inspecting
    # a build made on a different machine. Keep credentials out of the logs.
    subprocess.run(["cargo", "run", "--quiet", "--locked", "-p", "data",
                    "--bin", "validate-config", "--", "-"],
                   input=z.read("base/assets/config.json"), check=True)
    assert {n for n in names if n.endswith(".so")}=={f"base/lib/{abi}/libambient_tv.so" for abi in abis}
    assert all(not n.endswith((".jsbundle",".android.bundle")) for n in names)
    for abi,triple in abis.items():
        lib=Path(z.extract(f"base/lib/{abi}/libambient_tv.so",out))
        sym.writestr(f"{abi}/libambient_tv.so.sym",
                     z.read(f"BUNDLE-METADATA/com.android.tools.build.debugsymbols/{abi}/libambient_tv.so.sym"))
        loads=[int(row.split()[-1],16) for row in run(tools/"llvm-readelf","-lW",lib).splitlines()
               if row.strip().startswith("LOAD")]
        assert loads and min(loads)>=16384,(abi,loads)
        table=symbols(lib)
        for export in ("ANativeActivity_onCreate","JNI_OnLoad","Java_dev_rustframe_host_Host_attach",
                       "Java_dev_rustframe_media_Clip_ready","Java_dev_rustframe_media_RustSource_read"):
            assert any(row.endswith(export) and " UND " not in row for row in table),export
        needed=re.findall(r"Shared library: \[(.*?)\]",run(tools/"llvm-readelf","-d",lib))
        stubs=host/"sysroot/usr/lib"/triple/"24"
        imports={row.split()[7].split("@")[0] for row in table if " UND " in row and " GLOBAL " in row}
        for name in needed:
            for row in symbols(stubs/name):
                if len(row.split())>=8 and " UND " not in row:
                    imports.discard(row.split()[7].split("@")[0])
        assert not imports,(abi,imports)
        print(abi,lib.stat().st_size,"bytes, minimum ELF alignment",min(loads),"API 24 imports OK")
apks=out/"test.apks"
bundletool("build-apks","--output="+str(apks),"--overwrite")
with zipfile.ZipFile(apks) as splits:
    files=[name for name in splits.namelist() if name.endswith(".apk")]
    for name in files:
        apk=splits.extract(name,out)
        run(sdk/"build-tools/37.0.0/zipalign","-c","-P","16","4",apk)
    print(len(files),"test APKs passed zipalign")
print("Test-signed splits and separate symbols written to",out)
