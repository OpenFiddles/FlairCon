#!/bin/sh
# Assemble the Luanti .airp from an extracted Debian package tree.
# Usage: ./package.sh /path/to/root   (root contains usr/libexec/luanti,
# usr/share/luanti, usr/lib/x86_64-linux-gnu, usr/share/doc — i.e. the
# luanti/luanti-data/luanti-game-minetest + library .debs extracted
# with dpkg-deb -x into one directory, SHA-256 verified first).
set -eu
ROOT=${1:?usage: package.sh /path/to/extracted-debian-root}
cd "$(dirname "$0")"
rm -rf packaging/files
mkdir -p packaging/files/bin packaging/files/lib/luanti \
         packaging/files/share packaging/files/share/doc
cp "$ROOT/usr/libexec/luanti/luanti" packaging/files/bin/luanti-bin
cp wrapper.sh packaging/files/bin/luanti
chmod +x packaging/files/bin/luanti packaging/files/bin/luanti-bin
cp -rL "$ROOT/usr/share/luanti" packaging/files/share/
rm -rf packaging/files/share/luanti/autopkgtest
for f in "$ROOT"/usr/lib/x86_64-linux-gnu/*.so*; do
    cp -L "$f" packaging/files/lib/luanti/
done
# Keep only soname files; versioned duplicates are the same bytes.
cd packaging/files/lib/luanti
rm -f libcivetweb-cpp.so.1.15.0 libcivetweb.so.1.15.0 \
      libjpeg.so.62.4.0 libjsoncpp.so.1.9.8 libleveldb.so.1.23.0 \
      libluajit-5.1.so.2.1.* libpq.so.5.19 \
      libprometheus-cpp-core.so.1.0.2 libprometheus-cpp-pull.so.1.0.2 \
      libsnappy.so.1.3.1 libspatialindex.so.8.0.0
cd ../../../..
for d in luanti luanti-data luanti-game-minetest libcivetweb1 \
         libjpeg62-turbo libjsoncpp26 libleveldb1d libluajit-5.1-2 \
         libpq5 libprometheus-cpp-core1.0 libprometheus-cpp-pull1.0 \
         libsnappy1v5 libspatialindex8 fonts-croscore \
         fonts-droid-fallback; do
    mkdir -p "packaging/files/share/doc/$d"
    cp "$ROOT/usr/share/doc/$d/copyright" \
       "packaging/files/share/doc/$d/" 2>/dev/null || true
done
# Title art (hero/icon/shot1, composed from Luanti's own assets by
# ../../scripts/make_title_art.py; see README art/license note).
mkdir -p packaging/files/share/images
cp images/hero.png images/icon.png images/shot1.png \
   packaging/files/share/images/
AIRP=${AIRP:-$HOME/workspace/AirP/target/release/airp}
"$AIRP" make packaging --out ../../airp/luanti-5.15.2.airp
"$AIRP" verify ../../airp/luanti-5.15.2.airp
