#!/bin/sh
set -eu

fail() {
    printf 'error: %s\n' "$*" >&2
    exit 1
}

fetch() {
    curl -q --fail --silent --show-error --location --proto '=https' \
        --proto-redir '=https' --connect-timeout 15 --max-time 180 "$@"
}

latest_tag() {
    # shortcut: read only the release object's tag and draft flag, use a JSON parser if more fields are needed.
    LC_ALL=C awk '
        {
            line = $0
            while (match(line, /"([^"\\]|\\.)*"|[][{},:]|[[:alnum:].+-]+/)) {
                token = substr(line, RSTART, RLENGTH)
                line = substr(line, RSTART + RLENGTH)
                if (token == "{" || token == "[") {
                    depth++
                    if (depth == 2) tag = draft = key = ""
                } else if (token == "}" || token == "]") {
                    if (depth == 2 && token == "}" && draft == "false" && tag != "") {
                        print tag
                        exit
                    }
                    depth--
                } else if (depth == 2 && token != ":") {
                    if (token == ",") key = ""
                    else if (key == "") key = token
                    else if (key == "\"tag_name\"" && token ~ /^"/) tag = substr(token, 2, length(token) - 2)
                    else if (key == "\"draft\"") draft = token
                }
            }
        }
    ' "$1"
}

cleanup() {
    if [ -n "$staged" ]; then rm -f "$staged"; fi
    rm -rf "$temp"
}

main() {
    os=$(uname -s)
    arch=$(uname -m)
    case "$os:$arch" in
        Linux:x86_64) target=x86_64-unknown-linux-gnu ;;
        Darwin:arm64) target=aarch64-apple-darwin ;;
        Darwin:x86_64)
            if [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ]; then
                target=aarch64-apple-darwin
            else
                target=x86_64-apple-darwin
            fi
            ;;
        *) fail "unsupported platform: $os $arch" ;;
    esac
    command -v curl >/dev/null 2>&1 || fail "curl is required"
    command -v tar >/dev/null 2>&1 || fail "tar is required"
    if command -v sha256sum >/dev/null 2>&1; then
        hash_file() { sha256sum < "$1"; }
    elif command -v shasum >/dev/null 2>&1; then
        hash_file() { shasum -a 256 < "$1"; }
    else
        fail "sha256sum or shasum is required"
    fi

    temp=$(mktemp -d)
    staged=
    trap cleanup 0
    trap 'exit 1' HUP INT TERM
    tag="${TASKLODE_VERSION:-}"
    if [ -z "$tag" ]; then
        fetch --header 'Accept: application/vnd.github+json' --output "$temp/releases.json" \
            'https://api.github.com/repos/FTarkowski/tasklode/releases' ||
            fail "could not get release information"
        tag=$(latest_tag "$temp/releases.json")
        [ -n "$tag" ] || fail "no published Tasklode release found"
    fi
    case "$tag" in
        [!a-zA-Z0-9]*|*[!a-zA-Z0-9._+-]*) fail "invalid release tag: $tag" ;;
    esac

    folder=tasklode-$target
    archive=$folder.tar.gz
    base=https://github.com/FTarkowski/tasklode/releases/download/$tag
    fetch --output "$temp/$archive" "$base/$archive" || fail "could not download $archive for $tag"
    fetch --output "$temp/SHA256SUMS" "$base/SHA256SUMS" || fail "could not download SHA256SUMS for $tag"
    expected=$(awk -v file="$archive" '
        NF == 2 && ($2 == file || $2 == "*" file) { hash = $1; count++ }
        END {
            if (count != 1 || length(hash) != 64 || hash !~ /^[[:xdigit:]]+$/) exit 1
            print tolower(hash)
        }
    ' "$temp/SHA256SUMS") || fail "missing or invalid SHA256SUMS entry for $archive"
    actual=$(hash_file "$temp/$archive") || fail "could not hash $archive"
    [ "${actual%% *}" = "$expected" ] || fail "SHA-256 mismatch for $archive"

    install_dir="${TASKLODE_INSTALL_DIR:-$HOME/.local/bin}"
    case "$install_dir" in
        /*) ;;
        *) install_dir=$PWD/$install_dir ;;
    esac
    mkdir -p "$install_dir"
    [ ! -d "$install_dir/tasklode" ] || fail "destination is a directory: $install_dir/tasklode"
    staged=$(mktemp "$install_dir/.tasklode.XXXXXX")
    tar -xOzf "$temp/$archive" "$folder/tasklode" > "$staged" &&
        [ -s "$staged" ] || fail "could not extract $folder/tasklode"
    chmod 755 "$staged"
    mv -f "$staged" "$install_dir/tasklode"
    staged=

    printf 'Installed Tasklode %s in %s\n' "$tag" "$install_dir"
    case ":${PATH-}:" in
        *":$install_dir:"*) ;;
        *)
            quoted=$(printf '%s' "$install_dir" | sed "s/'/'\\\\''/g")
            printf '%s\n' 'Add this line to your shell profile:' "  export PATH='$quoted':\"\$PATH\"" >&2
            ;;
    esac
    autostart=${TASKLODE_AUTOSTART:-}
    if [ "$autostart" != 1 ] && [ -t 1 ] && ( : </dev/tty ) 2>/dev/null; then
        printf 'Start Tasklode at login? [y/N] ' >/dev/tty
        if IFS= read -r answer </dev/tty; then
            case "$answer" in [yY]|[yY][eE][sS]) autostart=1 ;; esac
        fi
    fi
    if [ "$autostart" = 1 ]; then
        "$install_dir/tasklode" service install
    fi
    printf '%s\n' 'Next: cd your-repo && tasklode'
    quoted=$(printf '%s' "$install_dir/tasklode" | sed "s/'/'\\\\''/g")
    printf "Uninstall: rm '%s'\n" "$quoted"
}

main
