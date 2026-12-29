#!/bin/sh
# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

# AetherUX Universal Installer
# Usage: curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh && sh install.sh
#    or: sh install.sh [options]
#
# --flavor mcp installs only the tools that compile, validate, render, fit and fix SwiftUI, Jetpack
# Compose, Flutter and React (one binary plus fonts, no Python or build toolchains):
#   curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh && sh install.sh --flavor mcp

set -e

# Default settings
DEFAULT_INSTALL_DIR="$HOME/.aether"
DEFAULT_VERSION="latest"
DEFAULT_PROVIDER="github"
DEFAULT_GITHUB_REPO="google/aetherux"
DEFAULT_GCS_BUCKET="aether-releases"
DEFAULT_FLAVOR="full"

INSTALL_DIR="${AETHER_INSTALL_DIR:-$DEFAULT_INSTALL_DIR}"
VERSION="${AETHER_VERSION:-$DEFAULT_VERSION}"
PROVIDER="${AETHER_PROVIDER:-$DEFAULT_PROVIDER}"
BASE_URL="${AETHER_BASE_URL:-}"
LOCAL_ARCHIVE="${AETHER_LOCAL_ARCHIVE:-}"
NO_MODIFY_PATH="${AETHER_NO_MODIFY_PATH:-0}"
FLAVOR="${AETHER_FLAVOR:-$DEFAULT_FLAVOR}"
DRY_RUN=0
VERBOSE=0

# Colors for terminal output
if [ -t 1 ]; then
    ESC="$(printf '\033')"
    COLOR_RESET="${ESC}[0m"
    COLOR_BOLD="${ESC}[1m"
    COLOR_CYAN="${ESC}[36m"
    COLOR_GREEN="${ESC}[32m"
    COLOR_YELLOW="${ESC}[33m"
    COLOR_RED="${ESC}[31m"
else
    COLOR_RESET=""
    COLOR_BOLD=""
    COLOR_CYAN=""
    COLOR_GREEN=""
    COLOR_YELLOW=""
    COLOR_RED=""
fi

log_info() {
    printf "%b[INFO]%b %b\n" "${COLOR_CYAN}" "${COLOR_RESET}" "$1"
}

log_success() {
    printf "%b[SUCCESS]%b %b\n" "${COLOR_GREEN}" "${COLOR_RESET}" "$1"
}

log_warn() {
    printf "%b[WARN]%b %b\n" "${COLOR_YELLOW}" "${COLOR_RESET}" "$1"
}

log_error() {
    printf "%b[ERROR]%b %b\n" "${COLOR_RED}" "${COLOR_RESET}" "$1" >&2
}

print_help() {
    cat <<EOF
AetherUX Standalone Binary Installer

Usage:
  install.sh [options]

Options:
  --install-dir <path>     Directory to install AetherUX (default: ~/.aether)
  --flavor <name>          full (default): the whole toolchain (apps, dev server, builds)
                           mcp: only the MCP server and CLI that compile, validate,
                           render, fit and fix SwiftUI, Compose, Flutter and React
                           components (one binary, no Python or build toolchains)
  --version <version>      Version to install (default: latest)
  --provider <name>        Download provider: github (default) or gcs
  --base-url <url>         Custom base URL for release artifacts
  --local-archive <path>   Install from a local .tar.gz archive (bypasses download)
  --no-modify-path         Do not update PATH in shell profile (.bashrc, .zshrc, etc.)
  --dry-run                Show installation steps without making changes
  -v, --verbose            Enable verbose output
  -h, --help               Show this help message

Environment Variables:
  AETHER_INSTALL_DIR       Equivalent to --install-dir
  AETHER_VERSION           Equivalent to --version
  AETHER_PROVIDER          Equivalent to --provider
  AETHER_BASE_URL          Equivalent to --base-url
  AETHER_LOCAL_ARCHIVE     Equivalent to --local-archive
  AETHER_NO_MODIFY_PATH    Equivalent to --no-modify-path (set to 1)
  AETHER_FLAVOR            Equivalent to --flavor

Examples:
  curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh && sh install.sh
  sh install.sh --version 1.0.0
  sh install.sh --flavor mcp
  sh install.sh --local-archive dist/releases/aether-v1.0.0-linux-x64.tar.gz
EOF
}

# Parse command line options
while [ $# -gt 0 ]; do
    case "$1" in
        --install-dir)
            INSTALL_DIR="$2"
            shift 2
            ;;
        --flavor)
            FLAVOR="$2"
            shift 2
            ;;
        --flavor=*)
            FLAVOR="${1#--flavor=}"
            shift
            ;;
        --version)
            VERSION="$2"
            shift 2
            ;;
        --provider)
            PROVIDER="$2"
            shift 2
            ;;
        --base-url)
            BASE_URL="$2"
            shift 2
            ;;
        --local-archive)
            LOCAL_ARCHIVE="$2"
            shift 2
            ;;
        --no-modify-path)
            NO_MODIFY_PATH=1
            shift
            ;;
        --dry-run)
            DRY_RUN=1
            shift
            ;;
        -v|--verbose)
            VERBOSE=1
            shift
            ;;
        -h|--help)
            print_help
            exit 0
            ;;
        *)
            log_error "Unknown option: $1"
            print_help
            exit 1
            ;;
    esac
done

case "$FLAVOR" in
    full|mcp) ;;
    *)
        log_error "Unknown flavor: $FLAVOR (use 'full' or 'mcp')."
        exit 1
        ;;
esac

# Architecture & OS Detection
detect_platform() {
    OS="$(uname -s)"
    ARCH="$(uname -m)"

    case "$OS" in
        Darwin)
            case "$ARCH" in
                arm64)
                    PLATFORM="darwin-arm64"
                    ;;
                x86_64)
                    log_error "AetherUX official binaries are compiled for Apple Silicon (arm64)."
                    log_error "Intel Macs (x86_64) are not supported. For older machines, please build from source via 'make'."
                    exit 1
                    ;;
                *)
                    log_error "Unsupported macOS architecture: $ARCH"
                    exit 1
                    ;;
            esac
            ;;
        Linux)
            case "$ARCH" in
                x86_64|amd64)
                    PLATFORM="linux-x64"
                    ;;
                arm64|aarch64)
                    PLATFORM="linux-arm64"
                    ;;
                *)
                    log_error "Unsupported Linux architecture: $ARCH. AetherUX supports x86_64 and arm64."
                    exit 1
                    ;;
            esac
            ;;
        *)
            log_error "Unsupported operating system: $OS. AetherUX supports macOS (arm64) and Linux (x86_64, arm64)."
            exit 1
            ;;
    esac
}

# HTTP Downloader helper
download_file() {
    URL="$1"
    DEST="$2"

    if command -v curl >/dev/null 2>&1; then
        if [ "$VERBOSE" = "1" ]; then
            curl -fSL "$URL" -o "$DEST"
        else
            curl -fsSL "$URL" -o "$DEST"
        fi
    elif command -v wget >/dev/null 2>&1; then
        if [ "$VERBOSE" = "1" ]; then
            wget -O "$DEST" "$URL"
        else
            wget -q -O "$DEST" "$URL"
        fi
    else
        log_error "Neither curl nor wget was found in PATH. Please install one to continue."
        exit 1
    fi
}

# SHA256 checksum calculator
compute_sha256() {
    FILE="$1"
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$FILE" | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$FILE" | awk '{print $1}'
    else
        log_warn "Neither sha256sum nor shasum available. Checksum verification will be skipped."
        echo ""
    fi
}

# Resolve target version tag if latest
resolve_latest_version() {
    if [ "$VERSION" != "latest" ]; then
        # Ensure leading 'v' is stripped for canonical naming, or kept consistently
        VERSION_TAG="$VERSION"
        case "$VERSION_TAG" in
            v*) VERSION_NUM="${VERSION_TAG#v}" ;;
            *)  VERSION_NUM="$VERSION_TAG"; VERSION_TAG="v$VERSION_TAG" ;;
        esac
        return 0
    fi

    log_info "Resolving latest AetherUX release..."
    LATEST_TAG=""

    if [ "$PROVIDER" = "github" ]; then
        API_URL="https://api.github.com/repos/${DEFAULT_GITHUB_REPO}/releases/latest"
        if command -v curl >/dev/null 2>&1; then
            LATEST_TAG="$(curl -fsSL "$API_URL" 2>/dev/null | grep '"tag_name":' | head -n 1 | sed -E 's/.*"([^"]+)".*/\1/' || true)"
        elif command -v wget >/dev/null 2>&1; then
            LATEST_TAG="$(wget -qO- "$API_URL" 2>/dev/null | grep '"tag_name":' | head -n 1 | sed -E 's/.*"([^"]+)".*/\1/' || true)"
        fi
    fi

    if [ -z "$LATEST_TAG" ]; then
        # Fallback to default release version if API is rate-limited or offline
        log_warn "Could not resolve latest tag from API. Falling back to default: v1.0.0"
        VERSION_TAG="v1.0.0"
        VERSION_NUM="1.0.0"
    else
        VERSION_TAG="$LATEST_TAG"
        case "$VERSION_TAG" in
            v*) VERSION_NUM="${VERSION_TAG#v}" ;;
            *)  VERSION_NUM="$VERSION_TAG" ;;
        esac
    fi
}

# Update user shell configuration
configure_shell_path() {
    BIN_DIR="$INSTALL_DIR/bin"
    USER_SHELL="$(basename "${SHELL:-bash}")"
    if [ "$USER_SHELL" = "fish" ]; then
        PATH_LINE="set -gx PATH \"$BIN_DIR\" \$PATH"
    else
        PATH_LINE="export PATH=\"$BIN_DIR:\$PATH\""
    fi

    if [ "$NO_MODIFY_PATH" = "1" ]; then
        log_info "Skipping shell configuration (--no-modify-path is set)."
        return 0
    fi

    # Check if already in current PATH
    case ":$PATH:" in
        *":$BIN_DIR:"*)
            log_info "Path $BIN_DIR is already in current PATH."
            return 0
            ;;
    esac

    MODIFIED_FILES=0
    SHELL_FILES=""

    case "$USER_SHELL" in
        zsh)
            PROFILE_CANDIDATES="$HOME/.zshrc $HOME/.zshenv"
            ;;
        bash)
            PROFILE_CANDIDATES="$HOME/.bashrc $HOME/.bash_profile $HOME/.profile"
            ;;
        fish)
            PROFILE_CANDIDATES="$HOME/.config/fish/config.fish"
            ;;
        *)
            PROFILE_CANDIDATES="$HOME/.profile $HOME/.bashrc $HOME/.zshrc"
            ;;
    esac

    for CANDIDATE in $PROFILE_CANDIDATES; do
        if [ -f "$CANDIDATE" ] || [ "$CANDIDATE" = "$HOME/.bashrc" ] || [ "$CANDIDATE" = "$HOME/.zshrc" ]; then
            # Check if line already present
            if [ -f "$CANDIDATE" ] && grep -Fq "$BIN_DIR" "$CANDIDATE" 2>/dev/null; then
                log_info "PATH configuration already present in $CANDIDATE"
                MODIFIED_FILES=1
                break
            fi

            if [ "$DRY_RUN" = "1" ]; then
                log_info "[DRY-RUN] Would append PATH export to $CANDIDATE"
                MODIFIED_FILES=1
                break
            fi

            # Ensure parent directory exists
            mkdir -p "$(dirname "$CANDIDATE")"
            
            printf "\n# AetherUX PATH\n%s\n" "$PATH_LINE" >> "$CANDIDATE"
            log_success "Added AetherUX to PATH in $CANDIDATE"
            MODIFIED_FILES=1
            break
        fi
    done

    if [ "$MODIFIED_FILES" = "0" ]; then
        log_warn "Could not automatically update shell configuration."
        log_warn "Please manually add this line to your shell profile:"
        log_warn "  $PATH_LINE"
    fi
}

main() {
    printf "${COLOR_BOLD}${COLOR_CYAN}"
    printf "=====================================================\n"
    printf "          AetherUX Standalone Binary Installer       \n"
    printf "=====================================================\n"
    printf "${COLOR_RESET}\n"

    detect_platform
    log_info "Detected target platform: ${COLOR_BOLD}$PLATFORM${COLOR_RESET}"

    if [ -n "$LOCAL_ARCHIVE" ]; then
        if [ ! -f "$LOCAL_ARCHIVE" ]; then
            log_error "Local archive file not found: $LOCAL_ARCHIVE"
            exit 1
        fi
        ARCHIVE_FILE="$LOCAL_ARCHIVE"
        log_info "Using local distribution archive: $ARCHIVE_FILE"
    else
        resolve_latest_version
        if [ "$FLAVOR" = "mcp" ]; then
            ARCHIVE_NAME="aether-mcp-${VERSION_TAG}-${PLATFORM}.tar.gz"
        else
            ARCHIVE_NAME="aether-${VERSION_TAG}-${PLATFORM}.tar.gz"
        fi
        log_info "Selected version: ${COLOR_BOLD}$VERSION_TAG${COLOR_RESET} ($ARCHIVE_NAME)"

        if [ -z "$BASE_URL" ]; then
            if [ "$PROVIDER" = "github" ]; then
                BASE_URL="https://github.com/${DEFAULT_GITHUB_REPO}/releases/download/${VERSION_TAG}"
            elif [ "$PROVIDER" = "gcs" ]; then
                BASE_URL="https://storage.googleapis.com/${DEFAULT_GCS_BUCKET}/${VERSION_TAG}"
            else
                log_error "Unsupported provider: $PROVIDER. Use 'github' or 'gcs'."
                exit 1
            fi
        fi

        DOWNLOAD_URL="${BASE_URL}/${ARCHIVE_NAME}"
        CHECKSUM_URL="${DOWNLOAD_URL}.sha256"

        TMP_DIR="$(mktemp -d 2>/dev/null || mktemp -d -t 'aether-install')"
        trap 'rm -rf "$TMP_DIR"' EXIT

        ARCHIVE_FILE="$TMP_DIR/$ARCHIVE_NAME"
        CHECKSUM_FILE="$TMP_DIR/${ARCHIVE_NAME}.sha256"

        if [ "$DRY_RUN" = "1" ]; then
            log_info "[DRY-RUN] Would download: $DOWNLOAD_URL"
            log_info "[DRY-RUN] Would download checksum: $CHECKSUM_URL"
        else
            log_info "Downloading AetherUX release..."
            log_info "URL: $DOWNLOAD_URL"
            download_file "$DOWNLOAD_URL" "$ARCHIVE_FILE"

            # Attempt checksum verification if available
            log_info "Verifying archive integrity..."
            if download_file "$CHECKSUM_URL" "$CHECKSUM_FILE" 2>/dev/null; then
                EXPECTED_HASH="$(head -n 1 "$CHECKSUM_FILE" | awk '{print $1}')"
                ACTUAL_HASH="$(compute_sha256 "$ARCHIVE_FILE")"
                if [ -n "$ACTUAL_HASH" ] && [ -n "$EXPECTED_HASH" ]; then
                    if [ "$ACTUAL_HASH" != "$EXPECTED_HASH" ]; then
                        log_error "SHA256 checksum verification failed!"
                        log_error "Expected: $EXPECTED_HASH"
                        log_error "Actual:   $ACTUAL_HASH"
                        exit 1
                    fi
                    log_success "Checksum verified: $ACTUAL_HASH"
                fi
            else
                log_warn "Checksum file not found on remote server. Skipping verification."
            fi
        fi
    fi

    # Verify local archive checksum if sibling .sha256 exists
    if [ -n "$LOCAL_ARCHIVE" ] && [ -f "${LOCAL_ARCHIVE}.sha256" ]; then
        EXPECTED_HASH="$(head -n 1 "${LOCAL_ARCHIVE}.sha256" | awk '{print $1}')"
        ACTUAL_HASH="$(compute_sha256 "$LOCAL_ARCHIVE")"
        if [ -n "$ACTUAL_HASH" ] && [ -n "$EXPECTED_HASH" ]; then
            if [ "$ACTUAL_HASH" != "$EXPECTED_HASH" ]; then
                log_error "Local archive checksum verification failed!"
                log_error "Expected: $EXPECTED_HASH"
                log_error "Actual:   $ACTUAL_HASH"
                exit 1
            fi
            log_success "Local archive checksum verified: $ACTUAL_HASH"
        fi
    fi

    log_info "Destination directory: ${COLOR_BOLD}$INSTALL_DIR${COLOR_RESET}"

    if [ "$DRY_RUN" = "1" ]; then
        log_info "[DRY-RUN] Would extract archive into $INSTALL_DIR"
        configure_shell_path
        log_success "Dry run complete! No changes made."
        exit 0
    fi

    # Prepare install directory
    mkdir -p "$INSTALL_DIR"

    # Switching flavors (full <-> mcp) replaces the old one's files; installed font packs
    # in lib/fonts stay.
    if [ -f "$INSTALL_DIR/version.json" ]; then
        OLD_FLAVOR="$(sed -n 's/^ *"flavor": *"\([^"]*\)".*/\1/p' "$INSTALL_DIR/version.json" | head -n 1)"
        NEW_FLAVOR="$(tar -xzOf "$ARCHIVE_FILE" aether/version.json 2>/dev/null | sed -n 's/^ *"flavor": *"\([^"]*\)".*/\1/p' | head -n 1)"
        if [ "${OLD_FLAVOR:-full}" != "${NEW_FLAVOR:-full}" ]; then
            log_warn "Replacing the ${OLD_FLAVOR:-full} install in $INSTALL_DIR with ${NEW_FLAVOR:-full}."
            rm -rf "$INSTALL_DIR/bin" "$INSTALL_DIR/lib/tools" "$INSTALL_DIR/lib/templates" \
                "$INSTALL_DIR/lib/runtime" "$INSTALL_DIR/lib/skills" "$INSTALL_DIR/lib/assets" \
                "$INSTALL_DIR/lib/harnesses"
        fi
    fi

    log_info "Extracting AetherUX binaries and runtime libraries..."
    # The archive top-level directory is 'aether/' -> strip-components=1 unpacks cleanly into $INSTALL_DIR
    tar -xzf "$ARCHIVE_FILE" --strip-components=1 -C "$INSTALL_DIR"

    # Ensure executables have correct permissions
    chmod +x "$INSTALL_DIR/bin/"* 2>/dev/null || true
    # A browser-downloaded archive (--local-archive) passes macOS's quarantine flag to what it
    # extracts, and Gatekeeper then blocks the binaries.
    if [ "$(uname -s)" = "Darwin" ] && command -v xattr >/dev/null 2>&1; then
        xattr -dr com.apple.quarantine "$INSTALL_DIR/bin" 2>/dev/null || true
    fi
    if [ -d "$INSTALL_DIR/lib/tools" ]; then
        chmod +x "$INSTALL_DIR/lib/tools/"*.py 2>/dev/null || true
    fi

    # Verify installation
    if [ ! -f "$INSTALL_DIR/bin/aether" ]; then
        log_error "Installation failed: $INSTALL_DIR/bin/aether not found after extraction."
        exit 1
    fi

    configure_shell_path

    printf "\n"
    printf "${COLOR_BOLD}${COLOR_GREEN}=====================================================\n"
    printf "     AetherUX has been successfully installed!       \n"
    printf "=====================================================${COLOR_RESET}\n"
    printf "\n"
    printf "Installation path: ${COLOR_BOLD}%s${COLOR_RESET}\n" "$INSTALL_DIR"
    printf "\n"
    printf "${COLOR_CYAN}To get started immediately in this session, run:${COLOR_RESET}\n"
    if [ "$(basename "${SHELL:-bash}")" = "fish" ]; then
        printf "  set -gx PATH \"%s/bin\" \$PATH\n" "$INSTALL_DIR"
    else
        printf "  export PATH=\"%s/bin:\$PATH\"\n" "$INSTALL_DIR"
    fi
    printf "\n"
    if [ -f "$INSTALL_DIR/bin/aether_server" ]; then
        printf "${COLOR_CYAN}Create and run your first AetherUX app:${COLOR_RESET}\n"
        printf "  aether init my-app --dialect=jsx\n"
        printf "  cd my-app\n"
        printf "  aether dev\n"
    else
        printf "${COLOR_CYAN}Validate, render, fit and fix a component:${COLOR_RESET}\n"
        printf "  aether render Card.swift -o card.png --standalone\n"
        printf "  aether fit --input Card.kt --golden mock.png --standalone\n"
        printf "  aether doctor        # fonts and the native renderers fit can use\n"
        printf "\n"
        printf "${COLOR_CYAN}Use it from a coding agent (MCP):${COLOR_RESET}\n"
        printf "  {\"mcpServers\": {\"aether\": {\"command\": \"%s/bin/aether\", \"args\": [\"mcp\"]}}}\n" "$INSTALL_DIR"
    fi
    printf "\n"
    printf "Documentation & guides: ${COLOR_BOLD}https://aetherux.dev${COLOR_RESET}\n"
    printf "\n"
}

main
