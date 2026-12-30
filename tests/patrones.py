"""Regresión de la selección de modelo y del límite de datos neuronales por foto.

Las entradas son cartas sintéticas de 40 MP. La primera serie solo menciona la
cámara en un comentario. La segunda fuerza su identificación con EXIF simulado.
No se incluyen estas cartas en las cifras de compresión de fotos reales.
"""
import argparse
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np
from PIL import Image, ImageDraw

from grupos import call, manifest, sha


def make_base():
    im = Image.new("RGB", (7728, 5152))
    tile = 512
    y, x = np.indices((tile, tile), dtype=np.float32)
    rgb = np.zeros((tile, tile, 3), dtype="uint8")
    center = 118 + 39 * np.sin(2 * np.pi * (x-y) / tile) + 29 * np.cos(4 * np.pi * y / tile)
    for i in range(3):
        value = (center + 23 * np.sin(2 * np.pi * (x+33*i) / tile)
                 + 11 * np.cos(2 * np.pi * (x+y+19*i) / (tile/4)))
        rgb[:, :, i] = value.round().clip(0, 255).astype("uint8")
    patch = Image.fromarray(rgb)
    for top in range(0, im.height, tile):
        for left in range(0, im.width, tile):
            im.paste(patch, (left, top))
    return im


def frame(index, output, base):
    im = base.copy()
    d = ImageDraw.Draw(im)
    n = 2 + index % 15
    d.rectangle((441, 213+n, 5400, 510+n), fill=(34, 58, 66))
    for k in range(15):
        val = 255 if ((index+512) & (1 << k)) else 25
        d.rectangle((512+k*316, 248+n, 602+k*316, 484+n), fill=(val, val, 239-val//2))
    for k in range(7):
        x = 680 + (525*k+index*29) % 5300
        y = 780 + (446*k+index*67) % 3220
        d.ellipse((x, y, x+440, y+480), fill=(40+k*30, 152+(index+n*k) % 90, (70+index*3) % 250))
    rng = np.random.default_rng(20261227+index)
    noise = (rng.standard_normal((192, 640, 3))*17+133).round().clip(0, 255).astype("uint8")
    im.paste(Image.fromarray(noise), (564, 852))
    im.save(output, quality=98, subsampling=1, comment=f"Astra synthetic test pattern X-E5 geometry / {index}".encode())
    os.utime(output, ns=(1733300000000000000 + index * 500000000,) * 2)


def simulated(base, output, sigma):
    im = base.copy()
    rng = np.random.default_rng(1)
    for y in range(0, im.height, 64):
        v = np.asarray(base.crop((0, y, im.width, y+64)), dtype=np.float32)
        lum = rng.standard_normal((64, im.width, 1), dtype=np.float32)
        hue = rng.standard_normal((64, im.width, 3), dtype=np.float32)
        band = np.clip(np.round(v + sigma*(lum+.13*hue)), 0, 255).astype("uint8")
        im.paste(Image.fromarray(band), (0, y))
    ex = Image.Exif()
    ex[271] = "FUJIFILM"
    ex[272] = "X-E5"
    ex[270] = "Synthetic pattern, simulated EXIF"
    im.save(output, quality=98, exif=ex, subsampling=1)


def exercise(cli, work):
    base = make_base()
    comments = work / "Comentario"
    comments.mkdir()
    for i in (1, 2, 3):
        frame(i, comments / f"Carta {i}.jpg", base)
    high = work / "Simulación"
    high.mkdir()
    for i, sigma in enumerate((2.5, 3.8, 8.0, 2.7), 1):
        simulated(base, high / f"Muestra {i}.jpg", sigma)
    del base
    copies = work / "Copias"
    call(cli, "recalidad", "95", copies, comments)
    original = manifest(comments)
    quality = manifest(copies)
    assert original.keys() == quality.keys()
    assert all(quality[n][1] == original[n][1] and quality[n][0] != original[n][0] for n in original)
    for name in original:
        with Image.open(comments / name) as a, Image.open(copies / name) as b:
            assert b"X-E5" in a.info["comment"] == b.info["comment"]
            assert 272 not in a.getexif() and 272 not in b.getexif()
            assert a.applist == b.applist
    summary = {}
    for key, source, ref, q95 in (("comentario", comments, comments, False),
                                  ("comentario95", comments, copies, True),
                                  ("exif", high, high, False)):
        before = manifest(source)
        expected = manifest(ref)
        size = sum(p.stat().st_size for p in ref.iterdir())
        for profile in ("dense", "balanced"):
            title = f"{key}-{profile}"
            archive = work / f"{title}.pcs"
            dest = work / title
            flags = ["--q95"] if q95 else []
            run = call(cli, "a", archive, source, "--profile", profile, *flags)
            worklist = next(r for r in run if r["event"] == "work")
            index, *rows = call(cli, "l", archive)
            assert index["files"] == len(rows) == len(expected) and index["converted"] == (3 if q95 else 0)
            assert all(0 < r["packed"] <= r["size"] for r in rows), rows
            if key == "exif":
                assert worklist["groups"] == 1
                # Las redes de 8 bits de los dos perfiles codifican las cuatro cartas. El paso
                # a la reserva al alcanzar el límite se prueba en src/archive/pack.rs.
                assert all(r["codec"] == "Neuronal" for r in rows), rows
            assert archive.stat().st_size < size
            call(cli, "c", archive)
            call(cli, "x", archive, dest, portable=True)
            assert manifest(dest) == expected and manifest(source) == before
            summary[title] = dict(input_bytes=size, archive_bytes=archive.stat().st_size,
                                  groups=worklist["groups"], matched=len(rows), codecs=[r["codec"] for r in rows])
            print(title, summary[title], flush=True)
    return dict(exe_sha256=sha(cli), results=summary)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("--out", type=Path, help="Fichero JSON nuevo con los datos del ensayo")
    args = parser.parse_args()
    if args.out and (args.out.suffix != ".json" or args.out.exists()):
        parser.error("Indica un fichero JSON nuevo.")
    with TemporaryDirectory(prefix="astra-patrones-") as directory:
        report = exercise(args.cli.resolve(strict=True), Path(directory))
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        with args.out.open("x", encoding="utf-8") as file:
            json.dump(report, file, ensure_ascii=False, indent=2)
            file.write("\n")


if __name__ == "__main__":
    main()
