#!/usr/bin/env bash
set -euo pipefail
# shellcheck source=scripts/release/common.sh
source "$(dirname "$0")/common.sh"
binary=${1:?Usage: package-archive.sh BINARY VERSION OS ARCH OUTPUT_DIR}
version=${2:?Missing version}
asset_os=${3:?Missing OS}
asset_arch=${4:?Missing architecture}
output_dir=${5:?Missing output directory}
require_version "$version"
platform="${asset_os}_${asset_arch}"
release_platforms | grep -qx "$platform" || release_error "Unsupported platform"
[[ -f "$binary" && ! -L "$binary" ]] || release_error "Missing regular binary: $binary"
name=$(binary_name "$asset_os")
members=()
while IFS= read -r member; do members+=("$member"); done < <(archive_members "$asset_os")
mkdir -p "$output_dir"
output_dir=$(cd "$output_dir" && pwd)
archive="$output_dir/$(archive_name "$version" "$platform")"
rm -f "$archive"
package_dir=$(mktemp -d)
trap 'rm -rf "$package_dir"' EXIT
cp "$binary" "$package_dir/$name"
cp CHANGELOG.md LICENSE NOTICE "$package_dir/"
chmod 755 "$package_dir/$name"
chmod 644 "$package_dir/CHANGELOG.md" "$package_dir/LICENSE" "$package_dir/NOTICE"
export COPYFILE_DISABLE=1 COPY_EXTENDED_ATTRIBUTES_DISABLE=1
mkdir "$package_dir/extracted"
if [[ "$archive" == *.zip ]]; then
  # A zip can't date a file before 1980.
  TZ=UTC touch -t 198001010000.00 "${members[@]/#/$package_dir/}"
  # The Windows runner has 7-Zip but no zip; macOS and Linux have zip.
  if command -v zip >/dev/null; then
    (cd "$package_dir" && TZ=UTC zip -X -9 -q "$archive" "${members[@]}")
    unzip -q "$archive" -d "$package_dir/extracted"
  else
    (cd "$package_dir" && 7z a -tzip -mx=9 -mtc=off -bso0 -bsp0 "$archive" "${members[@]}")
    (cd "$package_dir/extracted" && 7z x -bso0 -bsp0 "$archive")
  fi
  [[ "$(cd "$package_dir/extracted" && find . -type f | sed 's|^\./||' | LC_ALL=C sort)" == "$(printf '%s\n' "${members[@]}" | LC_ALL=C sort)" ]] || release_error "Unexpected archive contents"
else
  TZ=UTC touch -t 197001010000.00 "${members[@]/#/$package_dir/}"
  if tar --version | grep -q 'GNU tar'; then
    tar --format=ustar --owner=0 --group=0 --numeric-owner -C "$package_dir" -cf - "${members[@]}"
  else
    tar --format=ustar --uid 0 --gid 0 --uname '' --gname '' -C "$package_dir" -cf - "${members[@]}"
  fi | gzip -n -9 > "$archive"
  gzip -t "$archive"
  [[ "$(tar -tzf "$archive")" == "$(archive_members "$asset_os")" ]] || release_error "Unexpected archive contents"
  tar -xzf "$archive" -C "$package_dir/extracted"
fi
[[ -x "$package_dir/extracted/$name" ]] || release_error "Packaged binary is not executable"
[[ "$("$package_dir/extracted/$name" --version)" == "v$version" ]] || release_error "Packaged binary version does not match $version"
printf 'Packaged %s (%s bytes)\n' "$archive" "$(wc -c < "$archive" | tr -d ' ')"
