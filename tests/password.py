"""Pruebas del cifrado opcional sobre entradas sintéticas."""
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import os
import subprocess
from verify import CLI, image

SECRET = "Palabras distintas áé 2026 🔒"

def run(*args, password=SECRET, success=True):
    cmd = [CLI, *args, "--json"]
    if password is not None:
        cmd.append("--password-stdin")
    result = subprocess.run(cmd, input=((password or "") + "\r\n").encode(), capture_output=True, timeout=90)
    assert SECRET.encode() not in result.stdout + result.stderr
    assert result.returncode == (0 if success else 1), (args, result.stdout[-500:],result.stderr[-500:])
    return [json.loads(line) for line in result.stdout.splitlines()]

def main(root):
    src = root / "fotos"
    src.mkdir()
    photo = src / "Privada.jpg"
    image(950,620).save(photo, quality=100)
    noise = src / "Aleatorio.bin"
    noise.write_bytes(os.urandom(880000))
    for mode in ("rapid", "balanced", "dense"):
        plain = root / (mode + "-libre.pcs")
        vault = root / (mode + ".pcs")
        flags = ["--profile", mode, "-t", "1"]
        if mode == "dense":
            flags.append("--q95")
        run("a", plain, src, *flags, password=None)
        stats = run("a", vault, src, *flags, "--verify")[-1]
        data = vault.read_bytes()
        assert stats["packed"] == len(data)
        size = plain.stat().st_size
        assert len(data) == size + 40 + 16 * ((size + 262143) // 262144)
        assert noise.read_bytes()[:64] not in data and SECRET.encode() not in data
        assert run("l", vault, password=None, success=False)[0]["code"] == "password_required"
        assert run("l", vault, password="otra", success=False)[0]["code"] == "password_invalid"
        listing = run("l", vault)
        assert listing[0]["packed"] == len(data)
        index = next(x["id"] for x in listing if x.get("name","").endswith(photo.name))
        output = root / mode
        run("x", vault, output, "--only", str(index+1))
        assert not list(output.rglob(noise.name))
        copy = next(output.rglob(photo.name)).read_bytes()
        if mode == "dense":
            assert len(copy) < photo.stat().st_size
        else:
            assert copy == photo.read_bytes()
        run("x", vault, output, "--resume")
        assert next(output.rglob(noise.name)).read_bytes() == noise.read_bytes()
        run("c", vault)
        run("p", vault, root / (mode + ".html"))
        print(mode, size, "→", len(data), "bytes")
    bad = root / "alterado.pcs"
    for pos in (10, 55, 460000, len(data)-1):
        changed = bytearray(data)
        changed[pos] ^= 1
        bad.write_bytes(changed)
        run("c", bad, success=False)
    bad.write_bytes(data[:-30])
    run("c", bad, success=False)
    run("a", root / "vacio.pcs", src, password="", success=False)
    folder = root / "lotes"
    flags = ["lotes",folder,src,"--batch","1","--resume","--profile","rapid"]
    run(*flags)
    assert run(*flags)[-1]["existing"] == 2
    run(*flags, password="otra", success=False)
    run(*flags, password=None, success=False)
    for path in folder.glob("*.pcs"):
        run("t",path)
    print("Correcto · acceso selectivo, copias, alteraciones y lotes")

if __name__ == "__main__":
    with TemporaryDirectory() as temp:
        main(Path(temp))
