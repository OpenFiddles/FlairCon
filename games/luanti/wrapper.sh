#!/bin/sh
# FlairCon launcher for Luanti (Debian 5.15.2 build, bundled libs+data).
# Layout inside the extracted .airp:
#   files/bin/luanti      this wrapper (entrypoint)
#   files/bin/luanti-bin  real Luanti binary (finds ../share/luanti)
#   files/lib/luanti/     bundled shared libraries Debian build needs
#   files/share/luanti/   game data incl. Minetest Game
set -eu
BIN_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
FILES_DIR=$(CDPATH= cd -- "$BIN_DIR/.." && pwd)
chmod +x "$BIN_DIR/luanti-bin" 2>/dev/null || true
export LD_LIBRARY_PATH="$FILES_DIR/lib/luanti${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
USER_DIR="${FLAIRCON_LUANTI_USER:-$HOME/.local/share/flaircon/luanti}"
mkdir -p "$USER_DIR"
export MINETEST_USER_PATH="$USER_DIR"
export MINETEST_GAME_PATH="$FILES_DIR/share/luanti/games"
exec "$BIN_DIR/luanti-bin" "$@"
