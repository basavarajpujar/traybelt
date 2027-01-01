#!/bin/bash
# Installs a package on a clean system and checks that the app opens its window.
# Made for throwaway containers: bash scripts/try-package.sh deb|rpm|appimage
set -euo pipefail
packages=/work/packages
export DEBIAN_FRONTEND=noninteractive
case "$1" in
  deb)
    apt-get update -qq
    apt-get install -y -qq "$packages/traybelt-linux-amd64.deb" xvfb dbus-x11 x11-utils >/dev/null
    app=(traybelt) ;;
  rpm)
    dnf install -y -q "$packages/traybelt-linux-x86_64.rpm" xorg-x11-server-Xvfb dbus-x11 xwininfo >/dev/null
    app=(traybelt) ;;
  appimage)
    # Libraries every desktop has, but a bare container doesn't.
    apt-get update -qq
    apt-get install -y -qq xvfb dbus-x11 x11-utils libgl1 libegl1 libgles2 libgbm1 libdrm2 libwayland-client0 libx11-xcb1 libgmp10 libfontconfig1 libfribidi0 libharfbuzz0b libthai0 >/dev/null
    cp "$packages/traybelt-linux-x86_64.AppImage" /tmp/traybelt.AppImage
    chmod +x /tmp/traybelt.AppImage # downloads are never executable
    app=(/tmp/traybelt.AppImage --appimage-extract-and-run) ;;
esac
# A container has no nested sandbox for the page process.
export WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1 DISPLAY=:99
Xvfb :99 -screen 0 1200x900x24 >/dev/null 2>&1 &
sleep 2
dbus-launch --exit-with-session "${app[@]}" >/tmp/app.log 2>&1 &
for _ in $(seq 30); do
  if xwininfo -root -tree 2>/dev/null | grep -q '"Traybelt"'; then
    sleep 5
    if xwininfo -root -tree | grep -q '"Traybelt"'; then
      echo "Traybelt opened its window"
      cat /tmp/app.log
      exit 0
    fi
  fi
  sleep 1
done
echo "Traybelt did not open a window"
cat /tmp/app.log
exit 1
