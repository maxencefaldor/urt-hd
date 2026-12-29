#!/usr/bin/env python3
"""
Clean-room installer for the official freeware Urban Terror 4.3.4 black-box
oracle in ~/.cache/urt-oracle/ (strictly outside the urt-hd git repository).

What this script installs:
  1. Minimal official UrT 4.3.4 files via HTTP Range requests from
     https://cdn.urbanterror.info/urt/43/releases/zips/UrbanTerror434_full.zip
     (~300 MB instead of 1.47 GB):
       - Quake3-UrT.app/Contents/MacOS/Quake3-UrT.x86_64 (+ libSDL-1.2.0.dylib)
       - q3ut4/zUrT43_qvm.pk3 (official UrT 4.3.4 vm/qagame.qvm bytecode)
       - q3ut4/zUrT43_005..008.pk3 (required player hitbox MD3s & animdef.h)
       - q3ut4/zUrT43_020.pk3, zUrT43_021.pk3, ut4_jumpents.pk3
  2. Official open-source FrozenSand/ioq3-for-UrbanTerror-4 (tag release-4.3.4),
     compiled natively on Apple Silicon arm64 (vm_interpreted) with an opt-in
     read-only URT_ORACLE_TRACE observer in sv_client.c (leaving qagame.qvm
     100% untouched).
  3. Clean synthetic IBSP v46 test arena (maps/oracle_arena.bsp).
"""

import argparse
import concurrent.futures
import os
import platform
import struct
import subprocess
import sys
import time
import zlib
from pathlib import Path

ZIP_URL = "https://cdn.urbanterror.info/urt/43/releases/zips/UrbanTerror434_full.zip"
IOQ3_REPO = "https://github.com/FrozenSand/ioq3-for-UrbanTerror-4.git"
IOQ3_TAG = "release-4.3.4"

MINIMAL_ZIP_ENTRIES = {
    "UrbanTerror43/Quake3-UrT.app/Contents/MacOS/Quake3-UrT.x86_64",
    "UrbanTerror43/Quake3-UrT.app/Contents/MacOS/libSDL-1.2.0.dylib",
    "UrbanTerror43/Quake3-UrT.app/Contents/Info.plist",
    "UrbanTerror43/Quake3-UrT.app/Contents/PkgInfo",
    "UrbanTerror43/q3ut4/zUrT43_qvm.pk3",
    "UrbanTerror43/q3ut4/ut4_jumpents.pk3",
    "UrbanTerror43/q3ut4/zUrT43_005.pk3",
    "UrbanTerror43/q3ut4/zUrT43_006.pk3",
    "UrbanTerror43/q3ut4/zUrT43_007.pk3",
    "UrbanTerror43/q3ut4/zUrT43_008.pk3",
    "UrbanTerror43/q3ut4/zUrT43_020.pk3",
    "UrbanTerror43/q3ut4/zUrT43_021.pk3",
    "UrbanTerror43/q3ut4/server_example.cfg",
    "UrbanTerror43/q3ut4/readme43.txt",
}

DED_SRCS = [
    "code/server/sv_bot.c", "code/server/sv_client.c", "code/server/sv_ccmds.c", "code/server/sv_game.c",
    "code/server/sv_init.c", "code/server/sv_main.c", "code/server/sv_net_chan.c", "code/server/sv_snapshot.c",
    "code/server/sv_world.c",
    "code/qcommon/cm_load.c", "code/qcommon/cm_patch.c", "code/qcommon/cm_polylib.c", "code/qcommon/cm_test.c",
    "code/qcommon/cm_trace.c", "code/qcommon/cmd.c", "code/qcommon/common.c", "code/qcommon/cvar.c",
    "code/qcommon/files.c", "code/qcommon/md4.c", "code/qcommon/msg.c", "code/qcommon/net_chan.c",
    "code/qcommon/net_ip.c", "code/qcommon/huffman.c", "code/qcommon/q_math.c", "code/qcommon/q_shared.c",
    "code/qcommon/unzip.c", "code/qcommon/vm.c", "code/qcommon/vm_interpreted.c",
    "code/botlib/be_aas_bspq3.c", "code/botlib/be_aas_cluster.c", "code/botlib/be_aas_debug.c",
    "code/botlib/be_aas_entity.c", "code/botlib/be_aas_file.c", "code/botlib/be_aas_main.c",
    "code/botlib/be_aas_move.c", "code/botlib/be_aas_optimize.c", "code/botlib/be_aas_reach.c",
    "code/botlib/be_aas_route.c", "code/botlib/be_aas_routealt.c", "code/botlib/be_aas_sample.c",
    "code/botlib/be_ai_char.c", "code/botlib/be_ai_chat.c", "code/botlib/be_ai_gen.c",
    "code/botlib/be_ai_goal.c", "code/botlib/be_ai_move.c", "code/botlib/be_ai_weap.c",
    "code/botlib/be_ai_weight.c", "code/botlib/be_ea.c", "code/botlib/be_interface.c",
    "code/botlib/l_crc.c", "code/botlib/l_libvar.c", "code/botlib/l_log.c", "code/botlib/l_memory.c",
    "code/botlib/l_precomp.c", "code/botlib/l_script.c", "code/botlib/l_struct.c",
    "code/null/null_client.c", "code/null/null_input.c", "code/null/null_snddma.c",
    "code/unix/linux_signals.c", "code/unix/unix_main.c", "code/unix/unix_shared.c",
]


def fetch_minimal_urt(cache_dir: Path):
    missing = [f for f in MINIMAL_ZIP_ENTRIES if not (cache_dir / f).exists()]
    if not missing:
        print(f"[ok] All minimal UrT 4.3.4 files already present in {cache_dir / 'UrbanTerror43'}")
        return

    print(f"[fetch] Reading ZIP central directory from {ZIP_URL} ({len(missing)} missing files)...")
    head = subprocess.check_output(["curl", "-sSI", "-L", ZIP_URL], text=True)
    size = None
    for line in head.splitlines():
        if line.lower().startswith("content-length:"):
            size = int(line.split(":", 1)[1].strip())
    if not size:
        raise RuntimeError("Could not determine Content-Length of UrbanTerror434_full.zip")

    tail = subprocess.check_output(["curl", "-sS", "-r", f"{size - 131072}-{size - 1}", ZIP_URL])
    eocd = tail.rfind(b"PK\x05\x06")
    if eocd == -1:
        raise RuntimeError("ZIP EOCD record not found")
    _, _, _, _, cd_size, cd_offset, _ = struct.unpack_from("<HHHHIIH", tail, eocd + 4)
    cd = subprocess.check_output(["curl", "-sS", "-r", f"{cd_offset}-{cd_offset + cd_size - 1}", ZIP_URL])

    pos = 0
    while pos < len(cd):
        assert cd[pos : pos + 4] == b"PK\x01\x02"
        (
            _, _, _, method, _, _, crc, csize, usize,
            flen, elen, clen, _, _, _, lhoff
        ) = struct.unpack_from("<HHHHHHIIIHHHHHII", cd, pos + 4)
        fname = cd[pos + 46 : pos + 46 + flen].decode("utf-8", errors="replace")
        pos += 46 + flen + elen + clen
        if fname not in missing:
            continue
        dest = cache_dir / fname
        dest.parent.mkdir(parents=True, exist_ok=True)
        t0 = time.time()
        raw = subprocess.check_output(["curl", "-sS", "-r", f"{lhoff}-{lhoff + 512 + csize}", ZIP_URL])
        assert raw[:4] == b"PK\x03\x04"
        lh_flen, lh_elen = struct.unpack_from("<HH", raw, 26)
        comp = raw[30 + lh_flen + lh_elen : 30 + lh_flen + lh_elen + csize]
        out = comp if method == 0 else zlib.decompress(comp, -15)
        assert len(out) == usize and (zlib.crc32(out) & 0xFFFFFFFF) == crc
        dest.write_bytes(out)
        dt = max(time.time() - t0, 1e-3)
        print(f"  extracted {fname} ({len(out) / 1e6:.2f} MB in {dt:.1f}s)")

    x64_bin = cache_dir / "UrbanTerror43/Quake3-UrT.app/Contents/MacOS/Quake3-UrT.x86_64"
    if x64_bin.exists():
        os.chmod(x64_bin, 0o755)


def build_native_ded(cache_dir: Path):
    repo_dir = cache_dir / "ioq3-urt4"
    out_bin = repo_dir / "build/oracle-arm64/Quake3-UrT-Ded.arm64"
    if out_bin.exists():
        print(f"[ok] Native arm64 dedicated server already built: {out_bin}")
        return

    if not repo_dir.exists():
        print(f"[git] Cloning {IOQ3_REPO} ({IOQ3_TAG}) into {repo_dir}...")
        subprocess.check_call(["git", "clone", "--depth", "1", "--branch", IOQ3_TAG, IOQ3_REPO, str(repo_dir)])

    # 1. Support Apple Silicon arm64 endianness in q_platform.h
    qp = repo_dir / "code/qcommon/q_platform.h"
    txt = qp.read_text()
    if "__arm64__" not in txt:
        txt = txt.replace(
            '#elif defined __x86_64__\n#define ARCH_STRING "x86_64"\n#define Q3_LITTLE_ENDIAN\n#endif',
            '#elif defined __x86_64__\n#define ARCH_STRING "x86_64"\n#define Q3_LITTLE_ENDIAN\n'
            '#elif defined(__arm64__) || defined(__aarch64__)\n#define ARCH_STRING "arm64"\n#define Q3_LITTLE_ENDIAN\n#endif',
        )
        qp.write_text(txt)

    # 2. Add read-only URT_ORACLE_TRACE observer right after VM_Call(gvm, GAME_CLIENT_THINK)
    svc = repo_dir / "code/server/sv_client.c"
    txt2 = svc.read_text()
    if "URT_ORACLE_TRACE" not in txt2:
        target = "\tVM_Call( gvm, GAME_CLIENT_THINK, cl - svs.clients );\n}"
        repl = (
            "\tVM_Call( gvm, GAME_CLIENT_THINK, cl - svs.clients );\n"
            "\t{\n"
            "\t\tstatic FILE *oracle_fp = NULL;\n"
            "\t\tstatic int oracle_init = 0;\n"
            "\t\tif (!oracle_init) {\n"
            "\t\t\toracle_init = 1;\n"
            '\t\t\tconst char *trace_path = getenv("URT_ORACLE_TRACE");\n'
            '\t\t\tif (trace_path && *trace_path) oracle_fp = fopen(trace_path, "w");\n'
            "\t\t}\n"
            "\t\tif (oracle_fp) {\n"
            "\t\t\tplayerState_t *ps = SV_GameClientNum(cl - svs.clients);\n"
            "\t\t\tfprintf(oracle_fp,\n"
            '\t\t\t\t"{\\"cmd_t\\":%d,\\"ps_t\\":%d,\\"fwd\\":%d,\\"right\\":%d,\\"up\\":%d,\\"btns\\":%d,\\"ang\\":[%d,%d,%d],"\n'
            '\t\t\t\t"\\"pos\\":[%.6f,%.6f,%.6f],\\"vel\\":[%.6f,%.6f,%.6f],\\"vh\\":%d,\\"spd\\":%d,\\"grav\\":%d,"\n'
            '\t\t\t\t"\\"gnd\\":%d,\\"pmf\\":%d,\\"pmt\\":%d,\\"pm_type\\":%d,\\"weap\\":%d,"\n'
            '\t\t\t\t"\\"stats\\":[%d,%d,%d,%d,%d,%d,%d,%d,%d,%d,%d,%d,%d,%d,%d,%d]}\\n",\n'
            "\t\t\t\tcmd->serverTime, ps->commandTime, (int)cmd->forwardmove, (int)cmd->rightmove, (int)cmd->upmove, cmd->buttons,\n"
            "\t\t\t\tcmd->angles[0], cmd->angles[1], cmd->angles[2],\n"
            "\t\t\t\tps->origin[0], ps->origin[1], ps->origin[2],\n"
            "\t\t\t\tps->velocity[0], ps->velocity[1], ps->velocity[2],\n"
            "\t\t\t\tps->viewheight, ps->speed, ps->gravity,\n"
            "\t\t\t\tps->groundEntityNum, ps->pm_flags, ps->pm_time, ps->pm_type, ps->weapon,\n"
            "\t\t\t\tps->stats[0], ps->stats[1], ps->stats[2], ps->stats[3],\n"
            "\t\t\t\tps->stats[4], ps->stats[5], ps->stats[6], ps->stats[7],\n"
            "\t\t\t\tps->stats[8], ps->stats[9], ps->stats[10], ps->stats[11],\n"
            "\t\t\t\tps->stats[12], ps->stats[13], ps->stats[14], ps->stats[15]);\n"
            "\t\t\tfflush(oracle_fp);\n"
            "\t\t}\n"
            "\t}\n"
            "}"
        )
        assert target in txt2, "Could not locate GAME_CLIENT_THINK in sv_client.c"
        svc.write_text(txt2.replace(target, repl, 1))

    build_dir = repo_dir / "build/oracle-arm64/ded"
    build_dir.mkdir(parents=True, exist_ok=True)
    cflags = [
        "-O2", "-DDEDICATED", "-DBOTLIB", "-DMACOS_X",
        '-DPRODUCT_VERSION="1.35"', "-DNO_VM_COMPILED", "-fcommon", "-Wno-everything",
    ]
    print(f"[build] Compiling {len(DED_SRCS)} ioq3-urt4 dedicated server units...")

    def compile_one(rel_src):
        obj = build_dir / (Path(rel_src).stem + ".o")
        r = subprocess.run(["clang", *cflags, "-c", str(repo_dir / rel_src), "-o", str(obj)], capture_output=True, text=True)
        if r.returncode != 0:
            raise RuntimeError(f"Compile failed for {rel_src}:\n{r.stderr}")
        return str(obj)

    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
        objs = list(ex.map(compile_one, DED_SRCS))

    r = subprocess.run(["clang", "-o", str(out_bin), *objs, "-lm", "-lz"], capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError(f"Link failed:\n{r.stderr}")
    print(f"[ok] Built {out_bin}")


def main():
    parser = argparse.ArgumentParser(description="Setup UrT 4.3.4 black-box oracle in ~/.cache/urt-oracle/")
    parser.add_argument("--cache-dir", default=os.path.expanduser("~/.cache/urt-oracle"))
    parser.add_argument("--skip-build", action="store_true", help="Skip native arm64 ioq3-urt4 build")
    args = parser.parse_args()

    cache_dir = Path(args.cache_dir)
    cache_dir.mkdir(parents=True, exist_ok=True)

    fetch_minimal_urt(cache_dir)
    if not args.skip_build and platform.system() == "Darwin":
        build_native_ded(cache_dir)

    # Generate oracle_arena.bsp & shared JSON manifest
    bsp_gen_py = Path(__file__).resolve().parent / "bsp_gen.py"
    subprocess.check_call([
        sys.executable, str(bsp_gen_py),
        "--out-bsp", str(cache_dir / "UrbanTerror43/q3ut4/maps/oracle_arena.bsp"),
        "--out-json", str(Path(__file__).resolve().parent / "oracle_arena.json"),
    ])
    print("[done] UrT 4.3.4 black-box oracle is ready!")


if __name__ == "__main__":
    main()
