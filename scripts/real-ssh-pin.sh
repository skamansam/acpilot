#!/usr/bin/env bash
# Prove the helper pin against a real sshd.
#
# A fake transport proves the ladder and says nothing about quoting, base64 or the
# digest command. A wrapper drops what a real client would send. This starts a
# throwaway server on a loopback port with a fresh host key and client key. It runs
# the ignored suite, then removes both on exit.
#
# Needs `sshd` and `ssh-keygen` on PATH. It changes nothing outside a temporary
# directory and binds one loopback port.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

# An absolute path: `sshd` re-execs itself and refuses a bare name on PATH.
sshd_bin=$(command -v "${ACPILOT_SSHD:-sshd}")
work=$(mktemp -d)
cleanup() {
    if [ -f "$work/sshd.pid" ]; then
        kill "$(cat "$work/sshd.pid")" 2>/dev/null || true
    fi
    rm -rf "$work"
}
trap cleanup EXIT

ssh-keygen -q -t ed25519 -N '' -f "$work/host_key"
ssh-keygen -q -t ed25519 -N '' -f "$work/client_key"
cp "$work/client_key.pub" "$work/authorized_keys"
chmod 600 "$work/authorized_keys"

# A free port: bind it, read the number, release it. The server takes it a moment
# later, and the retry loop below covers the gap.
port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()')

cat > "$work/sshd_config" <<EOF
Port $port
ListenAddress 127.0.0.1
HostKey $work/host_key
PidFile $work/sshd.pid
AuthorizedKeysFile $work/authorized_keys
PasswordAuthentication no
KbdInteractiveAuthentication no
UsePAM no
PubkeyAuthentication yes
StrictModes no
LogLevel ERROR
EOF

"$sshd_bin" -f "$work/sshd_config" -E "$work/sshd.log"

ready=0
for _ in $(seq 1 50); do
    if ssh -p "$port" -i "$work/client_key" -o StrictHostKeyChecking=no \
        -o UserKnownHostsFile=/dev/null -o BatchMode=yes 127.0.0.1 true 2>/dev/null; then
        ready=1
        break
    fi
    sleep 0.2
done
if [ "$ready" = 0 ]; then
    echo "the throwaway sshd never answered on 127.0.0.1:$port" >&2
    cat "$work/sshd.log" >&2
    exit 1
fi

ACPILOT_REAL_SSH_PORT="$port" \
ACPILOT_REAL_SSH_KEY="$work/client_key" \
    cargo nextest run -p acpilotd --test helper_pin_real_ssh --run-ignored all
