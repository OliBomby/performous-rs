#!/usr/bin/env bash
# Run only in the publisher, after downloading this run's package artifacts.
set -euo pipefail

cd release
base="performous-rs-$TAG"
packages=(
  "$base-ubuntu_24.04.deb"
  "$base-debian_trixie.deb"
  "$base-fedora_43.rpm"
  "$base.AppImage"
  "$base-windows-x64.exe"
  "$base-windows-x64.zip"
  "$base-macos-x86_64.dmg"
  "$base-macos-arm64.dmg"
)

for package in "${packages[@]}"; do
  if [[ ! -f "$package" || ! -s "$package" || -L "$package" ]]; then
    echo "Missing or invalid package: $package" >&2
    exit 1
  fi
done
sha256sum "${packages[@]}" > SHA256SUMS

repo="repos/$GH_REPO"
verify_tag() {
  if [[ "$(gh api "$repo/commits/refs/tags/$TAG" --jq .sha)" != "$REVISION" ]]; then
    echo "Tag $TAG no longer points to $REVISION" >&2
    exit 1
  fi
}

verify_tag
tags=$(gh api --paginate "$repo/releases?per_page=100" --jq '.[].tag_name')
if grep -Fxq "$TAG" <<< "$tags"; then
  echo "A release or draft already exists for $TAG" >&2
  exit 1
fi

prerelease=false
if [[ "$TAG" == *-rc* ]]; then
  prerelease=true
fi

notes=(-F generate_release_notes=true)
if [[ -s "../.github/releases/$TAG.md" ]]; then
  notes=(-f body="$(cat "../.github/releases/$TAG.md")")
fi

id=$(gh api "$repo/releases" -f tag_name="$TAG" -f target_commitish="$REVISION" \
  -f name="Performous-rs $TAG" -F draft=true -F prerelease="$prerelease" \
  "${notes[@]}" --jq .id)
gh release upload "$TAG" "${packages[@]}" SHA256SUMS

# Check GitHub's stored digests, including the checksum file, before locking the release.
uploaded=$(gh api "$repo/releases/$id/assets" --jq '.[] | "\(.digest)  \(.name)"')
expected=$({ cat SHA256SUMS; sha256sum SHA256SUMS; } | sed 's/^/sha256:/')
diff -u <(sort <<< "$expected") <(sort <<< "$uploaded")
verify_tag

if [[ "$DRAFT" == false ]]; then
  immutable=$(gh api --method PATCH "$repo/releases/$id" -F draft=false --jq .immutable)
  if [[ "$immutable" != true ]]; then
    echo "::error::Release published without immutability. Check the repository's Releases settings."
    exit 1
  fi
fi
