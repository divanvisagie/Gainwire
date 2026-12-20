#!/bin/sh
# Builds target/appimage/Gainwire-<version>-<arch>.AppImage from the release build.
# The binary links libc, libasound and libpipewire, which every desktop that can run it already has,
# and egui opens Wayland, X11 and GL at run time, so the AppDir is the binary, the launcher and the
# icon, with nothing else bundled.
# appimagetool is used from PATH, or else fetched once into target/appimage-tools
# (APPIMAGETOOL=path picks another). It runs extracted, so FUSE isn't needed to build.
set -eu
cd "$(dirname "$0")/.."

APP_ID=com.divanv.Gainwire
ARCH=${ARCH:-$(uname -m)}
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
OUT=target/appimage
APPDIR=$OUT/Gainwire.AppDir
TOOLS=target/appimage-tools

cargo build --release

rm -rf "$APPDIR"
install -Dm755 target/release/gainwire "$APPDIR/usr/bin/gainwire"
install -Dm644 packaging/linux/$APP_ID.desktop "$APPDIR/usr/share/applications/$APP_ID.desktop"
install -Dm644 packaging/linux/gainwire.svg "$APPDIR/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg"
install -Dm644 assets/gainwire-128.png "$APPDIR/usr/share/icons/hicolor/128x128/apps/$APP_ID.png"
install -Dm644 assets/gainwire-256.png "$APPDIR/usr/share/icons/hicolor/256x256/apps/$APP_ID.png"

# appimagetool wants the launcher and icon at the top, and AppRun to start the app.
cp "$APPDIR/usr/share/applications/$APP_ID.desktop" "$APPDIR/$APP_ID.desktop"
cp packaging/linux/gainwire.svg "$APPDIR/$APP_ID.svg"
# .DirIcon, the AppImage's own icon for file managers, must be a PNG.
cp assets/gainwire-256.png "$APPDIR/$APP_ID.png"
ln -s "$APP_ID.png" "$APPDIR/.DirIcon"
cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE=$(dirname "$(readlink -f "$0")")
exec "$HERE/usr/bin/gainwire" "$@"
EOF
chmod 755 "$APPDIR/AppRun"

tool=${APPIMAGETOOL:-$(command -v appimagetool || true)}
if [ -z "$tool" ]; then
	tool=$TOOLS/appimagetool-$ARCH.AppImage
	if [ ! -x "$tool" ]; then
		mkdir -p "$TOOLS"
		curl -fL -o "$tool.part" \
			"https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-$ARCH.AppImage"
		chmod 755 "$tool.part"
		mv "$tool.part" "$tool"
	fi
fi

target=$OUT/Gainwire-$VERSION-$ARCH.AppImage
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=$ARCH "$tool" --no-appstream "$APPDIR" "$target"
echo "Built $target"
