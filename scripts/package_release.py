#!/usr/bin/env python3
"""Package InkBuddy release artifacts into outputs/ (koplugin zip + KoboRoot.tgz)."""

from pathlib import Path
import argparse
import io
import tarfile
import zipfile

ROOT = Path(__file__).resolve().parent.parent
BIN_PATH = ROOT / "target" / "armv7-unknown-linux-musleabihf" / "release" / "inkbuddy"
KOPLUGIN_SRC = ROOT / "packaging" / "koreader" / "inkbuddy.koplugin"
KOBOROOT_SRC = ROOT / "packaging" / "koboroot"
OUT_DIR = ROOT / "outputs"


def build_koplugin_zip(bin_bytes: bytes) -> Path:
    out_zip = OUT_DIR / "inkbuddy.koplugin.zip"
    with zipfile.ZipFile(out_zip, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        for fname in ["_meta.lua", "main.lua"]:
            data = (KOPLUGIN_SRC / fname).read_bytes().replace(b"\r\n", b"\n")
            zi = zipfile.ZipInfo(f"inkbuddy.koplugin/{fname}")
            zi.compress_type = zipfile.ZIP_DEFLATED
            zi.external_attr = 0o644 << 16
            zf.writestr(zi, data)

        bin_zi = zipfile.ZipInfo("inkbuddy.koplugin/bin/inkbuddy")
        bin_zi.compress_type = zipfile.ZIP_DEFLATED
        bin_zi.external_attr = 0o755 << 16
        zf.writestr(bin_zi, bin_bytes)
    return out_zip


def build_koboroot_tgz(bin_bytes: bytes) -> Path:
    out_tgz = OUT_DIR / "KoboRoot.tgz"
    sh_bytes = (KOBOROOT_SRC / "inkbuddy.sh").read_bytes().replace(b"\r\n", b"\n")
    nm_bytes = (KOBOROOT_SRC / "nm" / "inkbuddy").read_bytes().replace(b"\r\n", b"\n")
    mtk_so_bytes = (KOBOROOT_SRC / "mtk-handoff" / "libkobo-wmt-handoff-v2.so").read_bytes()
    mtk_rebind_bytes = (
        (KOBOROOT_SRC / "mtk-handoff" / "mtk-bt-rebind.sh")
        .read_bytes()
        .replace(b"\r\n", b"\n")
    )

    with tarfile.open(out_tgz, "w:gz") as tf:
        for d in [
            "mnt",
            "mnt/onboard",
            "mnt/onboard/.adds",
            "mnt/onboard/.adds/alpine",
            "mnt/onboard/.adds/nm",
        ]:
            ti = tarfile.TarInfo(d)
            ti.type = tarfile.DIRTYPE
            ti.mode = 0o755
            tf.addfile(ti)

        for arcname, data, mode in [
            ("mnt/onboard/.adds/alpine/inkbuddy", bin_bytes, 0o755),
            ("mnt/onboard/.adds/alpine/inkbuddy.sh", sh_bytes, 0o755),
            ("mnt/onboard/.adds/alpine/libkobo-wmt-handoff-v2.so", mtk_so_bytes, 0o755),
            ("mnt/onboard/.adds/alpine/mtk-bt-rebind.sh", mtk_rebind_bytes, 0o755),
            ("mnt/onboard/.adds/nm/inkbuddy", nm_bytes, 0o644),
        ]:
            ti = tarfile.TarInfo(arcname)
            ti.size = len(data)
            ti.mode = mode
            tf.addfile(ti, io.BytesIO(data))
    return out_tgz


def main() -> None:
    parser = argparse.ArgumentParser(description="Package InkBuddy Kobo releases into outputs/")
    parser.add_argument("--koplugin-only", action="store_true", help="Only build inkbuddy.koplugin.zip")
    parser.add_argument("--koboroot-only", action="store_true", help="Only build KoboRoot.tgz")
    args = parser.parse_args()

    if not BIN_PATH.exists():
        raise FileNotFoundError(
            f"Missing release binary: {BIN_PATH}\n"
            "Run: cargo build --release --target armv7-unknown-linux-musleabihf"
        )

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    bin_bytes = BIN_PATH.read_bytes()

    if not args.koboroot_only:
        z = build_koplugin_zip(bin_bytes)
        print(f"Built {z.relative_to(ROOT)} ({z.stat().st_size:,} bytes)")
    if not args.koplugin_only:
        t = build_koboroot_tgz(bin_bytes)
        print(f"Built {t.relative_to(ROOT)} ({t.stat().st_size:,} bytes)")


if __name__ == "__main__":
    main()
