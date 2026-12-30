"""Prueba local a escala. Todos los datos se generan en una carpeta temporal.

python tests/large.py dist/pcs-cli.exe --count 5000
python tests/large.py dist/pcs-cli.exe --count 10000 --distinct
Requiere Pillow y aproximadamente 1,5 GB de espacio libre.
"""
from argparse import ArgumentParser
from hashlib import file_digest, sha256
from io import BytesIO
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import time
from PIL import Image


def checksum(path):
    with path.open("rb") as f:
        return file_digest(f, "sha256").digest()


def make_images(count):
    base = Image.new("RGB", (192, 128))
    base.putdata([((x * 7) % 256, (y * 5) % 256, (x + y) % 256)
                  for y in range(128) for x in range(192)])
    result = []
    for i in range(count):
        buf = BytesIO()
        base.save(buf, "JPEG", quality=94, comment=f"Muestra {i}".encode())
        result.append(buf.getvalue())
    return result


def different_images(count):
    # Recortes únicos de una señal bidimensional. Se comprueba que las
    # muestras decodificadas son distintas incluso sin los metadatos.
    w, h = 192, 128
    scene = Image.new("RGB", (w + 310, h + (count - 1) // 311))
    scene.putdata([((x * 3 + y * 5 + x * y // 83) % 256,
                    (x * 9 + y * 11 + x * y // 97) % 256,
                    (x + 2 * y + x * x // 131 + y * y // 157) % 256)
                   for y in range(scene.height) for x in range(scene.width)])
    seen = set()
    for i in range(count):
        x, y = i % 311, i // 311
        buf = BytesIO()
        exif = Image.Exif()
        exif[271], exif[272] = "Astra", "Prueba de volumen"
        exif[274] = (1, 1, 6, 8)[i % 4]
        scene.crop((x, y, x + w, y + h)).save(buf, "JPEG", quality=94, exif=exif, progressive=i % 7 == 0)
        buf.seek(0)
        with Image.open(buf) as image:
            signature = sha256(image.tobytes()).digest()
        if signature in seen:
            raise AssertionError(f"Se repitieron los píxeles de la imagen {i}")
        seen.add(signature)
        yield buf.getvalue()


def suite(cli, directory, count, profile, distinct):
    def run(*args, expected=0):
        proc = subprocess.run([cli, *args, "--json"], capture_output=True, timeout=600)
        assert proc.returncode == expected, (proc.returncode, proc.stderr[-500:], proc.stdout[-500:])
        return [json.loads(line) for line in proc.stdout.splitlines()]

    src = directory / "original"
    dest = directory / "extraído"
    archive = directory / "estudio.pcs"
    variants = count if distinct else min(count, 97)
    if distinct:
        data = different_images(count)
    else:
        images = make_images(variants)
        data = (images[i % variants] for i in range(count))
    files = []
    for i in range(count):
        folder = src / f"Año {2000 + i // 1000}" / f"Sesión {i // 100 % 10}"
        if i % 100 == 0:
            folder.mkdir(parents=True)
        path = folder / f"Cámara 📸 {i % 100:03}.JPG"
        path.write_bytes(next(data))
        timestamp = 1_755_555_555_000_000_000 + i * 10_000_000
        os.utime(path, ns=(timestamp, timestamp))
        files.append(path)
    # Superar exactamente el umbral de lectura por bloques.
    video = src / "clip.mov"
    with video.open("wb") as stream:
        stream.write(b"\x00\x00\x00\x14ftypqt  ")
        stream.seek(192 * 1024 * 1024)
        stream.write(b"\xab")
    files.append(video)
    zero = src / "vacío"
    zero.write_bytes(b"")
    files.append(zero)

    if distinct:
        print(f"{count} JPEG con valores RGB diferentes en {1 + (count - 1) // 100} carpetas", flush=True)
    t0 = time.perf_counter()
    measured = run("medir", src, "--profile", profile, "-t", "8")[-1]
    assert not archive.exists() and set(directory.iterdir()) == {src}
    packed = run("a", archive, src, "--profile", profile, "-t", "8")[-1]
    assert abs(packed["packed"] - measured["packed"]) < 65536
    assert packed["size"] == measured["size"]
    assert packed["event"] == "done" and packed["files"] == count + 2
    assert packed["size"] == sum(f.stat().st_size for f in files)
    assert packed["packed"] == archive.stat().st_size
    rows = run("l", archive)
    assert len(rows) == count + 3
    assert sum(e.get("codec") == "Duplicado" for e in rows) == count - variants
    print(f"{count} JPEG, {count - variants} duplicados, un fichero vacío y otro de 192 MiB + 1", flush=True)
    by_name = {item["name"]: item for item in rows[1:]}
    for f in files:
        assert by_name[f.relative_to(src).as_posix()]["size"] == f.stat().st_size
    assert by_name["clip.mov"]["codec"] == "Original"
    check = run("comparar", archive, src)[-1]
    assert check["files"] == check["identical"] == len(files)
    run("c", archive)
    run("t", archive)
    one = directory / "última"
    last = files[count - 1]
    last_id = by_name[last.relative_to(src).as_posix()]["id"] + 1
    run("x", archive, one, "--only", str(last_id))
    assert checksum(one / last.relative_to(src)) == checksum(last)
    assert sum(p.is_file() for p in one.rglob("*")) == 1

    # Un conflicto al final no debe dejar una extracción parcial.
    conflict = dest / zero.relative_to(src)
    conflict.parent.mkdir()
    conflict.write_bytes(b"otro contenido")
    run("x", archive, dest, expected=1)
    assert list(dest.iterdir()) == [conflict] and conflict.read_bytes() == b"otro contenido"
    dest = directory / "completo"
    run("x", archive, dest, "-t", "8")
    assert sum(p.is_file() for p in dest.rglob("*")) == len(files)
    check = run("comparar", archive, dest)[-1]
    assert check["files"] == check["identical"] == len(files)
    resumed = run("x", archive, dest, "--resume")[-1]
    assert resumed["files"] == resumed["existing"] == len(files)
    run("x", archive, dest, "--resume", "-f", expected=1)
    for f in files:
        restored = dest / f.relative_to(src)
        assert checksum(restored) == checksum(f)
        assert restored.stat().st_mtime_ns == f.stat().st_mtime_ns
    huge = directory / "grande.jpg"
    with huge.open("wb") as stream:
        stream.seek(192 * 1024 * 1024)
        stream.write(b"\xab")
    standalone = directory / "copias"
    summary = run("recalidad", "95", standalone, huge)[-1]
    assert summary["converted"] == 0 and summary["size"] == summary["packed"] == video.stat().st_size
    assert checksum(standalone / huge.name) == checksum(huge)
    summary = run("recalidad", "95", standalone, huge, "--resume")[-1]
    assert summary["existing"] == 1
    elapsed = time.perf_counter() - t0
    print(f"Correcto · {len(files)} SHA-256 y fechas · {elapsed:.2f} s de pruebas", flush=True)


if __name__ == "__main__":
    parser = ArgumentParser()
    parser.add_argument("cli", type=Path)
    parser.add_argument("--count", type=int, default=5000)
    parser.add_argument("--distinct", action="store_true", help="Usar fotos de píxeles distintos, incluidos JPEG progresivos")
    parser.add_argument("--profile", choices=["rapid","balanced","dense"], default="rapid")
    args = parser.parse_args()
    if args.count < 1:
        parser.error("--count debe ser positivo")
    with TemporaryDirectory(prefix="astra-volumen-") as tmp:
        suite(args.cli.resolve(), Path(tmp), args.count, args.profile, args.distinct)
