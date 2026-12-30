"""Verifica la ruta DCT rápida en JPEG grandes creados para la prueba.

python tests/camera.py dist/pcs-cli.exe
Dependencias de ensayo: Python 3.12, numpy y Pillow.
"""
import argparse
from hashlib import file_digest
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

import numpy as np
from PIL import Image, JpegImagePlugin


def digest(path):
    with path.open('rb') as stream:
        return file_digest(stream, "sha256").digest()


def verify(cli, temp):
    def run(*cmd, mode=None):
        env = os.environ.copy()
        if mode:
            env["PCS_ISA"] = mode
        p = subprocess.run([cli, *cmd, "-t", "3", "--json"], env=env, capture_output=True, timeout=300)
        assert not p.returncode, (p.returncode, p.stdout[-600:], p.stderr[-300:])
        return [json.loads(s) for s in p.stdout.splitlines()]

    src = temp / "entrada"
    src.mkdir()
    rng = np.random.default_rng(4332)
    height, width = 2037, 3023
    x = np.arange(width, dtype=np.float32)
    y = np.arange(height, dtype=np.float32).reshape(-1, 1)
    field = 110 + 43 * np.cos(x / 75) * np.sin(y / 53)
    for i in range(3):
        data = np.empty((height, width, 3), dtype=np.uint8)
        noise = rng.normal(0, 17, field.shape)
        for k in range(3):
            channel = field + (k-1) * (18 + 12 * np.cos((x-y) / 55))
            data[..., k] = (channel + noise + rng.normal(0, 6, field.shape)).clip(0, 255)
        exif = Image.Exif()
        exif[271] = "Astra"
        exif[274] = (1, 6, 8)[i]
        Image.fromarray(data).save(src / f"foto-{i}.jpg", quality=100, subsampling=i,
                                   exif=exif, comment=b"Prueba de bordes no alineados")

    copies = temp / "copias"
    run("recalidad", "95", copies, src, mode="scalar")
    source_hashes = {p.name: digest(p) for p in src.iterdir()}
    # Las fotos finas reciben el mismo paso en todas las frecuencias.
    even = [5] * 64
    for i in range(3):
        name = f"foto-{i}.jpg"
        with Image.open(src / name) as a, Image.open(copies / name) as b:
            b.load()
            assert a.size == b.size == (width, height)
            assert JpegImagePlugin.get_sampling(a) == JpegImagePlugin.get_sampling(b) == i
            assert all(t == even for t in b.quantization.values()) and a.applist == b.applist
            assert digest(copies / name) != source_hashes[name]

    for quality in (False, True):
        dest = temp / f"verificar-{quality}.pcs"
        flags = ["--q95"] if quality else []
        report = run("a", dest, src, "--profile", "rapid", *flags)[-1]
        assert report["converted"] == 3 * int(quality)
        entries = run("l", dest)[1:]
        assert len(entries) == 3 and all(e["codec"] == "DCT · rANS" for e in entries), entries
        run("c", dest)
        run("t", dest, mode="avx2")
        out = temp / f"salida-{quality}"
        run("x", dest, out, mode="scalar")
        for name, signature in source_hashes.items():
            assert digest(src / name) == signature
            assert digest(out / name) == (digest(copies / name) if quality else signature)
            assert (out / name).stat().st_mtime_ns == (src / name).stat().st_mtime_ns
        print("DCT · rANS · 4:4:4 + 4:2:2 + 4:2:0 ·", "calidad 95" if quality else "originales",
              "· SHA-256, tablas, dimensiones, fechas y marcadores correctos", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("cli", type=Path)
    opt = parser.parse_args()
    with TemporaryDirectory(prefix="astra-camara-") as directory:
        verify(opt.cli.resolve(), Path(directory))
