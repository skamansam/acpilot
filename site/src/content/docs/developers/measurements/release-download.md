---
type: "Measurement"
title: "A release download that stops early"
description: "A release download that stops early."
tags: [measurements, notes]
sources:
  - id: history
    resource: "https://github.com/skamansam/acpilot/blob/main/docs/notes/release-download.md"
    title: "The historical copy in docs/"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-05T11:00:00Z"
---
On 2026-12-04, the `v0.2.13` audit downloaded
`acpilot-cli-aarch64-apple-darwin.tar.gz`, which is 17,261,953 bytes. Six attempts
wrote a short file instead: 81,079, 612,480, 1,314,368, 860,736, 3,601,536 and
277,687 bytes. `curl` ended each one the same way:

```
curl: (56) OpenSSL SSL_read: OpenSSL/3.0.13: error:0A000119:SSL routines::decryption failed or bad record mac, errno 0
```

`gh release download` failed the same way and printed `local error: tls: bad record
MAC`.

## The asset was not the problem

The release stores a digest for each asset. All 20 lines of `sha256.sum` match the
stored digest of the asset they name. A short file says nothing about the bytes at
rest, because the connection dropped before the end. A file of the expected length
with the expected hash is the only proof of a whole asset.

## Ask for the file in ranges

The release server honors a byte range. Request one mebibyte at a time. Keep a piece
only when its length equals the length you requested, and join the pieces in order.
A short piece is then a retry rather than a corrupt archive.

```bash
url="https://github.com/skamansam/acpilot/releases/download/v0.2.13/acpilot-cli-aarch64-apple-darwin.tar.gz"
total=17261953   # the asset's `size`, from `gh release view`
chunk=1048576
start=0
n=0
mkdir -p parts
while [ "$start" -lt "$total" ]; do
  end=$((start + chunk - 1))
  [ "$end" -ge "$total" ] && end=$((total - 1))
  want=$((end - start + 1))
  n=$((n + 1))
  part=$(printf 'parts/%03d' "$n")
  ok=0
  for try in 1 2 3 4 5; do
    curl -fsSL --retry 2 --retry-all-errors -r "$start-$end" -o "$part" "$url" \
      && [ "$(stat -c%s "$part")" = "$want" ] && { ok=1; break; }
    sleep 1
  done
  [ "$ok" = 1 ] || { echo "piece $n: expected $want bytes"; exit 1; }
  start=$((end + 1))
done
cat parts/* > acpilot-cli-aarch64-apple-darwin.tar.gz
```

The 19 MB asset arrived as 17 pieces of that size. Each piece either had the
requested length, or the loop fetched it again. Set `total` from the asset's `size`. The loop
stops at that byte, so a wrong `total` fails a length test instead of writing a
truncated archive that looks complete.

## Check the result

```bash
gh release view v0.2.13 -R skamansam/acpilot --json assets \
  --jq '.assets[] | select(.name=="acpilot-cli-aarch64-apple-darwin.tar.gz") | .size'
sha256sum acpilot-cli-aarch64-apple-darwin.tar.gz
sha256sum -c acpilot-cli-aarch64-apple-darwin.tar.gz.sha256
tar -tzf acpilot-cli-aarch64-apple-darwin.tar.gz
```

The size must equal the asset's `size`. The hash must equal all three records of it:
the formula's `sha256`, the `sha256.sum` line and the `.sha256` sidecar. On
2026-12-04 the three agreed on `abb573a448d0f46853d7d71fb0041181d94e848ff3c9a0d8f8db6ef7a9bce73e`,
and `sha256sum -c` printed `OK`. The tar listing held `acpilot`, `install.json`,
`README.md`, `LICENSE-MIT` and `LICENSE-APACHE`.

## Compare the digests first

A digest comparison needs no large transfer, and it separates a bad asset from a bad
connection before anyone spends time on retries.

```bash
gh release view v0.2.13 -R skamansam/acpilot --json assets \
  --jq '.assets[] | [.name, .digest] | @tsv' > digests.tsv
```

```python
import pathlib

sums = {n: h for h, n in (line.split(' *', 1)
        for line in pathlib.Path('sha256.sum').read_text().splitlines() if line)}
digests = dict(line.split('\t')
        for line in pathlib.Path('digests.tsv').read_text().splitlines())
bad = [n for n, h in sums.items()
       if digests.get(n, '').split(':', 1)[-1] != h]
print('mismatches:', bad)
```

An empty list means the release holds the bytes that `sha256.sum` names. A name in
`bad` is an asset that arrived wrong at rest, and no download will repair it.

## What this note does not say

- It does not say GitHub served a bad asset. The digests, the formula and the rebuilt
  archive agree, and only the transport failed.
- It does not say the failure is common. It happened on one network path on one day,
  and plain downloads of this one 17 MB file failed six times there.
- It does not cover provenance. The `.sha256` says the bytes arrived whole, and the
  `.sig` beside it says who published the digest. `docs/release-key.md` describes that
  key. A ranged download answers neither question.
- It assumes the server honors `Range`. A server that ignores it sends the whole file.
  Each piece then fails its length test, and the loop stops with an error rather than
  writing a wrong archive.
