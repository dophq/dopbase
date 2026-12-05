#!/usr/bin/env bash
set -euo pipefail
# shellcheck source=scripts/release/common.sh
source "$(dirname "$0")/common.sh"
version=${1:?Usage: verify-assets.sh VERSION DIRECTORY}
directory=${2:?Missing directory}
expected=$(release_assets "$version")
cd "$directory"
actual=$(find . -maxdepth 1 -type f -name 'dopbase_*' -exec basename {} \; | LC_ALL=C sort)
[[ "$actual" == "$expected" ]] || release_error "Expected exactly these archives for $version: $expected; found: $actual"
assets=()
while IFS= read -r archive; do
  test_archive "$archive" || release_error "Damaged archive: $archive"
  [[ "$(list_archive "$archive")" == "$(expected_members "$archive")" ]] || release_error "Unexpected contents in $archive"
  assets+=("$archive")
done <<< "$expected"
sha256sum "${assets[@]}" > checksums.txt
sha256sum --check checksums.txt
