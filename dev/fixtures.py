"""Archives to try the installer on, made of a mod that is here already. python fixtures.py <mods folder> <out folder>"""
import io, os, shutil, sys, zipfile
mods, out = sys.argv[1:3]
shutil.rmtree(out, ignore_errors=True); os.makedirs(out)
luigi = os.path.join(mods, "Vacation Luigi")
files = [(os.path.relpath(os.path.join(d, f), luigi).replace(os.sep, "/"), os.path.join(d, f)) for d, _s, fs in os.walk(luigi) for f in fs]
def slot(rel, n): return rel.replace("/c01/", f"/c{n:02d}/").replace("_luigi_01.", f"_luigi_{n:02d}.")
def add(z, top, n, info=None, other=False):
    for rel, p in files:
        if other and rel.endswith("_col.nutexb") and os.path.getsize(p) > 0x50000:   # (the same skin in other colours)
            d = bytearray(open(p, "rb").read()); d[0x1000:0x40000] = bytes(b ^ 0x18 for b in d[0x1000:0x40000]); z.writestr(top + slot(rel, n), bytes(d)); continue
        if rel == "info.toml" and info is not None: z.writestr(top + rel, info)
        else: z.write(p, top + slot(rel, n))
Z = lambda n: zipfile.ZipFile(os.path.join(out, n), "w", zipfile.ZIP_DEFLATED, compresslevel=1)
with Z("Beach Pack.zip") as z:
    add(z, "Pack/Fighter_[Luigi_c02]_Beach Luigi/", 2, 'display_name = "Beach Luigi"\nauthors = "Tester"\nversion = "1.2"\n')
    add(z, "Pack/Fighter_[Luigi_c03]_Beach Luigi Blue/", 3, "")
    add(z, "Pack/Fighter_[Luigi_c02]_Beach Luigi Alt/", 2, "", True)
    z.writestr("__MACOSX/Pack/._x", b"junk"); z.writestr("Pack/readme.txt", b"hello")
with Z("taken.zip") as z: add(z, "", 1, 'display_name = "Second Vacation"\n', True)
inner = io.BytesIO()
with zipfile.ZipFile(inner, "w") as z: add(z, "x/", 5, "")
with Z("inside.zip") as z: z.writestr("Luigi five.zip", inner.getvalue())
with Z("evil.zip") as z:
    add(z, "", 6, ""); z.writestr("../../../evil.txt", b"no"); z.writestr("C:/evil.txt", b"no"); z.writestr("/abs/evil.txt", b"no")
with Z("notamod.zip") as z: z.writestr("photo/cat.txt", b"cat")
d = open(os.path.join(out, "taken.zip"), "rb").read(); open(os.path.join(out, "cut.zip"), "wb").write(d[: len(d) // 2])
open(os.path.join(out, "page.zip"), "wb").write(b"<!DOCTYPE html><html><body>404</body></html>")
shutil.copytree(luigi, os.path.join(out, "Folder Luigi"))
os.rename(os.path.join(out, "Folder Luigi", "fighter/luigi/model/body/c01"), os.path.join(out, "Folder Luigi", "fighter/luigi/model/body/c04"))
# mods that are broken on purpose: what each does in the game was seen in test launches
def broken(name, edit):
    to = os.path.join(out, name); shutil.copytree(luigi, to); edit(os.path.join(to, "fighter/luigi/model/body/c01"))
def cut(p): d = open(p, "rb").read(); open(p, "wb").write(d[: len(d) // 2])
def junk(d):
    for f in os.listdir(d):
        if f.endswith((".numshb", ".numdlb", ".numatb")): open(os.path.join(d, f), "wb").write(b"not a model" * 99)
broken("LuigiCutMesh", lambda d: cut(os.path.join(d, "model.numshb")))                                                    # crashes
broken("LuigiCutTex", lambda d: cut(os.path.join(d, next(f for f in sorted(os.listdir(d)) if f.endswith("_col.nutexb")))))   # runs, looks wrong
broken("LuigiJunk", junk)                                                                                                    # crashes
# a recolour made for a fighter that a mod adds: one texture of Shadow's second costume, and the portrait to it
shadow = next((os.path.join(mods, m) for m in os.listdir(mods) if m.endswith("Ultimate Shadow Echo Fighter")), None)
if shadow:
    body = os.path.join(shadow, "fighter/sonic/model/body/c67")
    tex = max((f for f in os.listdir(body) if f.endswith(".nutexb")), key=lambda f: os.path.getsize(os.path.join(body, f)))
    d = bytearray(open(os.path.join(body, tex), "rb").read()); n = len(d) // 2; d[0x1000:n] = bytes(b ^ 0x18 for b in d[0x1000:n])
    to = os.path.join(out, "Shadow Recolour"); face = "ui/replace/chara/chara_7"
    os.makedirs(os.path.join(to, "fighter/sonic/model/body/c67")); os.makedirs(os.path.join(to, face))
    open(os.path.join(to, "fighter/sonic/model/body/c67", tex), "wb").write(d)
    shutil.copy(os.path.join(shadow, face, "chara_7_shadow_02.bntx"), os.path.join(to, face, "chara_7_shadow_01.bntx"))
print(os.listdir(out))
