#!/usr/bin/env bash
# Usage: scripts/fetch-inkuno-package.sh
#
# Fetches Inkuno's Swift package InkunoMarkdown (the iPhone document viewer) and the fonts it draws
# with into ios/Vendor (gitignored), at the Inkuno commit or tag that Cargo.toml pins for inkuno-ffi.
# The package's Swift bindings call inkuno-ffi, which hoomate-ffi links, so both must come from the
# same commit: the pin in Cargo.toml is the one source of both.
#
# SwiftPM can't take the package by URL: it is in a folder of the Inkuno repository, not at its root.
# So it is fetched here and used as a local package (ios/project.yml). scripts/build-ios-core.sh runs
# this script; it does nothing when ios/Vendor already holds the pinned commit. Outputs:
#   ios/Vendor/InkunoMarkdown/   the package (products InkunoMarkdown, InkunoCore)
#   ios/Vendor/Fonts/            Inter, JetBrains Mono and Source Serif 4, with their licenses (SIL OFL)
set -euo pipefail
cd "$(dirname "$0")/.."

line=$(grep -E '^inkuno-ffi = ' Cargo.toml) || {
    echo "error: no inkuno-ffi line in Cargo.toml" >&2
    exit 1
}
url=$(sed -E 's/.*git = "([^"]+)".*/\1/' <<<"$line")
ref=$(sed -E 's/.*(rev|tag) = "([^"]+)".*/\2/' <<<"$line")
if [ "$url" = "$line" ] || [ "$ref" = "$line" ]; then
    echo "error: inkuno-ffi in Cargo.toml needs git = \"...\" and rev = \"...\" or tag = \"...\"" >&2
    exit 1
fi

vendor=ios/Vendor
stamp="$vendor/inkuno-ref"
if [ -f "$stamp" ] && [ "$(cat "$stamp")" = "$ref" ] && [ -f "$vendor/InkunoMarkdown/Package.swift" ]; then
    echo "ios/Vendor already holds Inkuno $ref"
    exit 0
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git -C "$work" init -q
git -C "$work" remote add origin "$url"
git -C "$work" fetch -q --depth 1 --filter=blob:none origin "$ref"
git -C "$work" sparse-checkout set --no-cone /ios/Packages/InkunoMarkdown/ /crates/inkuno-ui/assets/fonts/
git -C "$work" checkout -q FETCH_HEAD

rm -rf "$vendor/InkunoMarkdown" "$vendor/Fonts"
mkdir -p "$vendor/Fonts"
cp -R "$work/ios/Packages/InkunoMarkdown" "$vendor/InkunoMarkdown"
# The faces Inkuno's own iPhone app bundles (its ios/project.yml), listed under UIAppFonts in ours.
for font in Inter-Regular.otf Inter-Medium.otf Inter-SemiBold.otf Inter-Bold.otf Inter-Italic.otf \
    Inter-BoldItalic.otf Inter-MediumItalic.otf Inter-SemiBoldItalic.otf "JetBrainsMono[wght].ttf" \
    JetBrainsMono-Bold.ttf "JetBrainsMono-Italic[wght].ttf" JetBrainsMono-BoldItalic.ttf \
    SourceSerif4-Semibold.otf LICENSE-Inter.txt LICENSE-JetBrains-Mono.txt LICENSE-Source-Serif.txt; do
    cp "$work/crates/inkuno-ui/assets/fonts/$font" "$vendor/Fonts/"
done
echo "$ref" >"$stamp"
echo "fetched Inkuno's InkunoMarkdown package and fonts at $ref into $vendor"
