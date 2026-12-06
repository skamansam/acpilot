#!/usr/bin/env bash
# Create the annotated, signed tag a release publishes under.
#
#   scripts/release-tag.sh <tag> <commit>
#
# Two pieces of configuration, both repository-level (ADR 0011 D4):
#
#   ACPILOT_SIGNING_KEY      the private key, PKCS#8 PEM, as `release.yml` has it
#   ACPILOT_RELEASE_PUBKEY   the public key, 64 hex characters
#
# One key signs everything a release claims: every archive's `.sha256` and the tag
# that names the commit. A person checks both with the public key the binary
# carries, so a tag signed by some other key proves nothing.
#
# Git signs through `ssh-keygen` when `gpg.format` is `ssh`, and `ssh-keygen` reads
# OpenSSH private keys rather than PKCS#8 PEM. The command therefore wraps the key's
# 32-byte seed into the OpenSSH format in a temporary directory, and removes the
# directory when it ends. The seed is the tail of the PEM's DER body, and `openssl`
# reads the public half out of the same file.
#
# # The rotation window
#
# The command checks the signature against the key that made it, and `openssl` reads
# that public half from the same PEM. Checking against `ACPILOT_RELEASE_PUBKEY`
# instead would stop the bridge release a rotation needs. That release embeds the new
# key while the old one still signs. The pairing is deliberate, and `signing-key.md`
# has the rotation steps. A mismatch is therefore a note on stderr rather than a
# failure.
#
# This command checks the signature before it exits, so a release never pushes a tag
# that its own key rejects.
set -euo pipefail

cd "$(dirname "$0")/.."

usage="usage: $0 <tag> <commit>"

if [ "$#" -ne 2 ]; then
  echo "$usage" >&2
  exit 2
fi

tag=$1
commit=$2

case "$tag" in
  v[0-9]*.[0-9]*.[0-9]*) ;;
  *)
    echo "$tag is not a version tag (vX.Y.Z)" >&2
    exit 2
    ;;
esac

if [ -z "${ACPILOT_SIGNING_KEY:-}" ]; then
  echo "ACPILOT_SIGNING_KEY is not set, so the tag cannot be signed." >&2
  echo "site/src/content/docs/developers/releases/signing-key.md says how to make it." >&2
  exit 1
fi

if [ -z "${ACPILOT_RELEASE_PUBKEY:-}" ]; then
  echo "ACPILOT_RELEASE_PUBKEY is not set, so a rotation cannot be named." >&2
  exit 1
fi

if ! command -v openssl >/dev/null 2>&1; then
  echo "openssl is not on PATH, so the signing key's public half cannot be read." >&2
  exit 1
fi

if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
  echo "$tag already exists. A release names a tag that no other has made." >&2
  exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

printf '%s\n' "$ACPILOT_SIGNING_KEY" > "$work/release.pem"

# The public half of the key that is about to sign. This is the pair the tag is
# checked against, because it is the pair that made the signature.
derived_hex=$(openssl pkey -in "$work/release.pem" -pubout -outform DER 2>/dev/null \
  | tail -c 32 | od -An -tx1 -v | tr -d ' \n')
if [ "${#derived_hex}" -ne 64 ]; then
  echo "the signing key has no 32-byte public half, so it is not an ed25519 key" >&2
  exit 1
fi

expected=$(printf '%s' "$ACPILOT_RELEASE_PUBKEY" | tr 'A-F' 'a-f')
if [ "$derived_hex" != "$expected" ]; then
  echo "note: the signing key is not ACPILOT_RELEASE_PUBKEY. That is the rotation" >&2
  echo "window: these binaries carry the next key while this one signs the release." >&2
fi

# The seed and the public half in one file git can read. `ssh-keygen` writes no
# passphrase-protected key from here, and the file lives only inside `$work`.
python3 - "$work/release.pem" "$derived_hex" "$work/release.key" <<'PY'
import base64
import struct
import sys

pem_path, pub_hex, out_path = sys.argv[1:4]

text = open(pem_path, encoding="ascii").read()
body = "".join(
    line for line in text.splitlines() if line and not line.startswith("-----")
)
der = base64.b64decode(body)
# An ed25519 PKCS#8 document ends with the 32-byte seed.
if len(der) < 32:
    sys.exit("the private key is shorter than an ed25519 seed")
seed = der[-32:]

public = bytes.fromhex(pub_hex)
if len(public) != 32:
    sys.exit(f"the public half is {len(public)} bytes, not 32")

def string(data: bytes) -> bytes:
    return struct.pack(">I", len(data)) + data

public_blob = string(b"ssh-ed25519") + string(public)

check = 0x5AC0DE55  # any value, as long as its two halves match
private = (
    struct.pack(">II", check, check)
    + string(b"ssh-ed25519")
    + string(public)
    + string(seed + public)
    + string(b"acpilot release")
)
# OpenSSH pads the private section to eight bytes with 1, 2, 3, ...
padding = 1
while len(private) % 8:
    private += bytes([padding])
    padding += 1

key = (
    b"openssh-key-v1\0"
    + string(b"none")  # cipher
    + string(b"none")  # key derivation
    + string(b"")  # key derivation options
    + struct.pack(">I", 1)  # one key
    + string(public_blob)
    + string(private)
)

encoded = base64.b64encode(key).decode("ascii")
lines = [encoded[i : i + 70] for i in range(0, len(encoded), 70)]
with open(out_path, "w", encoding="ascii") as handle:
    handle.write("-----BEGIN OPENSSH PRIVATE KEY-----\n")
    handle.write("\n".join(lines))
    handle.write("\n-----END OPENSSH PRIVATE KEY-----\n")
PY

chmod 600 "$work/release.key"

# The wrapping is only right if `ssh-keygen` reads the same public key out of it.
# A mismatch here is a wrong seed, and a tag signed with it would be a signature
# nobody can check.
derived=$(ssh-keygen -y -f "$work/release.key" | awk '{ print $2 }')
# The public key in the shape `ssh-keygen -Y verify` and git read.
python3 - "$work/release.pub" "$derived_hex" <<'PY'
import base64
import struct
import sys

path, pub_hex = sys.argv[1:3]
public = bytes.fromhex(pub_hex)
blob = struct.pack(">I", 11) + b"ssh-ed25519" + struct.pack(">I", 32) + public
line = "acpilot-release ssh-ed25519 " + base64.b64encode(blob).decode() + "\n"
with open(path, "w", encoding="ascii") as handle:
    handle.write(line)
PY

readable=$(awk '{ print $3 }' "$work/release.pub")
if [ "$derived" != "$readable" ]; then
  echo "the OpenSSH key and the public half do not describe one pair" >&2
  exit 1
fi

git config user.name "acpilot release"
git config user.email "noreply@github.com"

# The tag names the commit the release built, not whatever HEAD happens to be.
git -c gpg.format=ssh -c user.signingkey="$work/release.key" \
  tag -s "$tag" "$commit" -m "Acpilot ${tag#v}"

if ! git -c gpg.format=ssh -c gpg.ssh.allowedSignersFile="$work/release.pub" \
  verify-tag "$tag"; then
  echo "$tag does not verify with the key that signed it, so it is not pushed" >&2
  exit 1
fi

echo "signed $tag at $commit"
