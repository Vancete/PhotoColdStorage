# How it works

## What is recovered

By default an archive holds what is needed to rebuild the original bytes of every file, together with its relative path and its modification
date. A 32-byte BLAKE3 hash of each file is checked after rebuilding it and before it reaches the disk. Empty folders, permissions, owners, links
and NTFS alternate streams are not kept.

## Methods

A JPEG is made of coefficients (the photo, turned into frequencies and rounded) packed with Huffman codes. The coefficients can't be made smaller
without loss, but the packing can. Each file goes through the method that suits it:

| Method | Used for |
| --- | --- |
| Light network ([rapid.rs](../src/rapid.rs), [light.rs](../src/light.rs)) | Color JPEGs. Every photo is independent. |
| DCT + rANS ([fast.rs](../src/fast.rs)) | Large sequential JPEGs when it takes less space than the network. Every photo is independent. |
| Neural ([direct.rs](../src/direct.rs), [coef.rs](../src/coef.rs)) | Only in archives from version 0.7.0 and earlier. See [below](#archives-from-070). |
| Lepton | Other JPEGs, many progressive ones among them. The round trip is checked before keeping the result. |
| PCM prediction | Uncompressed sound in QuickTime and MP4 videos. The picture is stored as it is. |
| Zstandard, or as it is | Everything else, and files over 192 MiB. |
| Duplicate | A reference to an identical file already in the archive. |

The light network looks, for each block, at the four neighbours already read and at the color planes already decoded, and tells how large each
coefficient should be. That picks one of 384 frequency tables per position. The tables aren't stored: a formula, also learned, produces them from the
photo's quantization, and the archive only holds the ones that are worth correcting. Eight interleaved rANS states write the symbols. A photo is split
into strips of 64 rows of blocks that don't depend on each other, so a single photo can be read with several threads. JPEG previews embedded in the photo go through Lepton.
There are two of these networks, one for re-encoded copies and most photos, and another for originals with very fine quantization. The first byte of
the block says which one. Version 0.7.0 can't open archives that use them.

The arithmetic gives the same results on every processor. There are versions for AVX-512, AVX2, NEON (Apple silicon) and plain code, and
[a test](../src/golden.rs) that checks they all write the same bytes.

## Archives from 0.7.0

That version had three profiles. Its Fast profile used DCT + rANS. **Balanced** and **Maximum** used larger networks, with 8-bit weights that run on the
processor: they predict how likely each coefficient is, and a range coder stores the real one. When the photos came from the same camera, they also
estimated the pattern that the sensor leaves on every photo, and used it to predict the next one: up to 32 photos in a row in Balanced and 256
in Maximum. That is why extracting one photo from those archives may need the previous ones of its group.

They gave way to the light network, which leaves about the same size in a small part of the time. The program doesn't create such archives any more, but it keeps
all the networks and the code to read them, and [a test](../tests/roundtrip.rs) opens archives made with 0.7.0.

## Re-encode

It is the only option with loss. If every quantization step in the photo is five or less, the copy uses a step of four for all frequencies; otherwise, it uses the
standard tables at quality 95, never finer than the photo's own. It works on the coefficients, without decoding the
picture, and running it again on a copy changes nothing. With a step of four, the values just below a level
go down to the previous one, starting with those that save the most space, until the error of the whole photo is the same as with a step of five. To keep the grain, a smooth
block can't lose energy this way; the more detail a block has, the more it can lose. If rounding alone leaves the brightness of a block with less than 80 % of its energy, the values
halfway between two levels go up instead of down, which doesn't change the error. The copies saved as loose JPEGs are the same ones that an archive gives back. Resolution, chroma
subsampling, EXIF, XMP, ICC profile, maker notes and the camera's thumbnail are kept. If the copy isn't smaller, or the JPEG isn't compatible, the file stays as it was. The archive records the hash and the size of the original
too, to be able to identify it.

## The .pcs container

| Order | Data |
| --- | --- |
| 1 | Signature: `50 43 53 0D 0A 1A 0A 00` |
| 2 | Contents, in contiguous blocks. Their order may change from one run to another. |
| 3 | Thumbnails and, in archives from 0.7.0, the metadata of the photos in a group and maybe a copy of the networks. |
| 4 | Index: JSON compressed with Zstandard ([container.rs](../src/archive/container.rs)). |
| 5 | 48-byte footer: length of the compressed index (u64, little-endian), its BLAKE3 hash and the signature again. |

The index holds, for each file, its path in UTF-8 with forward slashes, method, size, date, hash and a summary of the photo. Each block has its position,
length and hash.

The networks aren't stored in the archive: they are part of the program. Archives from 0.7.0 hold the hash of the ones they use, and maybe a copy, but the program only opens
the networks it knows.

Thumbnails are WebP and optional: 360, 480 or 720 pixels on the long side, about 10, 15 or 25 KB each. The console takes any size up to 4096.

Each archive of a batch is a complete one. It also carries its number, the total, and a hash of the list of files and the settings, which is how
an interrupted job is resumed.

## Password

The whole archive is encrypted, index and thumbnails included. The file starts with `50 43 53 01 47 43 4D 00` and 32 random bytes of salt.
PBKDF2-HMAC-SHA256 with 600,000 iterations turns the password into the key. The contents are split into chunks of 256 KiB, each encrypted with AES-256-GCM and followed by its
16-byte tag; the nonce holds the chunk's number and a mark on the last one, so that chunks can't be reordered or removed without being noticed.
Extracted files and the HTML gallery are written unencrypted.

## If something goes wrong

- Archives are written to a temporary file on the same disk and get their name only when they are complete. Nothing is overwritten unless you ask.
- The quick check reads every stored block. The full one also rebuilds every file and compares its hash.
- Paths are validated before writing: absolute paths, `..`, names reserved by Windows and collisions are rejected.
- Hashes detect accidental damage; they aren't a signature, and nothing is repaired. Damage in the index can affect the whole archive, and
  damage in a photo of a group, the ones after it.
- The index is limited to 256 MiB uncompressed. Very large collections are better split in batches.
