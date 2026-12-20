#!/usr/bin/env bash
# Points the website's download button and commands at a release's versioned
# AppImage. Run by the release workflow once the file is attached to the
# release; safe to run by hand.
#
# Usage: scripts/update-site-links.sh <version>
set -euo pipefail

version="${1:?usage: update-site-links.sh <version>}"
page="$(dirname "$0")/../docs/index.html"

if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "not a version: $version" >&2
  exit 1
fi

appimage="Gainwire-${version}-x86_64.AppImage"

sed -i -E \
  -e "s#releases/download/v[0-9.]+/Gainwire-[0-9.]+-x86_64\.AppImage#releases/download/v${version}/${appimage}#g" \
  -e "s#\./Gainwire-[0-9.]+-x86_64\.AppImage#./${appimage}#g" \
  -e "s#Download AppImage \(v[0-9.]+\)#Download AppImage (v${version})#g" \
  "$page"

grep -q "releases/download/v${version}/${appimage}" "$page" || { echo "no AppImage link updated in $page" >&2; exit 1; }
echo "Pointed $page at v${version}"
