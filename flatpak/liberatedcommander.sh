#!/usr/bin/env bash
set -euo pipefail

APP_ID="io.github.yehonatanvishna.LiberatedCommander"
GAME_DIR="/app/share/liberatedcommander"
EXE_PATH="$GAME_DIR/liberatedcommander.exe"
BUILD_INFO="$GAME_DIR/build-info.txt"

export STEAM_COMPAT_DATA_PATH="${STEAM_COMPAT_DATA_PATH:-/var/data/proton}"
export STEAM_COMPAT_CLIENT_INSTALL_PATH="${STEAM_COMPAT_CLIENT_INSTALL_PATH:-/var/data/steam-client}"
export SteamAppId="${SteamAppId:-0}"
export SteamGameId="${SteamGameId:-0}"
export PROTONFIXES_DISABLE="${PROTONFIXES_DISABLE:-1}"
export WINEDEBUG="${WINEDEBUG:--all}"

find_proton() {
    if [[ -n "${PROTON_BIN:-}" && -x "${PROTON_BIN}" ]]; then
        printf '%s\n' "$PROTON_BIN"
        return 0
    fi
    local candidates=(
        "/app/share/steam/compatibilitytools.d/Proton-GE/proton"
    )
    local p
    for p in "${candidates[@]}" /app/share/steam/compatibilitytools.d/*/proton; do
        if [[ -x "$p" ]]; then
            printf '%s\n' "$p"
            return 0
        fi
    done
    return 1
}

usage() {
    cat <<EOF
LiberatedCommander (Standalone Open-Source 3D RTS)

Usage:
  flatpak run $APP_ID [WRAPPER_OPTIONS] [--] [GAME_ARGS...]

Wrapper options:
  -h, --help                Show this help message and exit
  --version                 Show build and Proton version info
  --check                   Verify Proton runtime and bundled game data
  --winecfg                 Open winecfg inside the sandboxed Proton prefix
  --proton-exec <CMD...>    Run a command inside the Proton prefix (proton runinprefix)
  --shell                   Open an interactive shell inside the Flatpak sandbox

Environment variables:
  PROTON_USE_WINED3D=1      Use WineD3D (OpenGL) instead of Proton's default DXVK (Vulkan)
  PROTON_LOG=1              Enable Proton runtime debug logs

Common game arguments (passed through to liberatedcommander.exe):
  -win                      Run in windowed mode
  -fullscreen               Run in fullscreen mode
  -xres <W> -yres <H>       Set resolution (e.g. -xres 1280 -yres 720)
  -quickstart               Skip splash screen and shell map
  -nologo                   Skip startup splash screen
  -mod <PATH>               Load mod .big file or directory
EOF
}

ensure_proton() {
    local p
    if ! p="$(find_proton)"; then
        echo "Error: Proton CompatibilityTool extension not found inside Flatpak." >&2
        echo "Install Proton-GE from Flathub with:" >&2
        echo "  flatpak install --user flathub com.valvesoftware.Steam.CompatibilityTool.Proton-GE" >&2
        exit 1
    fi
    mkdir -p "$STEAM_COMPAT_DATA_PATH" "$STEAM_COMPAT_CLIENT_INSTALL_PATH"
    printf '%s\n' "$p"
}

proton_version_str() {
    local p="$1"
    local vfile
    vfile="$(dirname "$p")/version"
    if [[ -f "$vfile" ]]; then
        awk '{print $2}' "$vfile"
    else
        basename "$(dirname "$p")"
    fi
}

CHECK_ONLY=false
GAME_ARGS=()

while [[ $# -gt 0 ]]; do
    case "$1" in
        -h|--help)
            usage
            exit 0
            ;;
        --version)
            if [[ -f "$BUILD_INFO" ]]; then
                cat "$BUILD_INFO"
            fi
            PROTON="$(ensure_proton)"
            echo "Proton: $(proton_version_str "$PROTON") ($PROTON)"
            exit 0
            ;;
        --check)
            CHECK_ONLY=true
            shift
            ;;
        --winecfg)
            PROTON="$(ensure_proton)"
            exec "$PROTON" runinprefix winecfg
            ;;
        --proton-exec)
            shift
            PROTON="$(ensure_proton)"
            exec "$PROTON" runinprefix "$@"
            ;;
        --shell)
            exec /bin/sh
            ;;
        --)
            shift
            GAME_ARGS+=("$@")
            break
            ;;
        *)
            GAME_ARGS+=("$1")
            shift
            ;;
    esac
done

PROTON="$(ensure_proton)"

if [[ "$CHECK_ONLY" == "true" ]]; then
    echo "App ID:          $APP_ID"
    echo "Game Dir:        $GAME_DIR"
    echo "Executable:      $EXE_PATH ($(stat -c '%s bytes' "$EXE_PATH"))"
    echo "BIG Archives:    $(find "$GAME_DIR" -maxdepth 1 -name '*.big' | wc -l)"
    echo "Cursors:         $(find "$GAME_DIR/data/cursors" -maxdepth 1 -iname '*.ani' 2>/dev/null | wc -l)"
    if [[ -f "$BUILD_INFO" ]]; then
        sed 's/^/Build Info:      /' "$BUILD_INFO"
    fi
    echo "Proton Version:  $(proton_version_str "$PROTON") ($PROTON)"
    echo "CompatData Path: $STEAM_COMPAT_DATA_PATH"
    exit 0
fi

WIN_GAME_DIR="$("$PROTON" getcompatpath "$GAME_DIR" | tr -d '\r\n')"
export WINEPATH="${WIN_GAME_DIR}${WINEPATH:+;$WINEPATH}"

LAUNCH_ARGS=()
HAS_CWD_FLAG=false
for arg in "${GAME_ARGS[@]}"; do
    case "${arg,,}" in
        -usecwd|-setcwd)
            HAS_CWD_FLAG=true
            ;;
    esac
done
if [[ "$HAS_CWD_FLAG" == "false" ]]; then
    LAUNCH_ARGS+=("-useCwd")
fi

cd "$GAME_DIR"
exec "$PROTON" waitforexitandrun "$EXE_PATH" "${LAUNCH_ARGS[@]}" "${GAME_ARGS[@]}"
