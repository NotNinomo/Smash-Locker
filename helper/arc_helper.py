"""Reads the player's own copy of the game for Smash Locker, through OpenSmash's own reader (tools/arc.py).

  arc_helper.py <OpenSmash folder> index <out file>
      Every file the game has: "LKR1", u32 count, then per file (sorted by path hash)
      u64 path hash40, u64 folder hash40, u64 name hash40, u32 size, u32 data key (same key = same shared data).
  arc_helper.py <OpenSmash folder> slots <out file>
      What the game loads with each costume: {"fighter/luigi/c00": [[path, folder, name, extension], ...]} (hash40s in
      hex; the folder's with its last "/", as the game keeps it), for fighter/<f>/ and its camera, result, movie and kirbycopy.
      Fighter folder names on stdin, one a line.
  arc_helper.py <OpenSmash folder> get <out folder>
      Paths on stdin, one a line. Each file the game has is written to <out folder>/<path>
      (":" in a path becomes ";"). Prints "OK <path>" or "NO <path>".
"""
import os
import struct
import sys


def main():
    root, cmd, out = sys.argv[1], sys.argv[2], sys.argv[3]
    sys.path.insert(0, os.path.join(root, "tools"))
    import arc as arcmod
    cfg = None
    for name in ("romfs_vanilla.cfg", "romfs.cfg"):
        p = os.path.join(root, "dump", "modules", name)
        if os.path.isfile(p):
            cfg = p
            break
    if not cfg:
        raise SystemExit("the game's romfs.cfg is missing: finish OpenSmash's own setup first")
    os.chdir(root)
    a = arcmod.Arc(cfg)
    low = arcmod.LOW40
    if cmd == "index":
        rows = []
        for i in range(a.tab["paths"][2]):
            full, _ext, parent, name = a._entry("paths", i, "<4Q")
            size = key = 0
            try:
                info = a._entry("info_indices", full >> 40, "<2I")[1]
                to_data, flags = a._entry("infos", info, "<4I")[2:]
                where = a._data(to_data + 1 if flags & 0x8000 else to_data)
                if where:
                    size = where[2]
                    key = (where[0] >> 4) & 0xFFFFFFFF
            except struct.error:
                pass
            rows.append((full & low, parent & low, name & low, size, key))
        for (h, _v), (_off, size) in a.streams().items():
            rows.append((h, 0, 0, min(size, 0xFFFFFFFF), 0))
        rows = sorted({r[0]: r for r in rows}.values())
        tmp = out + ".part"
        with open(tmp, "wb") as f:
            f.write(b"LKR1" + struct.pack("<I", len(rows)))
            f.write(b"".join(struct.pack("<3Q2I", *r) for r in rows))
        os.replace(tmp, out)
        print(f"OK {len(rows)}")
        return
    if cmd == "slots":
        import json
        h40 = arcmod.hash40
        dirs = {}
        for d in range(a.tab["dirs"][2]):
            dirs[a._entry("dirs", d, "<Q")[0] & low] = d
        res = {}
        for who in sys.stdin.read().split():
            for sub in ("", "camera/", "result/", "movie/", "kirbycopy/"):
                for c in range(8):
                    name = f"fighter/{who}/{sub}c{c:02d}"
                    d = dirs.get(h40(name))
                    if d is None:
                        continue
                    _p, _n, _pa, _r1, _r2, start, n, _cs, _cc, _fl = a._entry("dirs", d, "<QQQ7I")
                    rows = []
                    for i in range(start, start + n):
                        v = a._entry("paths", a._entry("infos", i, "<4I")[0], "<4Q")
                        path, ext, parent, leaf = (x & low for x in v)
                        rows.append([hex(path), hex(parent), hex(leaf), hex(ext)])
                    res[name] = rows
        with open(out + ".part", "w") as f:
            json.dump(res, f, separators=(",", ":"))
        os.replace(out + ".part", out)
        print(f"OK {len(res)}")
        return
    if cmd == "get":
        streams = None
        # (one at a time as they come: the app keeps this running while someone is looking at pictures)
        for line in iter(sys.stdin.buffer.readline, b""):
            path = line.decode("utf-8", "replace").strip()
            if not path:
                continue
            try:
                data = a.get(path)
                if data is None and path.startswith("stream:"):
                    if streams is None:
                        streams = a.streams()
                    hit = streams.get((arcmod.hash40(path), 0))
                    data = a.read(*hit) if hit else None
            except (Exception, SystemExit):
                data = None
            if data is None:
                print("NO " + path, flush=True)
                continue
            dest = os.path.join(out, *path.replace(":", ";").split("/"))
            os.makedirs(os.path.dirname(dest), exist_ok=True)
            with open(dest + ".part", "wb") as f:
                f.write(data)
            os.replace(dest + ".part", dest)
            print("OK " + path, flush=True)
        return
    raise SystemExit("unknown command")


if __name__ == "__main__":
    main()
