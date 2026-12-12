#!/usr/bin/env bash
# Shared release arguments and asset names.
set -euo pipefail

release_error() { printf 'Release: %s\n' "$*" >&2; exit 1; }
require_version() {
  [[ "${1:-}" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || release_error "Expected MAJOR.MINOR.PATCH, got ${1:-<empty>}"
}
release_platforms() { printf '%s\n' darwin_amd64 darwin_arm64 linux_amd64 linux_arm64 windows_amd64; }
# Windows gets a zip, the archive Explorer and Expand-Archive open.
archive_name() {
  local version=$1 platform=$2 extension=tar.gz
  [[ "$platform" != windows_* ]] || extension=zip
  printf 'dopbase_%s_%s.%s\n' "$version" "$platform" "$extension"
}
release_assets() {
  local version=$1 platform
  require_version "$version"
  while IFS= read -r platform; do archive_name "$version" "$platform"; done < <(release_platforms)
}
binary_name() { if [[ "$1" == windows ]]; then echo dopbase.exe; else echo dopbase; fi; }
archive_members() { printf '%s\n' "$(binary_name "$1")" CHANGELOG.md LICENSE NOTICE; }
# A zip lists in the order its tool wrote it, so zips compare sorted.
list_archive() {
  case "$1" in
    *.zip) unzip -Z1 "$1" | LC_ALL=C sort ;;
    *) tar -tzf "$1" ;;
  esac
}
expected_members() {
  case "$1" in
    *.zip) archive_members windows | LC_ALL=C sort ;;
    *) archive_members unix ;;
  esac
}
test_archive() {
  case "$1" in
    *.zip) unzip -tq "$1" >/dev/null ;;
    *) gzip -t "$1" ;;
  esac
}
