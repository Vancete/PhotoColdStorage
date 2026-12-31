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
<img src="docs/images/collection.webp" width="860" alt="A collection of 16 photos about to be archived: their thumbnails on the left, and on the right the options: Thumbnails, Re-encode, Protect with a password and Create in batches">
</p>

Photos from a camera hardly shrink in a ZIP: they are compressed already. Photo Cold Storage undoes that compression and does it again with a small
neural network trained on photos. The result is a single **.pcs** archive, about a quarter smaller than the photos. When you extract them, every
file comes back identical, down to the last byte.

It is meant for the photos you want to keep and seldom open: the trips, the weddings and the sessions that fill up a disk.

**It is an early version** (0.7.1). It checks everything it writes, but keep another copy of your photos, as you should with any archive.

## What it does

**Your photos, smaller**

- **Lossless by default.** Name, folder, date, EXIF and every byte of the photo are kept, and checked when you extract it.
- **Quick, and photo by photo**: a session of 130 photos takes about half a minute, and any of them can be opened on its own.
- **Re-encode**, if you can give up a little quality: the archive ends up at about a third of the size. The metadata is kept, and
  you can compare any photo with its copy, side by side and zoomed in, before you decide.
- **Everything in the folder fits**: videos, RAW files and anything else go into the same archive, and exact duplicates are stored once.

**Without extracting anything**

- **Open the archive and look**: thumbnails in the size you choose, a viewer with zoom, and the camera, lens and settings of each photo.
- **Search** by name, folder, camera or date, and extract only the photos you want.
- **Compare it with a folder** to know if a copy on another disk is still complete.
- **Export a gallery**: a web page with the thumbnails, to browse the archive without the app.

**Kept safe**

- **Verification**: a quick check of the archive when it is created, and a full one, which rebuilds every photo, whenever you like.
- **A password**, if you want it: the whole archive is encrypted with AES-256, the names and thumbnails too.
- **In batches**, for large collections: several independent archives instead of a huge one, and an interrupted job carries on where it was.
- **Your originals are never touched.**

**At home on your computer**

- **Everything runs on it.** Your photos never leave it, and it doesn't need a graphics card. The only connection the app makes is to ask GitHub, every
  12 hours at most, if there is a new version, and you can turn it off in Settings.
- **English, German, French, Italian and Spanish.**
- **On Windows**, a right-click menu for folders and photos. **On Mac**, one app for Apple silicon and Intel.
- **From the command line** too, with `pcs-cli`.

<p align="center">
<img src="docs/images/compare.webp" width="700" alt="A photo of a cat at 100 %, split by a line: the original on the left and the re-encoded copy, 40 % smaller, on the right">
</p>

## How much it saves

71 public photos from 18 different cameras, 899 MB in all, on a PC with 16 threads:

| | Size | Time |
| --- | --- | --- |
| **Lossless** | 638 MB · 29 % smaller | 10 seconds |
| **With Re-encode** | 322 MB · 64 % smaller | 11 seconds |

WinRAR leaves the same photos 1.5 % smaller.

47 of those photos also helped to train the network. The other 24, which it had never seen, shrink just as much: 29 %, and 65 % with Re-encode.

A session of 130 photos from a Fujifilm X-E5 went from 3.12 GB to 2.26 GB, and to 0.93 GB with Re-encode. Pieces of some of them were used for training too.

## Install

Get the file for your computer from the [latest release](https://github.com/Vancete/PhotoColdStorage/releases/latest):

| | |
| --- | --- |
| Windows 10 or 11, 64-bit | `…-windows-x86_64-setup.exe`, the installer · `…-windows-x86_64.zip`, to use it without installing |
| macOS 11 or later | `…-macos-universal.dmg`: open it and drag the app to Applications |

The app isn't signed by a publisher that Windows and macOS know, so both will warn you the first time:

- **Windows**: *More info › Run anyway*.
- **macOS**: try to open it once, then go to *System Settings › Privacy & Security* and press *Open Anyway*.

After that, drop a folder on the window and press **Create archive**.

## What it doesn't do

- Make other formats much smaller. The savings are for JPEG; RAW, HEIC, PNG and most videos are kept safely, but take about the same space.
- Change an archive once it is created: to add or remove photos, make a new one.
- Repair a damaged archive. It tells you what is damaged, but it can't rebuild it: for that you need the other copy.
- Recover a forgotten password.
- Keep empty folders or file permissions.

**To open a .pcs you need this program**: the networks that rebuild the photos are inside it, not in the archive. Keep the installer
next to your archives, or the ZIP, which needs no installation.

**Archives from 0.7.0** open as always, also those made with its Balanced and Maximum profiles, which no longer exist. It doesn't work the other way round: 0.7.0
can't open the new ones.

## From the command line

```bash
pcs-cli a trip.pcs "Spring trip"            # create an archive
pcs-cli l trip.pcs                          # see what is inside
pcs-cli x trip.pcs restored                 # extract it
pcs-cli compare trip.pcs "Spring trip"      # check a folder against it
```

`pcs-cli --help` has the rest. On Windows it comes with the app; on Mac it is in `Photo Cold Storage.app/Contents/Resources/bin`.

## To know more

- [How it works](docs/format.md): the archive format and the networks.
- [Building it](docs/building.md) on Windows and Mac.

## Licence

[Apache 2.0](LICENSE), the networks included. [NOTICE](NOTICE) lists the work by others that the repository contains, and
[these are the authors](docs/images/CREDITS.md) of the photos in the pictures above. Photo Cold Storage has no relation with WinRAR or Fujifilm.
