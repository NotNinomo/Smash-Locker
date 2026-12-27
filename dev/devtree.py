"""A stand-in OpenSmash folder for trying the locker without touching the player's mods: links for what is only read,
copies for what is written. python devtree.py <game folder> <new folder>"""
import json, os, shutil, subprocess, sys
root, dev = map(os.path.normpath, sys.argv[1:3])
# (nothing but a stand-in is ever deleted or written over)
if os.sep + '.locker' + os.sep not in dev: sys.exit('only inside a .locker folder')
def junction(a, b):
    if os.path.isdir(a) and not os.path.lexists(b): subprocess.check_call(["cmd", "/c", "mklink", "/J", b, a], stdout=subprocess.DEVNULL)
def rm(p):
    if not os.path.lexists(p): return
    if os.path.isdir(p) and (os.path.islink(p) or os.lstat(p).st_file_attributes & 0x400): os.rmdir(p); return
    if os.path.isdir(p):
        for e in os.scandir(p): rm(e.path)
        os.rmdir(p)
    else: os.remove(p)
box = os.path.join(dev, "mods", ".locker", "sandbox", "shadercache"); keep = dev + ".shadercache"
if os.path.isdir(box) and not os.path.exists(keep): os.rename(box, keep)
rm(dev)
os.makedirs(os.path.join(dev, "dump")); os.makedirs(os.path.join(dev, "mods"))
for d in os.listdir(root):
    if os.path.isdir(os.path.join(root, d)) and d not in ("mods", "dump", "save", "config", "reports", "cache"): junction(os.path.join(root, d), os.path.join(dev, d))
for d in ("modules", "nro", "shadercache"): junction(os.path.join(root, "dump", d), os.path.join(dev, "dump", d))
for d in ("dump/skyline", "dump/mods", "save", "config"): shutil.copytree(os.path.join(root, d), os.path.join(dev, d))
for f in ("version.txt",): shutil.copy2(os.path.join(root, f), dev)
src = os.path.join(root, "mods")
for dp, dn, fn in os.walk(src):
    dn[:] = [d for d in dn if not d.startswith(".")]
    out = os.path.join(dev, "mods", os.path.relpath(dp, src)); os.makedirs(out, exist_ok=True)
    for f in fn:
        # (copies, not links: a test that writes into a file must not reach the player's)
        shutil.copy2(os.path.join(dp, f), out)
if os.path.isdir(keep):
    os.makedirs(os.path.dirname(box)); os.rename(keep, box)
    open(os.path.join(dev, "mods", ".locker", "sandbox", "version.txt"), "w").write("0")
print("made", dev)
