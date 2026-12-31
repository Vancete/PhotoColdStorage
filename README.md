<p align="center"><img src="docs/images/icon.png" width="128" alt="Photo Cold Storage"></p>
<p align="center"><a href="https://buymeacoffee.com/vancete"><img src="https://raw.githubusercontent.com/pachadotdev/buymeacoffee-badges/main/bmc-yellow.svg" alt="Buy Me a Coffee"></a></p>

<h1 align="center">Photo Cold Storage</h1>

<p align="center">
Makes your JPEG photos take less space, and gives them back exactly as they were.<br>
For Windows and Mac: no cloud, no account and no subscription.
</p>

<p align="center">
<a href="#what-it-does"><b>What it does</b></a> ·
<a href="#how-much-it-saves"><b>How much it saves</b></a> ·
<a href="#install"><b>Install</b></a> ·
<a href="#what-it-doesnt-do"><b>What it doesn't do</b></a> ·
<a href="https://github.com/Vancete/PhotoColdStorage/releases/latest"><b>Download</b></a>
</p>

<p align="center">
<img src="docs/images/collection.webp" width="860" alt="A collection of 16 photos about to be archived: their thumbnails on the left, and on the right the Fast, Balanced and Maximum profiles, Re-encode and Protect with a password">
</p>

Photos from a camera hardly shrink in a ZIP: they are compressed already. Photo Cold Storage undoes that compression and does it again with small
neural networks trained on photos. The result is a single **.pcs** archive, about a quarter smaller than the photos. When you extract them, every
file comes back identical, down to the last byte.

It is meant for the photos you want to keep and seldom open: the trips, the weddings and the sessions that fill up a disk.

**It is an early version** (0.7.0). It checks everything it writes, but keep another copy of your photos, as you should with any archive.

## What it does

**Your photos, smaller**

- **Lossless by default.** Name, folder, date, EXIF and every byte of the photo are kept, and checked when you extract it.
- **Three profiles**: Fast, Balanced and Maximum. They all give back the same photos; what changes is the size and the time.
- **Re-encode**, if you can give up a little quality: the archive ends up at about a third of the size. The metadata is kept, and
  you can compare any photo with its copy, side by side and zoomed in, before you decide.
- **Everything in the folder fits**: videos, RAW files and anything else go into the same archive, and exact duplicates are stored once.

**Without extracting anything**

- **Open the archive and look**: thumbnails, a viewer with zoom, and the camera, lens and settings of each photo.
- **Search** by name, folder, camera or date, and extract only the photos you want.
- **Compare it with a folder** to know if a copy on another disk is still complete.
- **Export a gallery**: a web page with the thumbnails, to browse the archive without the app.

**Kept safe**

- **Verification**: a quick check of the archive when it is created, and a full one, which rebuilds every photo, whenever you like.
- **A password**, if you want it: the whole archive is encrypted with AES-256, the names and thumbnails too.
- **In batches**, for large collections: several independent archives instead of a huge one, and an interrupted job carries on where it was.
- **Your originals are never touched.**

**At home on your computer**

- **Everything runs on it.** The app doesn't connect to the internet, and it doesn't need a graphics card.
- **English, German, French, Italian and Spanish.**
- **On Windows**, a right-click menu for folders and photos. **On Mac**, one app for Apple silicon and Intel.
- **From the command line** too, with `pcs-cli`.

<p align="center">
<img src="docs/images/compare.webp" width="700" alt="A photo of a cat at 100 %, split by a line: the original on the left and the re-encoded copy, 36 % smaller, on the right">
</p>

## How much it saves

71 public photos from 18 different cameras, 899 MB in all, on a PC with 16 threads:

| | Lossless | With Re-encode | Time, lossless |
| --- | --- | --- | --- |
| **Fast** | 638 MB · 29 % smaller | 313 MB · 65 % smaller | 9 seconds |
| **Balanced** | 643 MB · 28 % smaller | 325 MB · 64 % smaller | 2 minutes |
| **Maximum** | 642 MB · 29 % smaller | 325 MB · 64 % smaller | 2 and a half minutes |

WinRAR leaves the same photos 1.5 % smaller.

Balanced and Maximum are heavy work for the processor, and the time depends on it: with one test photo, a virtual Apple M1 on GitHub took between 3.5 and 6.5 times as long as that PC.
Fast is quick everywhere.

**It depends on the camera.** Part of the networks was trained on photos from a Fujifilm X-E5, and there they do better: a session of 130 photos went from
3.12 GB to 2.11 GB with Balanced (33 % smaller) and to 2.07 GB with Maximum. That is the best case, since pieces of those same photos were used
to train them.

**Which one to choose?** Fast is enough for most collections, and any photo can be opened on its own in a moment. Balanced and Maximum are worth the wait for long
sessions from one camera, above all without Re-encode: the 130 photos of that session take 2.26 GB with Fast. In exchange, with those two a photo may need the
ones before it to be rebuilt first, and in Maximum that can take minutes.

## Install

Get the file for your computer from the [latest release](https://github.com/Vancete/PhotoColdStorage/releases/latest):

| | |
| --- | --- |
| Windows 10 or 11, 64-bit | `…-windows-x86_64-setup.exe`, the installer · `…-windows-x86_64.zip`, to use it without installing |
| macOS 11 or later | `…-macos-universal.dmg`: open it and drag the app to Applications |

The app isn't signed by a publisher that Windows and macOS know, so both will warn you the first time:

- **Windows**: *More info › Run anyway*.
- **macOS**: try to open it once, then go to *System Settings › Privacy & Security* and press *Open Anyway*.

After that, drop a folder on the window, choose a profile and press **Create archive**.

## What it doesn't do

- Make other formats much smaller. The savings are for JPEG; RAW, HEIC, PNG and most videos are kept safely, but take about the same space.
- Change an archive once it is created: to add or remove photos, make a new one.
- Repair a damaged archive. It tells you what is damaged, but it can't rebuild it: for that you need the other copy.
- Recover a forgotten password.
- Keep empty folders or file permissions.

**To open a .pcs you need this program**: the networks that rebuild the photos are inside it, not in the archive. Keep the installer
next to your archives, or the ZIP, which needs no installation.

## From the command line

```bash
pcs-cli a trip.pcs "Spring trip"            # create an archive
pcs-cli l trip.pcs                          # see what is inside
pcs-cli x trip.pcs restored                 # extract it
pcs-cli compare trip.pcs "Spring trip"      # check a folder against it
```

`pcs-cli --help` has the rest. On Windows it comes with the app; on Mac it is in `Photo Cold Storage.app/Contents/Resources/bin`.

## To know more

- [How it works](docs/format.md): the archive format, the profiles and the networks.
- [Building it](docs/building.md) on Windows and Mac.

## Licence

[Apache 2.0](LICENSE), the networks included. [NOTICE](NOTICE) lists the work by others that the repository contains, and
[these are the authors](docs/images/CREDITS.md) of the photos in the pictures above. Photo Cold Storage has no relation with WinRAR or Fujifilm.
