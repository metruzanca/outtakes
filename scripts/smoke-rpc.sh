#!/usr/bin/env bash
# Start the tray daemon on a private session bus and exercise its D-Bus API.
# Usage: smoke-rpc.sh <clipd> <logfile>
set -euo pipefail

daemon=${1:?usage: smoke-rpc.sh <clipd> <logfile>}
log=${2:?usage: smoke-rpc.sh <clipd> <logfile>}

tmp=$(mktemp -d)
export HOME="$tmp/home"
export XDG_CONFIG_HOME="$tmp/config"
export XDG_CACHE_HOME="$tmp/cache"
export XDG_DATA_HOME="$tmp/data"
export XDG_RUNTIME_DIR="$tmp/run"
mkdir -p "$HOME" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME" "$XDG_DATA_HOME" "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"

# Fake gpu-screen-recorder so the smoke test never captures the real screen.
mkdir -p "$tmp/fakebin"
cat >"$tmp/fakebin/gpu-screen-recorder" <<'EOF'
#!/bin/sh
case "$1" in
  --list-audio-devices)
    printf 'default_output|Default output\ndefault_input|Default input\n'
    exit 0
    ;;
  --list-application-audio)
    printf 'spotify\n'
    exit 0
    ;;
esac
trap 'exit 0' TERM INT
while true; do sleep 1; done
EOF
chmod +x "$tmp/fakebin/gpu-screen-recorder"
export PATH="$tmp/fakebin:$PATH"

"$daemon" >"$log" 2>&1 &
pid=$!
cleanup() {
	kill "$pid" 2>/dev/null || true
	wait "$pid" 2>/dev/null || true
	rm -rf "$tmp"
}
trap cleanup EXIT

dest=io.github.metruzanca.Clip.Daemon
path=/io/github/metruzanca/Clip/Daemon
iface=io.github.metruzanca.Clip.Daemon

call() {
	gdbus call --session --dest "$dest" --object-path "$path" --method "$iface.$1" "${@:2}"
}

ready=
for _ in $(seq 1 50); do
	if call Status >/dev/null 2>&1; then
		ready=1
		break
	fi
	if ! kill -0 "$pid" 2>/dev/null; then
		echo "daemon exited before answering Status:" >&2
		cat "$log" >&2
		exit 1
	fi
	sleep 0.1
done
if [ -z "$ready" ]; then
	echo "daemon did not answer Status:" >&2
	cat "$log" >&2
	exit 1
fi

expect() {
	normalized=$(printf '%s\n' "$1" | sed 's/\\"/"/g')
	if ! printf '%s\n' "$normalized" | grep -q "$2"; then
		echo "expected $2 in: $(printf '%s' "$1" | cut -c1-240)" >&2
		exit 1
	fi
}

status=$(call Status)
expect "$status" '"version":"0.1.0"'
expect "$status" '"hotkey":"F9"'

clips=$(call ListClips)
expect "$clips" '^(\[\]'

settings=$(call GetSettings)
expect "$settings" '"clip_seconds":30'
expect "$settings" '"key":"F9"'
expect "$settings" '"name":"default_input"'

call Quit >/dev/null
for _ in $(seq 1 50); do
	if ! kill -0 "$pid" 2>/dev/null; then
		break
	fi
	sleep 0.1
done
if kill -0 "$pid" 2>/dev/null; then
	echo "daemon did not quit" >&2
	exit 1
fi

echo "RPC smoke test passed"
