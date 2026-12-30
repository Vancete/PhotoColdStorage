"""Crea una galería reproducible de seis entradas, dos carpetas y cuatro miniaturas."""
from argparse import ArgumentParser
import base64
import io
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory
from PIL import Image
from verify import image


def gallery(cli, path):
    with TemporaryDirectory(prefix="Astra galería ") as tmp:
        folder = Path(tmp) / "Álbum"
        coast = folder / "Día 1 & Mar"
        town = folder / "Ciudad"
        town.mkdir(parents=True)
        coast.mkdir()
        (coast / "Apuntes & vídeo.txt").write_text("Prueba de galería sin conexión.", encoding="utf-8")
        (town / "Sonido.bin").write_bytes(b"otro contenido")
        for i, name in enumerate(("Frío 01.jpg", "Frío 02.jpg", "Frío 03.jpg", "Plaza.jpg")):
            exif = Image.Exif()
            exif[274] = (1, 6, 8, 1)[i]
            photo = image(640 + i * 10, 455 - i * 13)
            photo.save((coast if i < 3 else town) / name, quality=92, progressive=i == 1, exif=exif)
        archive = Path(tmp) / "Días & lugares.pcs"
        subprocess.run([cli, "a", archive, folder, "--profile", "rapid"], capture_output=True,
                       check=True, timeout=90)
        subprocess.run([cli, "p", archive, path], capture_output=True, check=True, timeout=90)
    page = path.read_text(encoding="utf-8")
    assert str(Path.home()) not in page
    assert "Días &amp; lugares" in page and "Día 1 &amp; Mar" in page
    previews = re.findall(r'data:image/webp;base64,([^"]+)', page)
    assert len(previews) == 4
    for encoded in previews:
        with Image.open(io.BytesIO(base64.b64decode(encoded, validate=True))) as im:
            im.load()
            assert max(im.size) == 480
    print("Seis entradas y cuatro miniaturas locales comprobadas.")


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--cli", type=Path, default=Path(__file__).resolve().parents[1] / "dist/pcs-cli.exe")
    options = parser.parse_args()
    gallery(options.cli.resolve(), options.out.resolve())
