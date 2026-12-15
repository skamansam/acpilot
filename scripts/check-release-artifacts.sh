#!/usr/bin/env bash
# Assert the artifact set a release is about to publish: every installer verifies
# every archive, and every archive carries `install.json`.
#
# `cargo xtask dist` makes these files. It refuses a shell installer that verifies no
# archive, and it writes the digests and the marker into the PowerShell script. This
# reads what the release uploaded, not what the task meant to write. A dist template
# change, an archive built without `install.json`, or a sidecar that never reached the
# artifact passes the build and reaches a user's terminal. `release.yml` runs this
# before `publish`, so a release in that state does not go out.
#
# Usage:
#   scripts/check-release-artifacts.sh [--dist DIR]
#
# DIR defaults to `target/distrib`. The job that runs this downloads the archives,
# their `.sha256` sidecars and the `global` artifact into one directory, which is the
# layout `cargo xtask dist` leaves behind.

set -euo pipefail

dist=target/distrib
while [ "$#" -gt 0 ]; do
    case "$1" in
        --dist)
            dist=${2:?--dist needs a directory}
            shift 2
            ;;
        -h | --help)
            sed -n '2,17p' "$0"
            exit 0
            ;;
        *)
            echo "unknown argument: $1" >&2
            exit 2
            ;;
    esac
done

failures=0

note() {
    echo "    $*"
}

fail() {
    echo "==> artifacts: $*" >&2
    failures=$((failures + 1))
}

shopt -s nullglob
archives=()
for path in "$dist"/*.tar.gz "$dist"/*.zip; do
    name=${path##*/}
    # The global build makes one source tarball for every program, so it belongs to
    # no installer and installs nothing.
    [ "$name" = "source.tar.gz" ] && continue
    archives+=("$path")
done
installers=("$dist"/*-installer.sh "$dist"/*-installer.ps1)

if [ "${#archives[@]}" -eq 0 ]; then
    echo "==> artifacts: no archive in $dist, so nothing here is what a release ships" >&2
    exit 1
fi
if [ "${#installers[@]}" -eq 0 ]; then
    echo "==> artifacts: no installer in $dist, and dist-workspace.toml asks for two" >&2
    exit 1
fi

# The digest each archive publishes, as `sha256sum` writes it: the hex digest, two
# spaces, then the file name. An empty answer is a sidecar this cannot read, which
# the caller reports rather than skipping.
digest_of() {
    local sidecar="$dist/$1.sha256"
    [ -s "$sidecar" ] || return 0
    cut -c1-64 "$sidecar"
}

# How many archives this build holds for one program. Every one of them must be
# verified, so this is the number an installer is held to.
archives_of() {
    local program=$1 path name count=0
    for path in "${archives[@]}"; do
        name=${path##*/}
        case "$name" in
            "$program"-*) count=$((count + 1)) ;;
        esac
    done
    printf '%s\n' "$count"
}

# The archive's member list, without unpacking it. `.zip` is what a Windows release
# ships and `unzip` is not on every runner, so Python reads that one.
members_of() {
    local path=$1
    case "$path" in
        *.zip)
            python3 - "$path" <<'PY'
import sys
import zipfile

with zipfile.ZipFile(sys.argv[1]) as archive:
    for member in archive.namelist():
        print(member)
PY
            ;;
        *)
            tar -tzf "$path"
            ;;
    esac
}

# One archive: the sidecar beside it has to match it, and the archive has to carry the
# marker. `dist` packs `install.json` into the archive and hashes the result. An
# archive without one installs a copy that cannot say how it arrived.
for path in "${archives[@]}"; do
    name=${path##*/}
    sidecar="$name.sha256"
    if [ ! -s "$dist/$sidecar" ]; then
        fail "$name has no .sha256 beside it, so its installer has no digest to check"
        continue
    fi
    if ! (cd "$dist" && sha256sum -c --quiet "$sidecar"); then
        fail "$name does not match the digest in $sidecar"
    fi
    # A tarball's members sit under a directory named for the archive. A zip's sit at
    # the root. So the marker is at the top of one and one level down in the other.
    # Which is which is dist's business. That it is in the archive is ours.
    if ! members_of "$path" | sed 's|.*/||' | grep -qx 'install.json'; then
        fail "$name carries no install.json, so a copy it installs cannot update itself"
        continue
    fi
    note "$name matches its digest and carries install.json"
done

# A shell installer: dist writes one `case` branch per archive with `_zip_ext=`, and
# `_checksum_style=` only when it had the archive's digest to write. A branch without
# the second line hands `tar` a download nothing checked.
check_shell_installer() {
    local path=$1 name=$2 program=$3 text named verified present
    text=$(<"$path")
    named=$(grep -c '^[[:space:]]*_zip_ext=' <<<"$text" || true)
    verified=$(grep -c '^[[:space:]]*_checksum_style=' <<<"$text" || true)
    present=$(archives_of "$program")
    if [ "$present" -eq 0 ]; then
        fail "$name installs $program and this build has no archive for it"
        return
    fi
    if [ "$named" -ne "$present" ] || [ "$verified" -ne "$present" ]; then
        fail "$name names $named archive(s) and verifies $verified, but this build has $present for $program"
        return
    fi
    if ! grep -q '_acpilot_state' <<<"$text"; then
        fail "$name writes no marker, so a copy it installs cannot update itself"
    fi
    if ! grep -q 'install.json' <<<"$text"; then
        fail "$name never writes install.json, which is the marker it should leave"
    fi
    note "$name verifies $verified archive(s) for $program and leaves a marker"
}

# A PowerShell installer: its template unpacks the download without hashing it. The
# table `mark_windows_installer` writes is the only check it has. Every archive this
# build holds for the program appears there by name, with its digest. A missing entry
# refuses every download, so the installer installs nothing.
check_powershell_installer() {
    local path=$1 name=$2 program=$3 text present=0 count=0 archive base digest
    text=$(<"$path")
    if ! grep -q '\$acpilot_archive_checksums' <<<"$text"; then
        fail "$name has no digest table, so it unpacks a download nothing checked"
    fi
    if ! grep -q 'Get-FileHash' <<<"$text"; then
        fail "$name never hashes the download it unpacks"
    fi
    if ! grep -q '\$acpilot_state' <<<"$text"; then
        fail "$name writes no marker, so a copy it installs cannot update itself"
    fi
    for archive in "${archives[@]}"; do
        base=${archive##*/}
        case "$base" in
            "$program"-*) ;;
            *) continue ;;
        esac
        present=$((present + 1))
        digest=$(digest_of "$base")
        if [ -z "$digest" ]; then
            fail "$base has no readable .sha256, so $name cannot verify it"
            continue
        fi
        if ! grep -qF "\"$base\"" <<<"$text"; then
            fail "$name does not name $base, so it cannot install that target"
            continue
        fi
        if ! grep -qF "$digest" <<<"$text"; then
            fail "$name does not carry the published digest of $base"
            continue
        fi
        count=$((count + 1))
    done
    note "$name carries $count of $present archive digest(s) for $program and leaves a marker"
}

shell_installers=0
powershell_installers=0
for path in "${installers[@]}"; do
    name=${path##*/}
    case "$name" in
        *-installer.sh)
            program=${name%-installer.sh}
            check_shell_installer "$path" "$name" "$program"
            shell_installers=$((shell_installers + 1))
            ;;
        *-installer.ps1)
            program=${name%-installer.ps1}
            check_powershell_installer "$path" "$name" "$program"
            powershell_installers=$((powershell_installers + 1))
            ;;
    esac
done

# dist-workspace.toml asks for both installers, and each one is the only way its
# platform has to install. A release with one of them missing is half a release.
if [ "$shell_installers" -eq 0 ]; then
    fail "$dist has no shell installer and dist-workspace.toml asks for one"
fi
if [ "$powershell_installers" -eq 0 ]; then
    fail "$dist has no PowerShell installer and dist-workspace.toml asks for one"
fi

if [ "$failures" -ne 0 ]; then
    echo "==> artifacts: $failures problem(s), so this set is not one to publish" >&2
    exit 1
fi
echo "==> artifacts: ${#archives[@]} archive(s) and ${#installers[@]} installer(s) verified"
