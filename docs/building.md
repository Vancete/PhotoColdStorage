# Building it

The engine is a Rust library (`src/`, crate `astra`) with a command-line program, `pcs-cli`. The app is another crate, in `app/`, made with
[egui](https://github.com/emilk/egui). The networks are in `models/` and are compiled into both programs.

You need stable Rust and a C compiler: the Visual Studio C++ tools on Windows, or the Xcode command line tools on Mac.

```bash
git clone https://github.com/Vancete/PhotoColdStorage.git && cd PhotoColdStorage
cargo run --release -p photocoldstorage      # the app
cargo build --release                        # pcs-cli, in target/release
cargo test --workspace                       # all the tests
```

## Windows

`cargo build` leaves out the extension of File Explorer, which adds the right-click menu, and the app then hides that option. To build
everything, with the Windows 11 SDK and Python 3 installed:

```powershell
powershell -ExecutionPolicy Bypass -File build.ps1          # to dist\; -Tests also runs the tests
```

The installer is made with [Inno Setup 6](https://jrsoftware.org/isinfo.php) from what is in `dist`:

```powershell
iscc /DAppVersion=0.7.0 packaging\windows\photocoldstorage.iss
```

## Mac

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
export MACOSX_DEPLOYMENT_TARGET=11.0
cargo build --release -p photocoldstorage --target aarch64-apple-darwin
cargo build --release -p photocoldstorage --target x86_64-apple-darwin
python3 tools/notices.py dist/THIRD-PARTY.txt aarch64-apple-darwin x86_64-apple-darwin
sh packaging/macos/build-app.sh 0.7.0 PhotoColdStorage      # the .dmg and the .zip
```

## Releases

Pushing a `v*` tag builds the Windows and Mac packages on GitHub, with the tests, and publishes them as a release
([release.yml](../.github/workflows/release.yml)). Running the workflow by hand builds them without publishing.

## Good to know

- `PCS_LANG=en|de|fr|it|es` sets the language of `pcs-cli`, and `PCS_ISA=scalar|avx2` makes the engine use a slower set of instructions, to check
  that the result is the same.
- The comments in the code, and the messages of its tests, are in Spanish. What people read is translated in [i18n.rs](../app/src/i18n.rs) and
  [messages.rs](../src/messages.rs).
