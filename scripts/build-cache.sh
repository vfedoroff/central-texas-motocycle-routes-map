#!/bin/sh
set -eu

TAG="${BUILD_CACHE_TAG:-build-cache}"
ARCHIVE_NAME="build-data-cache.tar.gz"
MANIFEST_NAME="build-data-cache.manifest.json"
CACHE_DIR="${BUILD_CACHE_DIR:-.cache}"
REPO="${GITHUB_REPOSITORY:-}"

gh_repo() {
  if [ -n "$REPO" ]; then
    gh "$@" --repo "$REPO"
  else
    gh "$@"
  fi
}

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    echo "error: neither sha256sum nor shasum found" >&2
    exit 1
  fi
}

copy_filtered() {
  src="$1"
  dst="$2"
  shift 2
  [ -d "$src" ] || return 0
  mkdir -p "$dst"
  count=0
  for pattern in "$@"; do
    for file in "$src"/$pattern; do
      [ -f "$file" ] || continue
      case "$file" in
        *.tmp|*/.DS_Store) continue ;;
      esac
      cp -p "$file" "$dst/"
      count=$((count + 1))
    done
  done
  printf '%s' "$count"
}

cmd_push() {
  if [ ! -d "$CACHE_DIR/social-maps" ]; then
    echo "error: $CACHE_DIR/social-maps does not exist; run a build first" >&2
    exit 1
  fi

  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT INT TERM

  stage="$tmp/cache"
  mkdir -p "$stage"

  social_count="$(copy_filtered "$CACHE_DIR/social-maps" "$stage/social-maps" '*.png' '*.json')"
  zips_count="$(copy_filtered "$CACHE_DIR/census-zips" "$stage/census-zips" '*.json' '*.zip')"
  fcc_count="$(copy_filtered "$CACHE_DIR/fcc-coverage" "$stage/fcc-coverage" '*.geojson')"

  if [ "${social_count:-0}" -eq 0 ]; then
    echo "error: $CACHE_DIR/social-maps contains no cache files" >&2
    exit 1
  fi

  archive="$tmp/$ARCHIVE_NAME"
  manifest="$tmp/$MANIFEST_NAME"

  echo "Packing cache (social-maps: $social_count, census-zips: ${zips_count:-0}, fcc-coverage: ${fcc_count:-0})..."
  COPYFILE_DISABLE=1 GZIP=-1 tar -czf "$archive" -C "$stage" .

  size_bytes="$(wc -c < "$archive" | tr -d ' ')"
  sha256="$(sha256_file "$archive")"
  uploaded_at="$(date -u '+%Y-%m-%dT%H:%M:%SZ')"

  cat > "$manifest" <<EOF
{
  "tag": "$TAG",
  "uploaded_at": "$uploaded_at",
  "archive": "$ARCHIVE_NAME",
  "size_bytes": $size_bytes,
  "sha256": "$sha256",
  "file_counts": {
    "social_maps": ${social_count:-0},
    "census_zips": ${zips_count:-0},
    "fcc_coverage": ${fcc_count:-0}
  }
}
EOF

  if ! gh_repo release view "$TAG" >/dev/null 2>&1; then
    echo "Creating prerelease '$TAG'..."
    gh_repo release create "$TAG" \
      --prerelease \
      --latest=false \
      --title "CI Build Data Cache" \
      --notes "Cached public-domain build inputs (USGS National Map tiles, US Census TX ZCTA centroids, FCC BDC H3 coverage zones) used as a fallback when GitHub Actions cache is cold. Updated via 'mise run cache:push'."
  fi

  echo "Uploading $ARCHIVE_NAME ($size_bytes bytes) and $MANIFEST_NAME to release '$TAG'..."
  gh_repo release upload "$TAG" "$archive" "$manifest" --clobber
  echo "Done. Updated release '$TAG' at $uploaded_at (sha256: $sha256)."
}

cmd_pull() {
  if ! gh_repo release view "$TAG" >/dev/null 2>&1; then
    echo "Notice: release '$TAG' not found; skipping build data cache restore."
    return 0
  fi

  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT INT TERM

  echo "Downloading $ARCHIVE_NAME from release '$TAG'..."
  if ! gh_repo release download "$TAG" --pattern "$ARCHIVE_NAME" --dir "$tmp"; then
    echo "Notice: failed to download $ARCHIVE_NAME from '$TAG'; continuing without release cache." >&2
    return 0
  fi

  extracted="$tmp/extracted"
  mkdir -p "$extracted" "$CACHE_DIR"
  tar -xzf "$tmp/$ARCHIVE_NAME" -C "$extracted"

  if command -v rsync >/dev/null 2>&1; then
    rsync -a --ignore-existing "$extracted/" "$CACHE_DIR/"
  elif command -v python3 >/dev/null 2>&1; then
    python3 - "$extracted" "$CACHE_DIR" <<'PY'
import os, shutil, sys
src_root, dst_root = sys.argv[1], sys.argv[2]
for root, _, files in os.walk(src_root):
    rel = os.path.relpath(root, src_root)
    dst_dir = dst_root if rel == "." else os.path.join(dst_root, rel)
    os.makedirs(dst_dir, exist_ok=True)
    for name in files:
        dst_file = os.path.join(dst_dir, name)
        if not os.path.exists(dst_file):
            shutil.copy2(os.path.join(root, name), dst_file)
PY
  else
    cp -rn "$extracted"/. "$CACHE_DIR"/
  fi

  for sub in social-maps census-zips fcc-coverage; do
    if [ -d "$CACHE_DIR/$sub" ]; then
      n="$(find "$CACHE_DIR/$sub" -type f | wc -l | tr -d ' ')"
      echo "  $CACHE_DIR/$sub: $n file(s)"
    fi
  done
}

case "${1:-}" in
  push) cmd_push ;;
  pull) cmd_pull ;;
  *)
    echo "Usage: $0 <push|pull>" >&2
    exit 1
    ;;
esac
