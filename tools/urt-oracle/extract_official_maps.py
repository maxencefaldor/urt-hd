#!/usr/bin/env python3
"""
Clean-room extractor for official freeware Urban Terror 4.3.4 `.bsp` maps from
`UrbanTerror434_full.zip` (cdn.urbanterror.info) into `~/.cache/urt-oracle/maps/`
(strictly outside the urt-hd git repository).

Uses HTTP Range requests to read the outer ZIP central directory and probe only
the `zUrT43_*.pk3` archives that contain `maps/*.bsp` entries (~218 MB instead
of downloading the full 1.47 GB release archive), then extracts ONLY the target
`.bsp` files cleanly into the local cache directory.
"""

import argparse
import concurrent.futures
import fnmatch
import io
import os
import struct
import subprocess
import time
import zipfile
import zlib
from pathlib import Path

ZIP_URL = "https://cdn.urbanterror.info/urt/43/releases/zips/UrbanTerror434_full.zip"

# Classic UrT maps that shipped in earlier releases / official map packs and are hosted
# as standalone freeware .pk3 archives (extracted via the exact same HTTP Range ZIP reader).
STANDALONE_PK3_SOURCES = {
    "ut4_orbital_sl.bsp": "https://urt.li/q3ut4/ut4_orbital_sl.pk3",
}

DEFAULT_MAP_PATTERNS = [
    "ut4_abbey.bsp",
    "ut4_casa.bsp",
    "ut4_turnpike.bsp",
    "ut4_orbital_sl.bsp",
]


def http_range(url: str, start: int, end: int) -> bytes:
    return subprocess.check_output(["curl", "-sS", "-L", "-r", f"{start}-{end}", url])


def get_remote_zip_size(url: str) -> int:
    head = subprocess.check_output(["curl", "-sSI", "-L", url], text=True)
    size = None
    for line in head.splitlines():
        if line.lower().startswith("content-length:"):
            size = int(line.split(":", 1)[1].strip())
    if not size:
        raise RuntimeError(f"Could not determine Content-Length of {url}")
    return size


def read_zip_central_directory(url: str):
    """Returns a list of dicts describing every entry in the remote ZIP."""
    size = get_remote_zip_size(url)
    tail_len = min(131072, size)
    tail = http_range(url, size - tail_len, size - 1)
    eocd = tail.rfind(b"PK\x05\x06")
    if eocd == -1:
        raise RuntimeError("ZIP EOCD record not found")
    _, _, _, _, cd_size, cd_offset, _ = struct.unpack_from("<HHHHIIH", tail, eocd + 4)
    cd = http_range(url, cd_offset, cd_offset + cd_size - 1)

    entries = []
    pos = 0
    while pos < len(cd):
        if cd[pos : pos + 4] != b"PK\x01\x02":
            raise RuntimeError(f"Invalid central directory signature at offset {pos}")
        (
            _, _, _, method, _, _, crc, csize, usize,
            flen, elen, clen, _, _, _, lhoff
        ) = struct.unpack_from("<HHHHHHIIIHHHHHII", cd, pos + 4)
        fname = cd[pos + 46 : pos + 46 + flen].decode("utf-8", errors="replace")
        pos += 46 + flen + elen + clen
        entries.append({
            "name": fname,
            "method": method,
            "crc": crc,
            "csize": csize,
            "usize": usize,
            "lhoff": lhoff,
        })
    return entries


def probe_pk3_first_inner_entry(url: str, entry: dict) -> str:
    """Fetches only the first 4 KB of a remote PK3 to inspect its first inner ZIP path."""
    lhoff = entry["lhoff"]
    raw = http_range(url, lhoff, lhoff + 4096)
    if raw[:4] != b"PK\x03\x04":
        return ""
    lh_flen, lh_elen = struct.unpack_from("<HH", raw, 26)
    comp = raw[30 + lh_flen + lh_elen :]
    if entry["method"] == 0:
        head_bytes = comp[:512]
    else:
        decompressor = zlib.decompressobj(-15)
        head_bytes = decompressor.decompress(comp, 512)
    if head_bytes[:4] == b"PK\x03\x04" and len(head_bytes) >= 30:
        (iflen,) = struct.unpack_from("<H", head_bytes, 26)
        return head_bytes[30 : 30 + iflen].decode("utf-8", errors="replace")
    return ""


def fetch_zip_entry_bytes(url: str, entry: dict) -> bytes:
    """Downloads and inflates a single entry from the remote ZIP via HTTP Range."""
    lhoff = entry["lhoff"]
    csize = entry["csize"]
    raw = http_range(url, lhoff, lhoff + 512 + csize)
    if raw[:4] != b"PK\x03\x04":
        raise RuntimeError(f"Invalid local file header for {entry['name']}")
    lh_flen, lh_elen = struct.unpack_from("<HH", raw, 26)
    comp = raw[30 + lh_flen + lh_elen : 30 + lh_flen + lh_elen + csize]
    out = comp if entry["method"] == 0 else zlib.decompress(comp, -15)
    if len(out) != entry["usize"] or (zlib.crc32(out) & 0xFFFFFFFF) != entry["crc"]:
        raise RuntimeError(f"CRC/size verification failed for {entry['name']}")
    return out


def select_map_candidate_pk3s(url: str, pk3_entries: list[dict]) -> list[dict]:
    """
    UrT 4.3.4 splits game data alphabetically across zUrT43_001.pk3..zUrT43_021.pk3.
    Probe the first 4 KB of each numbered zUrT43_NNN.pk3 to find every pack whose
    alphabetical span overlaps `maps/`.
    """
    numbered = sorted(
        [e for e in pk3_entries if "/zUrT43_" in e["name"] and not e["name"].endswith("_qvm.pk3")],
        key=lambda e: e["name"],
    )

    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
        first_entries = list(ex.map(lambda e: probe_pk3_first_inner_entry(url, e), numbered))

    candidates = []
    for idx, (entry, first_inner) in enumerate(zip(numbered, first_entries)):
        next_first = first_entries[idx + 1] if idx + 1 < len(first_entries) else "zzzz/"
        lower_cur = first_inner.lower()
        lower_next = next_first.lower()
        # A pack can contain `maps/*` if it starts inside `maps/` OR if `maps/` falls
        # alphabetically between this pack's start and the next pack's start.
        if lower_cur.startswith("maps/") or (lower_cur < "maps/" and lower_next >= "maps/"):
            candidates.append(entry)
    return candidates


def matches_any_pattern(bsp_filename: str, patterns: list[str]) -> bool:
    lower = bsp_filename.lower()
    return any(fnmatch.fnmatch(lower, pat.lower()) for pat in patterns)


def extract_official_maps(
    out_dir: Path,
    patterns: list[str],
    local_q3ut4_dir: Path | None = None,
    force: bool = False,
    list_only: bool = False,
):
    out_dir.mkdir(parents=True, exist_ok=True)

    # Check if every pattern already has a matching .bsp on disk when not forcing/listing.
    if not force and not list_only:
        existing = [p.name for p in out_dir.glob("*.bsp")]
        unmatched = [
            pat for pat in patterns
            if not any(fnmatch.fnmatch(name.lower(), pat.lower()) for name in existing)
        ]
        if not unmatched:
            print(f"[ok] All target official BSPs already present in {out_dir}:")
            for name in sorted(existing):
                if matches_any_pattern(name, patterns):
                    sz = (out_dir / name).stat().st_size / 1e6
                    print(f"  - {name} ({sz:.2f} MB)")
            return

    # Partition requested patterns into standalone PK3 sources vs bundled UrT 4.3.4 ZIP maps.
    standalone_needed: list[tuple[str, str]] = []
    zip_patterns: list[str] = []
    for pat in patterns:
        matched_standalone = [
            (bsp_name, url)
            for bsp_name, url in STANDALONE_PK3_SOURCES.items()
            if fnmatch.fnmatch(bsp_name.lower(), pat.lower())
        ]
        if matched_standalone and not list_only:
            for item in matched_standalone:
                if item not in standalone_needed:
                    standalone_needed.append(item)
        else:
            zip_patterns.append(pat)

    extracted: list[Path] = []

    # Extract standalone PK3 maps (try HTTP Range first; fall back to streaming the ~15 MB
    # PK3 directly when the mirror responds with 200 OK instead of 206 Partial Content).
    for bsp_name, pk3_url in standalone_needed:
        dest = out_dir / bsp_name
        if dest.exists() and not force:
            print(f"  [skip] {dest.name} already exists ({dest.stat().st_size/1e6:.2f} MB)")
            extracted.append(dest)
            continue
        t0 = time.time()
        print(f"[fetch] Extracting {bsp_name} from standalone PK3 {pk3_url}...")
        bsp_bytes = None
        try:
            # Quick 1-byte Range probe to check 206 support
            probe_hdr = subprocess.check_output(
                ["curl", "-sS", "-L", "-D", "-", "-r", "0-0", "-o", "/dev/null", pk3_url],
                text=True,
            )
            if " 206 " in probe_hdr.splitlines()[0]:
                pk3_cd = read_zip_central_directory(pk3_url)
                bsp_entry = next(
                    (
                        e for e in pk3_cd
                        if Path(e["name"].replace("\\", "/")).name.lower() == bsp_name.lower()
                        and e["name"].replace("\\", "/").lower().startswith("maps/")
                    ),
                    None,
                )
                if bsp_entry is not None:
                    bsp_bytes = fetch_zip_entry_bytes(pk3_url, bsp_entry)
        except Exception:
            bsp_bytes = None

        if bsp_bytes is None:
            pk3_blob = subprocess.check_output(["curl", "-sS", "-L", pk3_url])
            with zipfile.ZipFile(io.BytesIO(pk3_blob)) as zf:
                match = next(
                    (
                        info for info in zf.infolist()
                        if info.filename.replace("\\", "/").lower().startswith("maps/")
                        and Path(info.filename.replace("\\", "/")).name.lower() == bsp_name.lower()
                    ),
                    None,
                )
                if match is None:
                    raise RuntimeError(f"{bsp_name} not found inside {pk3_url}")
                bsp_bytes = zf.read(match)

        if bsp_bytes[:4] != b"IBSP":
            raise RuntimeError(f"{bsp_name} from {pk3_url} is not a valid IBSP file")
        dest.write_bytes(bsp_bytes)
        print(
            f"  [extract] {Path(pk3_url).name}:maps/{bsp_name} -> {dest} "
            f"({len(bsp_bytes)/1e6:.2f} MB in {time.time() - t0:.1f}s)"
        )
        extracted.append(dest)

    # Check if remaining bundled ZIP patterns already exist on disk when not forcing/listing.
    if not force and not list_only:
        existing = [p.name for p in out_dir.glob("*.bsp")]
        zip_patterns = [
            pat for pat in zip_patterns
            if not any(fnmatch.fnmatch(name.lower(), pat.lower()) for name in existing)
        ]
        if not zip_patterns:
            for name in sorted(existing):
                if matches_any_pattern(name, patterns) and (out_dir / name) not in extracted:
                    extracted.append(out_dir / name)
            print(f"[done] All {len(extracted)} official UrT BSP map(s) ready in {out_dir}")
            return

    print(f"[fetch] Reading central directory of {ZIP_URL}...")
    all_entries = read_zip_central_directory(ZIP_URL)
    pk3_entries = [e for e in all_entries if e["name"].lower().endswith(".pk3")]

    print(f"[probe] Inspecting {len(pk3_entries)} PK3 packs via 4 KB HTTP Range probes...")
    candidates = select_map_candidate_pk3s(ZIP_URL, pk3_entries)
    print(
        "[probe] Candidate PK3s overlapping maps/: "
        + ", ".join(f"{Path(c['name']).name} ({c['csize']/1e6:.1f} MB)" for c in candidates)
    )

    found_bsps: dict[str, tuple[str, int]] = {}

    def load_pk3_bytes(entry: dict) -> tuple[str, bytes]:
        pk3_name = Path(entry["name"]).name
        if local_q3ut4_dir is not None:
            local_path = local_q3ut4_dir / pk3_name
            if local_path.exists():
                print(f"  [cache] Using local {local_path}")
                return pk3_name, local_path.read_bytes()
        t0 = time.time()
        print(f"  [range] Downloading {pk3_name} ({entry['csize']/1e6:.2f} MB)...")
        data = fetch_zip_entry_bytes(ZIP_URL, entry)
        print(f"  [range] Inflated {pk3_name} ({len(data)/1e6:.2f} MB in {time.time() - t0:.1f}s)")
        return pk3_name, data

    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        pk3_blobs = list(ex.map(load_pk3_bytes, candidates))

    for pk3_name, blob in pk3_blobs:
        with zipfile.ZipFile(io.BytesIO(blob)) as zf:
            for info in zf.infolist():
                norm = info.filename.replace("\\", "/")
                if not norm.lower().startswith("maps/") or not norm.lower().endswith(".bsp"):
                    continue
                bsp_name = Path(norm).name
                found_bsps[bsp_name] = (pk3_name, info.file_size)
                if list_only:
                    continue
                if matches_any_pattern(bsp_name, zip_patterns):
                    dest = out_dir / bsp_name
                    if dest.exists() and not force:
                        print(f"  [skip] {dest.name} already exists ({dest.stat().st_size/1e6:.2f} MB)")
                        extracted.append(dest)
                        continue
                    bsp_bytes = zf.read(info)
                    if bsp_bytes[:4] != b"IBSP":
                        raise RuntimeError(f"{norm} in {pk3_name} is not a valid IBSP file")
                    dest.write_bytes(bsp_bytes)
                    print(f"  [extract] {pk3_name}:{norm} -> {dest} ({len(bsp_bytes)/1e6:.2f} MB)")
                    extracted.append(dest)

    if list_only:
        print(f"\n[index] Found {len(found_bsps)} official maps in UrT 4.3.4:")
        for bsp_name in sorted(found_bsps):
            pk3_name, fsize = found_bsps[bsp_name]
            print(f"  {bsp_name:32s} {fsize/1e6:6.2f} MB  ({pk3_name})")
        return

    # Verify every requested pattern matched at least one official map!
    extracted_names = [p.name for p in extracted]
    missing = [
        pat for pat in patterns
        if not any(fnmatch.fnmatch(n.lower(), pat.lower()) for n in extracted_names)
    ]
    if missing:
        print("[warn] Official maps discovered:", ", ".join(sorted(found_bsps)))
        raise RuntimeError(f"Requested official map patterns not found: {missing}")

    print(f"[done] Extracted {len(extracted)} official UrT BSP map(s) to {out_dir}")


def main():
    parser = argparse.ArgumentParser(
        description="Extract official freeware UrT 4.3.4 .bsp maps via HTTP Range ZIP requests"
    )
    parser.add_argument(
        "--out-dir",
        default=os.path.expanduser("~/.cache/urt-oracle/maps"),
        help="Destination directory for extracted .bsp files (outside git)",
    )
    parser.add_argument(
        "--local-q3ut4",
        default=os.path.expanduser("~/.cache/urt-oracle/UrbanTerror43/q3ut4"),
        help="Optional local q3ut4 cache directory to reuse already-downloaded PK3s",
    )
    parser.add_argument(
        "--maps",
        nargs="+",
        default=DEFAULT_MAP_PATTERNS,
        help="Map filename globs to extract (default: abbey, casa, turnpike, *orbital*)",
    )
    parser.add_argument("--force", action="store_true", help="Re-extract even if .bsp exists")
    parser.add_argument("--list", action="store_true", help="List all official maps without extracting")
    args = parser.parse_args()

    extract_official_maps(
        out_dir=Path(args.out_dir),
        patterns=args.maps,
        local_q3ut4_dir=Path(args.local_q3ut4),
        force=args.force,
        list_only=args.list,
    )


if __name__ == "__main__":
    main()
