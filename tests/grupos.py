"""Prueba las fronteras de grupos de Astra con una colección homogénea de JPEG de cámara.

La serie contiene copias de prueba con un comentario adicional para cruzar el
límite de una cadena. No se usa para juzgar el ratio de compresión.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory


def sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def identity(path):
    return sha(path), path.stat().st_mtime_ns


def manifest(folder):
    return {p.name: identity(p) for p in folder.iterdir() if p.is_file()} if folder.is_dir() else {}


def extra_comment(src, dest, ordinal):
    # Añadir el segmento COM en una copia de prueba, sin decodificar la foto.
    message = f"Astra · ejercicio de restauración {ordinal}".encode()
    with src.open("rb") as original, dest.open("xb") as copy:
        if original.read(2) != b"\xff\xd8":
            raise ValueError("Se necesita un JPEG.")
        copy.write(b"\xff\xd8\xff\xfe" + (len(message) + 2).to_bytes(2, "big") + message)
        shutil.copyfileobj(original, copy, length=1 << 20)
    os.utime(dest, ns=(src.stat().st_mtime_ns,) * 2)


def call(cli, *args, fail=False, portable=False):
    env = os.environ.copy()
    if portable:
        env["PCS_ISA"] = "avx2"
    cmd = [cli, *args, "--json", "-t", "6" if portable else "16"]
    if len(subprocess.list2cmdline(cmd)) > 32000:
        raise ValueError("Usa rutas más cortas para esta prueba.")
    results = []
    count = 0
    with subprocess.Popen(cmd, stdout=subprocess.PIPE, env=env) as proc:
        for line in proc.stdout:
            r = json.loads(line)
            if r["event"] == "file":
                count += 1
                if count % 16 == 0:
                    print(f"{args[0]} · {count} ficheros", flush=True)
            elif r["event"] != "progress":
                results.append(r)
        status = proc.wait()
    if status != int(fail):
        raise RuntimeError(f"Orden {args[0]} · salida inesperada {status} · {results[-1:]}")
    if fail:
        assert results[-1]["event"] == "error"
    return results


def assignment(rows, count, groups):
    work = next(r for r in rows if r["event"] == "work")
    assert work["jpeg"] == count and work["groups"] == groups, work


def damage(cli, archive, items, cap, work, expected):
    # Solo se toca el archivo de prueba que se acaba de generar.
    if archive.resolve().parent != work.resolve() or archive.is_symlink():
        raise ValueError("Destino de prueba incorrecto.")
    # Después de la firma de 8 bytes está el primer bloque escrito.
    # El orden físico puede variar según la terminación de los trabajadores.
    with archive.open("r+b") as f:
        f.seek(9)
        old = f.read(1)
        f.seek(9)
        f.write(bytes([old[0] ^ 64]))
    try:
        diagnostic = call(cli, "c", archive, fail=True)[-1]["message"]
        affected = next(k for k, item in enumerate(items) if f"· {item['name']} (byte 8)" in diagnostic)
        dest = work / "Descartadas"
        call(cli, "x", archive, dest, "--only", str(affected + 1), fail=True)
        assert not manifest(dest)
        if (affected + 1) % cap and affected + 1 < len(items):
            call(cli, "x", archive, dest, "--only", str(affected + 2), fail=True)
            assert not manifest(dest)
        other = cap if affected < cap else 0
        out = work / "Independientes"
        result = call(cli, "x", archive, out, "--only", f"{other + 1},{other + 2}", portable=True)
        assignment(result, 2, 1)
        chosen = [p["name"] for p in items[other:other+2]]
        assert manifest(out) == {name: expected[name] for name in chosen}
        return affected + 1
    finally:
        with archive.open("r+b") as f:
            f.seek(9)
            f.write(old)


def exercise(args, work):
    cli = args.cli.resolve(strict=True)
    quality = args.q95
    cap = 256 if args.profile == "dense" else 32
    n = 259 if cap == 256 else 66
    base = n - n // 2
    inputs = sorted(p for p in args.folder.iterdir() if p.is_file() and p.suffix.lower() in {".jpg", ".jpeg"})[:base]
    if len(inputs) < base:
        raise ValueError(f"Se necesitan {base} JPEG de la misma cámara, tamaño y muestreo.")
    amount = sum(p.stat().st_size for p in inputs)
    if shutil.disk_usage(work).free < (amount * (7 if quality else 5) + 2**30):
        raise OSError("Espacio insuficiente para las copias temporales de esta prueba.")
    copies = work / "Variantes"
    copies.mkdir()
    sources = list(inputs)
    for i, p in enumerate(inputs[:n-base], 1):
        variant = copies / f"Astra prueba {i:03}.jpg"
        extra_comment(p, variant, i)
        sources.append(variant)
    originals = {p.name: identity(p) for p in sources}
    assert len({k[0] for k in originals.values()}) == len(originals) == n
    print(f"{n} entradas a partir de {base} fotos · {args.profile} · recodificación {quality}", flush=True)
    archive = work / "Grupo.pcs"
    flags = ["--q95"] if quality else []
    result = call(cli, "a", archive, "--profile", args.profile, "--embed", *flags, *sources)
    groups = (n + cap - 1) // cap
    assignment(result, n, groups)
    index, *items = call(cli, "l", archive)
    assert index["files"] == n and index["embedded"] and index["converted"] == (n if quality else 0)
    assert [r["name"] for r in items] == list(originals)
    assert all(r["codec"] == "Neuronal" and 0 < r["packed"] < r["size"] for r in items)
    call(cli, "c", archive)
    print("Grupos", [min(cap, n-pos) for pos in range(0, n, cap)], flush=True)
    expected = originals
    if quality:
        loose = work / "JPG al 95"
        call(cli, "recalidad", "95", loose, *sources)
        expected = manifest(loose)
        assert originals.keys() == expected.keys()
        assert all(expected[name][1] == originals[name][1] and expected[name][0] != originals[name][0]
                   for name in originals)
    dest = work / "Recuperación"
    first = call(cli, "x", archive, dest, "--only", f"1,{cap+1},{cap+2}")
    assignment(first, 3, 2)
    selected = [items[i]["name"] for i in (0, cap, cap+1)]
    assert manifest(dest) == {name: expected[name] for name in selected}
    print("Selección tras el límite · 3/3", flush=True)
    resumed = call(cli, "x", archive, dest, "--resume")[-1]
    assert resumed["files"] == n and resumed["existing"] == 3
    assert manifest(dest) == expected
    assert all(identity(p) == originals[p.name] for p in sources)
    print(f"Recuperadas y cotejadas por SHA-256 y fecha · {n}/{n}", flush=True)
    affected = damage(cli, archive, items, cap, work, expected)
    call(cli, "c", archive)
    print(f"Daño detectado en la posición {affected}. Recuperación de otro grupo con AVX2 correcta.", flush=True)
    return dict(profile=args.profile, q95=quality, files=n, source_photos=base, groups=groups,
                selected=3, resumed=n-3, matched=n, damage=affected, independent=2, exe_sha256=sha(cli))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("folder", type=Path)
    parser.add_argument("out", type=Path, help="Fichero JSON nuevo, fuera de las fotos")
    parser.add_argument("--profile", choices=["balanced", "dense"], default="balanced")
    parser.add_argument("--q95", action="store_true")
    args = parser.parse_args()
    if args.out.suffix != ".json" or args.out.exists() or args.out.resolve().is_relative_to(args.folder.resolve()):
        parser.error("Se necesita una ruta nueva fuera de los originales.")
    args.out.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(prefix="grupo-", dir=args.out.parent) as temp:
        result = exercise(args, Path(temp).relative_to(Path.cwd()) if Path(temp).is_relative_to(Path.cwd()) else Path(temp))
    with args.out.open("x", encoding="utf-8") as f:
        json.dump(result, f, indent=2)
        f.write("\n")


if __name__ == "__main__":
    main()
