#!/usr/bin/env bash
# Start the tray daemon on a private session bus and exercise its D-Bus API.
# Usage: smoke-rpc.sh <outtakesd> <logfile>
set -euo pipefail

daemon=${1:?usage: smoke-rpc.sh <outtakesd> <logfile>}
log=${2:?usage: smoke-rpc.sh <outtakesd> <logfile>}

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
cat >"$tmp/fakebin/gsr-cli" <<'EOF'
#!/bin/sh
# Arguments: -ipc <sock> save-replay <seconds>
sock="$2"
dir=$(dirname "$sock")
out="$dir/saved.mp4"
if command -v ffmpeg >/dev/null 2>&1; then
  ffmpeg -hide_banner -loglevel error -y \
    -f lavfi -i "color=c=blue:s=160x90:d=2" \
    -f lavfi -i "sine=frequency=440:duration=2" \
    -c:v libx264 -pix_fmt yuv420p -c:a aac -shortest "$out"
  printf '%s\n' "$out"
else
  exit 1
fi
EOF
chmod +x "$tmp/fakebin/"*
export PATH="$tmp/fakebin:$PATH"

"$daemon" >"$log" 2>&1 &
pid=$!
cleanup() {
	kill "$pid" 2>/dev/null || true
	wait "$pid" 2>/dev/null || true
	rm -rf "$tmp"
}
trap cleanup EXIT

dest=io.github.metruzanca.Outtakes.Daemon
path=/io/github/metruzanca/Outtakes/Daemon
iface=io.github.metruzanca.Outtakes.Daemon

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
expect "$clips" '\[\]'

settings=$(call GetSettings)
expect "$settings" '"clip_seconds":30'
expect "$settings" '"key":"F9"'
expect "$settings" '"name":"default_input"'

# Wait for the fake recorder to start before asking for a save.
for _ in $(seq 1 50); do
	if call Status | grep -q '"healthy":true'; then
		break
	fi
	sleep 0.1
done

call SaveClip >/dev/null
call SaveClip >/dev/null
clips=''
count=0
for _ in $(seq 1 120); do
	clips=$(call ListClips)
	count=$( (printf '%s' "$clips" | grep -o '"active_file"' || true) | wc -l)
	if [ "$count" -ge 2 ]; then
		break
	fi
	sleep 0.25
done
if [ "$count" -lt 2 ]; then
	echo "expected two queued clips, got $count: $clips" >&2
	cat "$log" >&2
	exit 1
fi
expect "$clips" '"active_file"'
expect "$clips" '"Mix"'
ids=$(printf '%s\n' "$clips" | grep -o '"id":"[^"]*"' | sed 's/^"id":"//; s/"$//' | sort -u)
id=$(printf '%s\n' "$ids" | sed -n '1p')
id2=$(printf '%s\n' "$ids" | sed -n '2p')
if [ -z "$id" ] || [ -z "$id2" ] || [ "$id" = "$id2" ]; then
	echo "expected two distinct clip ids, got: $ids from $clips" >&2
	cat "$log" >&2
	exit 1
fi

updated=$(call UpdateClip "$id" "Smoke Title" "Smoke Game" "test, smoke")
expect "$updated" '"title":"Smoke Title"'
expect "$updated" '"game":"Smoke Game"'

trimmed=$(call TrimClip "$id" 0.2 1.2)
expect "$trimmed" '_v2.mp4'
trimmed_id=$(printf '%s\n' "$trimmed" | sed -n 's/.*"id":"\([^"]*\)".*/\1/p' | head -1)
if [ "$trimmed_id" != "$id" ]; then
	echo "trim returned unexpected id: $trimmed" >&2
	exit 1
fi

restored=$(call RestoreClipVersion "$id" "$id.mp4")
expect "$restored" "\"active_file\":\"$id.mp4\""

call SetSettings "$(call GetSettings | python3 -c 'import json,sys; raw=sys.stdin.read(); raw=raw[raw.index("{") : raw.rindex("}")+1]; raw=raw.replace("\\\"", "\""); d=json.loads(raw); cfg=d["config"]; cfg["recording"]["fps"]=30; print(json.dumps({"config":cfg}))')"
settings=$(call GetSettings)
expect "$settings" '"fps":30'

call DeleteClip "$id" >/dev/null
call DeleteClip "$id2" >/dev/null
clips=$(call ListClips)
expect "$clips" '\[\]'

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
