#!/usr/bin/env bash
# Usage:
#   ./ops.sh build [debug|release]            build (default: debug)
#   ./ops.sh run [debug|release] [args]       build + run in the current dir
#   ./ops.sh pack                             release build into .install/bin
#   ./ops.sh install                          pack, then copy into ${CARGO_INSTALL_ROOT:-~/.cargo}/bin
#   ./ops.sh usage                            show this help
#   ./ops.sh a + b                            chain: run in order, stop at the first failure
set -euo pipefail
step=() chain=
run_step() {
  ((${#step[@]})) || return 0
  bash "$0" "${step[@]}" || { echo "Stopped: '${step[*]}' failed." >&2; exit 1; }
  step=()
}
for a in "$@"; do
  if [[ "$a" == + ]]; then chain=1; run_step; else step+=("$a"); fi
done
if [ -n "$chain" ]; then run_step; exit 0; fi
# No cd: `run` must open the project file of the folder the caller is in.
root="$(cd "$(dirname "$0")" && pwd)"
manifest="$root/Cargo.toml"
case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*) exe=tui-workspace.exe command=workspace.exe ;;
  *) exe=tui-workspace command=workspace ;;
esac

usage() { sed -n '2,8p' "$0" | sed 's/^# //'; }

# Sets $flags for cargo; exits on a bad profile.
set_profile() {
  case "$1" in
    debug) flags=() ;;
    release) flags=(--release) ;;
    *) echo "unknown profile: $1 (use debug or release)" >&2; exit 1 ;;
  esac
}

cmd="${1:-}"
shift || true
case "$cmd" in
  build)
    set_profile "${1:-debug}"
    cargo build --manifest-path "$manifest" --workspace "${flags[@]}"
    ;;
  run)
    profile=debug
    if [[ "${1:-}" == debug || "${1:-}" == release ]]; then profile="$1"; shift; fi
    set_profile "$profile"
    cargo build --manifest-path "$manifest" --workspace "${flags[@]}"
    "$root/target/$profile/$exe" "$@"
    ;;
  pack)
    cargo build --manifest-path "$manifest" --workspace --release
    mkdir -p "$root/.install/bin"
    cp "$root/target/release/$exe" "$root/.install/bin/"
    echo "packed: $root/.install/bin/$exe"
    ;;
  install)
    bash "$0" pack
    dest="${CARGO_INSTALL_ROOT:-${CARGO_HOME:-$HOME/.cargo}}/bin"
    mkdir -p "$dest"
    # A running program cannot be overwritten, but it can be renamed.
    if [ -e "$dest/$command" ]; then mv "$dest/$command" "$dest/$command.old.$$"; fi
    cp "$root/.install/bin/$exe" "$dest/$command" # short name to type
    rm -f "$dest/$command".old.* 2>/dev/null || true # Windows keeps running ones; the next install removes them
    echo "installed: $dest/$command"
    ;;
  usage | "") usage ;;
  *)
    echo "unknown command: $cmd" >&2
    usage >&2
    exit 1
    ;;
esac
