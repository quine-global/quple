#!/bin/bash
# Builds Quple's Flatpak (desktop/flatpak/) from this checkout and uploads
# it as a bundle to s3://<bucket>/flatpak/incoming/, where
# quine-global/flatpak-repo's publish workflow picks it up, signs it into
# Quine Linux's Flatpak repo (flatpak.quineglobal.com) and uploads that.
# Quine Linux preinstalls Quple from there.
#
# Run by .forgejo/workflows/flatpak.yml, once per architecture. On the
# runner it only starts a Fedora container: flatpak-builder needs to run
# privileged (bubblewrap), and the GNOME SDK and build cache live under
# /var/cache/quine-flatpak/ so the next run doesn't download them again (the SDK cache is
# shared with other apps' builds; the build cache is Quple's own).
# Not in podman volumes: those sit on the containers disk, which on
# runner-arm64-linux (49 GB) the live ISO build needs whole; 11 GB of
# volumes there failed quine-linux's arm64 ISO (2026-11-21). /var/cache
# is on the root disk.
#
# Environment: MINIO_ENDPOINT, MINIO_BUCKET, MINIO_ACCESS_KEY,
# MINIO_SECRET_KEY; GITHUB_SHA (the commit, for the bundle's name).
set -euo pipefail

: "${MINIO_ACCESS_KEY:?}" "${MINIO_SECRET_KEY:?}" "${MINIO_ENDPOINT:?}" "${MINIO_BUCKET:?}"

cache=/var/cache/quine-flatpak

# The architecture to build: the job's FLATPAK_ARCH, or the host's own.
# The aarch64 job runs on runner-arm64-linux, natively: under QEMU's
# user-mode emulation (runner-arm64-linux-emulated, tried 2026-12-19)
# bubblewrap can't make its namespaces, so flatpak-builder fails. The
# container is still asked for by platform. Each architecture has its own
# build cache; the SDK installation holds both.
arch=${FLATPAK_ARCH:-$(uname -m)}
case $arch in
  x86_64) platform=linux/amd64 ;;
  aarch64) platform=linux/arm64 ;;
  *)
    echo "unknown architecture: $arch" >&2
    exit 1
    ;;
esac
mkdir -p "$cache/sdk" "$cache/quple-$arch"

# Keep the caches under $cap GB (they once filled runner-arm64-linux's
# disk): drop other apps' build caches, least recently used first, but
# none used in the last two hours, which may be a running build's. Not
# the SDK installation, which every build shares.
cap=${FLATPAK_CACHE_CAP_GB:-30}
own="$cache/quple-$arch"
touch "$own"
while used=$(du -s -BG "$cache" | cut -f1 | tr -d G) && [ "$used" -gt "$cap" ]; do
  old=$(find "$cache" -mindepth 1 -maxdepth 1 -type d ! -name sdk ! -path "$own" \
    -mmin +120 -printf '%T@ %p\n' | sort -n | head -1 | cut -d' ' -f2-)
  if [ -z "$old" ]; then
    echo "Flatpak caches at ${used}G, over ${cap}G, with nothing to drop" >&2
    break
  fi
  echo "Flatpak caches at ${used}G, over ${cap}G: removing $old"
  rm -rf "$old"
done

exec podman run --rm --privileged --platform "$platform" \
  -v "$PWD":/src:ro \
  -v "$cache/sdk":/var/lib/flatpak \
  -v "$cache/quple-$arch":/cache \
  -e COMMIT="${GITHUB_SHA:-unknown}" \
  -e RCLONE_CONFIG_STORE_TYPE=s3 \
  -e RCLONE_CONFIG_STORE_PROVIDER=Minio \
  -e RCLONE_CONFIG_STORE_ENDPOINT="$MINIO_ENDPOINT" \
  -e RCLONE_CONFIG_STORE_ACCESS_KEY_ID="$MINIO_ACCESS_KEY" \
  -e RCLONE_CONFIG_STORE_SECRET_ACCESS_KEY="$MINIO_SECRET_KEY" \
  -e INCOMING="store:$MINIO_BUCKET/flatpak/incoming" \
  quay.io/fedora/fedora:latest \
  bash /src/.forgejo/flatpak-build-in-container.sh
