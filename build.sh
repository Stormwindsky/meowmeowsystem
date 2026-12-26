#!/usr/bin/env bash
# Run inside a Fedora Distrobox. Produces dist/*.exe and dist/*.AppImage
set -euo pipefail
cd "$(dirname "$0")"
sudo dnf install -y cc65 cargo rust-std-static-x86_64-pc-windows-gnu mingw64-gcc gcc curl file
mkdir -p dist AppDir/usr/bin

cargo build --release
cargo build --release --target x86_64-pc-windows-gnu
cp target/x86_64-pc-windows-gnu/release/meowmeowsystem.exe dist/

cp target/release/meowmeowsystem AppDir/usr/bin/
ln -sf usr/bin/meowmeowsystem AppDir/AppRun
printf '[Desktop Entry]\nType=Application\nName=MeowMeowSystem\nExec=meowmeowsystem\nIcon=meowmeowsystem\nTerminal=true\nCategories=Game;\n' > AppDir/meowmeowsystem.desktop
# AppImage requires an icon file: use an invisible 1x1 pixel
echo 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==' | base64 -d > AppDir/meowmeowsystem.png

[ -x appimagetool ] || { curl -fL -o appimagetool https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage; chmod +x appimagetool; }
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 ./appimagetool AppDir dist/MeowMeowSystem-x86_64.AppImage
echo "Done:"; ls -lh dist
