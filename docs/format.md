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
| DCT + rANS ([fast.rs](../src/fast.rs)) | Large sequential JPEGs in the Fast profile. Every photo is independent. |
| Neural ([direct.rs](../src/direct.rs), [codec.rs](../src/codec.rs)) | JPEGs whose Huffman stream can be regenerated bit by bit. Networks predict how likely each coefficient is, and a range coder stores the real one. A poor prediction costs space, never accuracy. |
| Lepton | Other JPEGs, many progressive ones among them. The round trip is checked before keeping the result. |
| PCM prediction | Uncompressed sound in QuickTime and MP4 videos. The picture is stored as it is. |
| Zstandard, or as it is | Everything else, and files over 192 MiB. |
| Duplicate | A reference to an identical file already in the archive. |

**Fast** has no networks: each coefficient is coded with statistics of its neighbours.

**Balanced** and **Maximum** use networks of different sizes, with 8-bit weights that run on the processor. When the photos come from the same camera, they also
estimate the pattern that the sensor leaves on every photo, and use it to predict the next one: up to 32 photos in a row in Balanced and 256
in Maximum. That is why extracting one photo may need the previous ones of its group.

For cameras other than the one the networks were trained on, the program tries several networks on a strip of each photo and keeps the best. If
none is worth it, the photo uses an independent method.

The arithmetic gives the same results on every processor. There are versions for AVX-512, AVX2, NEON (Apple silicon) and plain code, and
[a test](../src/golden.rs) that checks they all write the same bytes.

## Re-encode

It is the only option with loss. If every quantization step in the photo is five or less, the copy uses a step of five for all frequencies; otherwise, it uses the
standard tables at quality 95, never finer than the photo's own. It works on the coefficients, without decoding the
picture, and running it again on a copy changes nothing. Resolution, chroma subsampling, EXIF, XMP, ICC profile, maker notes and the camera's thumbnail are
kept. If the copy isn't smaller, or the JPEG isn't compatible, the file stays as it was. The archive records the hash and the size of the original
too, to be able to identify it.

## The .pcs container

| Order | Data |
| --- | --- |
| 1 | Signature: `50 43 53 0D 0A 1A 0A 00` |
| 2 | Contents, in contiguous blocks. Their order may change from one run to another. |
| 3 | Shared metadata, thumbnails and, if asked for, a copy of the networks. |
| 4 | Index: JSON compressed with Zstandard ([container.rs](../src/archive/container.rs)). |
| 5 | 48-byte footer: length of the compressed index (u64, little-endian), its BLAKE3 hash and the signature again. |

The index holds, for each file, its path in UTF-8 with forward slashes, method, size, date, hash and a summary of the photo. Each block has its position,
length and hash.

The networks aren't stored in the archive, only the hash of the ones it uses: they are part of the program. An archive opens if the program includes
the networks it was created with. `--embed` adds a copy to the archive, but the program still opens only the networks it knows.

Thumbnails are WebP, 480 pixels on the long side, and optional.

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
