"""Escribe los avisos de terceros de los programas que se publican: tools/notices.py <destino> [plataforma...]

Solo entran las dependencias que acaban dentro del ejecutable, con el texto de sus licencias."""
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FILES = re.compile(r"(LICEN[SC]E|COPYING|NOTICE|COPYRIGHT|UNLICENSE|PATENTS)", re.I)
# Paquetes con código de otros en una subcarpeta.
INNER = {
    "libwebp-sys": ["vendor/COPYING", "vendor/PATENTS"],
    "zstd-sys": ["zstd/LICENSE"],
    "epaint_default_fonts": ["fonts/OFL.txt", "fonts/UFL.txt", "fonts/Hack-Regular.txt",
                             "fonts/emoji-icon-font-mit-license.txt"],
}
MIT = """MIT License

Copyright (c) {}

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""


def crates(platform):
    command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", platform]
    meta = json.loads(subprocess.run(command, cwd=ROOT, check=True, capture_output=True).stdout)
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    todo, seen = list(meta["workspace_members"]), set()
    while todo:
        i = todo.pop()
        if i in seen:
            continue
        seen.add(i)
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    return {p["id"]: p for p in meta["packages"] if p["id"] in seen and p["source"]}


def main():
    out, platforms = Path(sys.argv[1]), sys.argv[2:] or ["x86_64-pc-windows-msvc"]
    found = {}
    for platform in platforms:
        found |= crates(platform)
    texts, lines, generic, missing = {}, [], {}, []

    def add(name, text):
        texts.setdefault(text.strip(), []).append(name)

    def read(path):
        return path.read_text("utf-8-sig", "replace").replace("\r\n", "\n")

    for p in sorted(found.values(), key=lambda p: (p["name"].lower(), p["version"])):
        name, folder = f"{p['name']} {p['version']}", Path(p["manifest_path"]).parent
        lines.append(f"{name}    {p['license'] or 'see below'}    {p['repository'] or ''}".rstrip())
        files = sorted(f for f in folder.iterdir() if f.is_file() and FILES.match(f.name))
        if p["license_file"] and not files:
            files = [folder / p["license_file"]]
        # Los que no traen su licencia usan el texto común, que otros sí llevan.
        if not files:
            missing.append((name, p))
        for f in files + [folder / f for f in INNER.get(p["name"], [])]:
            add(f"{name} · {f.name}", read(f))
            if "APACHE" in f.name.upper():
                generic.setdefault("Apache-2.0", read(f))
        if p["license"] == "BSL-1.0" and files:
            generic["BSL-1.0"] = read(files[0])
    for name, p in missing:
        kind = next((k for k in ("Apache-2.0", "MIT", "BSL-1.0") if k in (p["license"] or "")), None)
        if not kind:
            raise SystemExit(f"Falta la licencia de {name}: {p['license']}")
        # La MIT exige nombrar a los autores.
        authors = ", ".join(re.sub(r"\s*<.*?>", "", a) for a in p["authors"]) or f"the {p['name']} authors"
        add(f"{name} · {kind}", MIT.format(authors) if kind == "MIT" else generic[kind])
    assets = ROOT / "app/assets"
    add("Inter typeface · SIL Open Font License 1.1", read(assets / "fonts/OFL-Inter.txt"))
    add("Lucide icons", read(assets / "icons/LICENSE-lucide.txt"))
    head = ["Photo Cold Storage · third-party software", "",
            "The program is under the Apache License 2.0. It contains the following components, each under its own licence,",
            "and the Rust standard library (MIT OR Apache-2.0).",
            "The photo on the home screen comes from Unsplash and is used under the Unsplash License.", ""]
    body = "\n".join(head + lines)
    for text, names in texts.items():
        body += "\n\n" + "=" * 78 + "\n" + "\n".join(names) + "\n" + "=" * 78 + "\n" + text
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(body + "\n", "utf-8", newline="\n")
    print(f"{out.name}: {len(lines)} componentes, {len(texts)} textos")


if __name__ == "__main__":
    main()
