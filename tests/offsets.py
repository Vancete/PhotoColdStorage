"""Prueba de posiciones de 64 bits, lectura por bloques y recuperación selectiva.

Uso: python tests/offsets.py dist/pcs-cli.exe
Se requieren 16 GiB libres en el volumen temporal y Pillow.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory
from PIL import Image

LIMIT = 1 << 32


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").digest()


def verify(cli, temp):
    if shutil.disk_usage(temp).free < (16 << 30):
        raise RuntimeError("Esta prueba requiere 16 GiB libres.")

    def invoke(*args, expected=0):
        proc = subprocess.run([cli, *args, "-t", "1", "--json"], capture_output=True, timeout=600)
        assert proc.returncode == expected, (proc.returncode, proc.stderr[-200:], proc.stdout[-200:])
        return [json.loads(s) for s in proc.stdout.splitlines()]

    folder = temp / "originales"
    folder.mkdir()
    big = folder / "a.mov"
    photo = folder / "z.jpg"
    archive = temp / "grande.pcs"
    restored = temp / "salida"
    with big.open("wb") as file:
        file.write(b"Astra" + bytes(range(256)))
        file.seek(LIMIT - 64)
        file.write(bytes(range(256)))
        file.seek(LIMIT + 4096)
        file.write(b"final")
    Image.new("RGB", (911, 637), (21, 65, 110)).save(photo, quality=97, comment=b"despues de 4 GiB")
    for path in (big, photo):
        os.utime(path, ns=(1_760_000_000_123_456_700,) * 2)
    result = invoke("a", archive, folder, "--profile", "rapid")[-1]
    assert result["packed"] == archive.stat().st_size > LIMIT
    assert result["size"] == big.stat().st_size + photo.stat().st_size
    rows = invoke("l", archive)
    assert rows[1]["name"] == "a.mov" and rows[1]["size"] == big.stat().st_size
    assert rows[2]["name"] == "z.jpg"
    print(f"{result['packed']} bytes y dos entradas", flush=True)
    invoke("c", archive)
    invoke("t", archive)
    invoke("x", archive, restored)
    for path in (big, photo):
        copy = restored / path.name
        assert digest(copy) == digest(path)
        assert copy.stat().st_mtime_ns == path.stat().st_mtime_ns
    print("Extracción de más de 4 GiB · dos SHA-256 y fechas correctas", flush=True)
    # La prueba crea con un solo trabajador y el vídeo sin comprimir va
    # primero. Modificar un byte al otro lado de 4 GiB afecta solo al vídeo.
    with archive.open("r+b") as stream:
        stream.seek(LIMIT + 256)
        assert stream.read(1) == b"\0"
        stream.seek(LIMIT + 256)
        stream.write(b"\xff")
    for cmd in ("c", "t"):
        problem = invoke(cmd, archive, expected=1)
        assert "a.mov" in problem[-1]["message"]
    single = temp / "selección"
    invoke("x", archive, single, "--only", "2")
    assert list(single.iterdir()) == [single / photo.name]
    assert digest(single / photo.name) == digest(photo)
    print("Daño detectado en ambos controles. Recuperada la foto independiente tras el bloque dañado.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("cli", type=Path)
    args = parser.parse_args()
    with TemporaryDirectory(prefix="astra-grande-") as directory:
        verify(args.cli.resolve(), Path(directory))
