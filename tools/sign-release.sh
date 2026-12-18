#!/usr/bin/env bash
# Sign Laurel's installer for the updater and write the manifest of its update channel
# (Phase 4, stage 6, item 5). Run it in your own terminal: it asks for the password of
# the project's private key, which never goes in the repository.
#
# It signs the newest installer from tools/installer.sh with its version (the app
# requires the signed version, plugins.updater.requireSignedVersion), and writes
# target/laurel-release/ with the installer, its .sig and the manifest, and shows the
# installer's SHA-256 for the version's page. The version chooses the channel: one with
# a suffix, such as 1.1.0-rc.1, is a test version (latest-test.json), and one without
# is a stable version (latest.json). The manifest goes to the "updates" release of the
# public repository (the endpoint in tauri.conf.json), in the place of the one there:
# save that one first, because giving it back is how to stop offering a version. The
# installer and its .sig go to the release v<version>, where the manifest points.
#
# Usage: tools/sign-release.sh [--channel stable|test] [--key FILE] [--notes TEXT]
#   --channel    this channel, whatever the version says: 0.1.0-rc.19 goes to the stable
#                one, the only one that rc.18 asks
#   default key: ~/.tauri/laurel.key (its public half, FILE.pub, must match tauri.conf.json)
set -euo pipefail

# The Windows user, unless WINUSER says otherwise.
WINUSER=${WINUSER:-$(cd /mnt/c && cmd.exe /c 'echo %USERNAME%' 2>/dev/null | tr -d '\r')}
ROOT=$(cd "$(dirname "$0")/.." && pwd)
REPO=https://github.com/GabriPires/laurel
key=$HOME/.tauri/laurel.key
notes=""
asked=""
usage() { echo "usage: tools/sign-release.sh [--channel stable|test] [--key FILE] [--notes TEXT]" >&2; exit 2; }
while [ $# -gt 0 ]; do
  case "$1" in
    --channel) asked=${2:-}; case "$asked" in stable|test) shift 2 ;; *) usage ;; esac ;;
    --key) key=$2; shift 2 ;;
    --notes) notes=$2; shift 2 ;;
    *) usage ;;
  esac
done

export PATH=$HOME/.cargo/bin:$PATH
[ -f "$key" ] || { echo "[sign] no private key at $key: cargo tauri signer generate -w $key" >&2; exit 1; }
configured=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["plugins"]["updater"]["pubkey"])' "$ROOT/app/tauri.conf.json")
[ "$(cat "$key.pub")" = "$configured" ] || { echo "[sign] $key.pub is not the public key in app/tauri.conf.json" >&2; exit 1; }

setup=$(ls -t /mnt/c/Users/$WINUSER/laurel-dev/Laurel_*_x64-setup.exe | head -1)
name=$(basename "$setup")
version=${name#Laurel_}
version=${version%_x64-setup.exe}

# The version decides the channel (app.updates), and not whoever signs: a test version
# on the stable channel would reach everyone.
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] || { echo "[sign] $name: \"$version\" is not a version" >&2; exit 1; }
suffix=${BASH_REMATCH[1]:-}
if [ -n "$suffix" ]; then channel=test why="$version has the suffix $suffix"; else channel=stable why="$version has no suffix"; fi
if [ -n "$asked" ] && [ "$asked" != "$channel" ]; then
  why="--channel $asked was given; by its version, $version would go to the $channel channel"
  channel=$asked
fi
# The manifest's name is the one the app asks for: the stable channel's is in its
# configuration, and the test channel's in the rules of the updates.
if [ "$channel" = stable ]; then
  manifest=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["plugins"]["updater"]["endpoints"][0].rsplit("/", 1)[1])' "$ROOT/app/tauri.conf.json")
else
  manifest=$(sed -n 's/^const TEST_MANIFEST: &str = "\(.*\)";$/\1/p' "$ROOT/app/core/src/updates.rs")
fi
[[ $manifest == *.json ]] || { echo "[sign] the app's name of the $channel channel's manifest was not found" >&2; exit 1; }

out=$ROOT/target/laurel-release
rm -rf "$out" && mkdir -p "$out"
cp "$setup" "$out/"
echo "[sign] signing $name for version $version"
echo "[sign] channel: $channel ($manifest), because $why"
cargo tauri signer sign -f "$key" --app-version "$version" "$out/$name"

python3 -I - "$out" "$name" "$version" "$REPO" "$notes" "$manifest" <<'EOF'
import datetime, json, pathlib, sys
out, name, version, repo, notes, manifest = pathlib.Path(sys.argv[1]), *sys.argv[2:]
content = {
    "version": version,
    "notes": notes,
    "pub_date": datetime.datetime.now(datetime.timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z"),
    "platforms": {
        "windows-x86_64": {
            "signature": (out / f"{name}.sig").read_text().strip(),
            "url": f"{repo}/releases/download/v{version}/{name}",
        }
    },
}
(out / manifest).write_text(json.dumps(content, indent=2) + "\n")
EOF
echo "[sign] $out: $name, $name.sig and $manifest, for the $channel channel (installer at $REPO/releases/download/v$version/$name)"
echo "[sign] for the page of the version, the installer's SHA-256:"
sha256sum "$out/$name" | cut -d' ' -f1
