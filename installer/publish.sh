#!/usr/bin/env bash
set -euo pipefail
tag="live-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}"
version=$(jq -er '.version | select(test("^[0-9]+[.][0-9]+[.][0-9]+$"))' release/version.json)
node installer/manifest.mjs "$tag" "$RUNNER_TEMP/install.json"
notes="$RUNNER_TEMP/whiskey-notes.md"
{
  printf 'Download **[Whiskey.exe](https://github.com/%s/releases/download/%s/Whiskey.exe)** and open it. It installs the launcher, runtime, shaders, and supporting libraries.\n\n' "$GITHUB_REPOSITORY" "$tag"
  jq -r '.notes[] | "- " + .' release/version.json
  printf '\n[Full changelog](https://github.com/%s/blob/%s/CHANGELOG.md)\n' "$GITHUB_REPOSITORY" "$GITHUB_SHA"
} > "$notes"
files=(installer/Whiskey.exe "$RUNNER_TEMP/install.json")
source="source/$version/Whiskey-$version-source.zip"
if [[ -f "$source" ]]; then files+=("$source"); fi
gh release create "$tag" "${files[@]}" --draft --target "$GITHUB_SHA" --title "Whiskey $version" --notes-file "$notes"
gh release edit "$tag" --draft=false --latest
