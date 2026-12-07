#!/bin/bash
# 59-wezterm — install WezTerm from its upstream AppImage, extracted.
# Installs: /opt/wezterm, /usr/local/bin/wezterm (a wrapper of AppRun)
#
# Ubuntu packages no WezTerm. The AppImage is unpacked rather than run, as
# a container has no FUSE. The checksum is the one the release lists in its
# .sha256 asset. 20240203 is the latest stable release; many users run a
# nightly, which a pinned checksum cannot follow.
set -euo pipefail

version=20240203-110809-5046fc22
sha256=34010a07076d2272c4d4f94b5e0dae608a679599e8d729446323f88f956c60f0
image=/tmp/WezTerm-${version}.AppImage

echo "==> Installing WezTerm ${version}"
curl -fsSL -o "$image" \
    "https://github.com/wezterm/wezterm/releases/download/${version}/WezTerm-${version}-Ubuntu20.04.AppImage"
echo "${sha256}  ${image}" | sha256sum -c -
chmod +x "$image"
rm -rf /opt/wezterm
(cd /tmp && "$image" --appimage-extract >/dev/null)
mv /tmp/squashfs-root /opt/wezterm
rm "$image"
# AppRun sets the bundle's library path, as running the AppImage would.
cat > /usr/local/bin/wezterm <<'WRAP'
#!/bin/sh
APPDIR=/opt/wezterm exec /opt/wezterm/AppRun "$@"
WRAP
chmod +x /usr/local/bin/wezterm

/usr/local/bin/wezterm --version
