#!/usr/bin/env sh

# deez-dots before HyDE-Project/deez-dots#1 (HyDE#1912) unpacked a single-file
# tarball entry into a directory named after the file, so machines installed
# back then still have Bibata-Modern-Ice/index.theme/index.theme (and the same
# for cursor.theme and manifest.hl). Programs that open index.theme as a file,
# such as hyprland-share-picker, crash on it (#2254).
#
# A newer deez-dots does not repair this by itself: the path exists, so the dot
# counts as deployed, and extracting a file over a directory fails.
#
# Move each nested file up into place, or drop the directory if it is empty so
# the deploy that follows writes the file. A directory holding anything else is
# left alone. The dot's record and cached bundle are cleared after a repair, as
# they may still describe the old layout.

theme_dir="${HYDE_SYSTEM_CURSOR_DIR:-/usr/local/share/icons/Bibata-Modern-Ice}"
deez_data="${XDG_DATA_HOME:-${HOME}/.local/share}/deez/dots"
deez_build="${XDG_CACHE_HOME:-${HOME}/.cache}/deez/dots/build"

status=0

# Turns the directory "${theme_dir}/$1" back into the file it should be.
repair_entry() {
    path="${theme_dir}/$1"
    aside="${path}.hyde-migration"

    entries=$(ls -A "${path}") || return 1
    if [ -n "${entries}" ] && { [ "${entries}" != "$1" ] || [ -L "${path}/$1" ] || [ ! -f "${path}/$1" ]; }; then
        echo "  leaving ${path} in place: unexpected contents" >&2
        return 1
    fi
    if [ -e "${aside}" ]; then
        echo "  leaving ${path} in place: ${aside} already exists" >&2
        return 1
    fi

    as_root=""
    { [ -w "${theme_dir}" ] && [ -w "${path}" ]; } || as_root="sudo"

    ${as_root} mv "${path}" "${aside}" || return 1
    if [ -n "${entries}" ]; then
        ${as_root} mv "${aside}/$1" "${path}" || return 1
    fi
    ${as_root} rmdir "${aside}" || return 1
    echo "Repaired ${path} (#2254)"
}

# Usage: repair_dot <dot> <file>...
repair_dot() {
    dot="$1"
    shift
    repaired=0

    for name in "$@"; do
        [ -d "${theme_dir}/${name}" ] && [ ! -L "${theme_dir}/${name}" ] || continue
        if ! repair_entry "${name}"; then
            echo "  failed to repair ${theme_dir}/${name}" >&2
            status=1
            return
        fi
        repaired=1
    done

    [ "${repaired}" -eq 1 ] || return
    rm -f "${deez_data}/${dot}.toml" "${deez_build}/${dot}"-*.tar.gz || status=1
}

repair_dot cursor-bibata-modern-ice index.theme cursor.theme
repair_dot hyprcursor-bibata-modern-ice manifest.hl

exit "${status}"
