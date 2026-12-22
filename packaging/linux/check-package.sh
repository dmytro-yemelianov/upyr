#!/bin/sh
# Install a DEB on clean images and check that every program can start.
# The build machine cannot show a missing dependency: it has the -dev packages.
# Usage: check-package.sh package.deb image...
set -eu

DEB=$1
shift

for image in "$@"; do
    echo "== $image"
    docker run --rm -i "$image" sh -euc '
        cat > /tmp/upyr.deb
        export DEBIAN_FRONTEND=noninteractive
        apt-get update -qq
        apt-get install -y -qq --no-install-recommends /tmp/upyr.deb >/dev/null
        for program in /usr/bin/upyr /usr/lib/upyr/upyr-background /usr/lib/upyr/upyr-settings; do
            linked=$(ldd "$program" 2>&1)
            if echo "$linked" | grep "not found"; then
                echo "$program cannot start on this system" >&2
                exit 1
            fi
        done
        # Opened at run time by the window and OpenGL code, so ldd does not list them.
        for library in libX11-xcb.so.1 libxcb.so.1 libXcursor.so.1 libXi.so.6 \
            libxkbcommon-x11.so.0 libEGL.so.1 libGL.so.1; do
            ldconfig -p | grep -q "$library " || { echo "$library is missing" >&2; exit 1; }
        done
        test "$(upyr convert ghbdsn)" = "привіт"
    ' < "$DEB"
done
