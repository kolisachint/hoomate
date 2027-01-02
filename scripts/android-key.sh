#!/usr/bin/env bash
# Usage: scripts/android-key.sh [OWNER/REPO]      (default: kolisachint/hoomate)
#
# Once, on your own computer: makes the key that signs the Android app and stores it in the
# repository's Actions secrets, where only the release job can use it. Android installs an update
# only when the same key signed it, so keep the folder this prints: it is the one copy outside
# GitHub. Run it again to store the same key again (a new repository, a lost secret); it never
# replaces a key that is there. Needs openssl and a signed-in gh.
set -euo pipefail

repo="${1:-kolisachint/hoomate}"
home="$HOME/.hoomate-android-key"
key="$home/hoomate-android.p12"
word="$home/password"

command -v openssl >/dev/null || { echo "openssl is needed" >&2; exit 1; }
gh auth status >/dev/null 2>&1 || { echo "sign in to GitHub first: gh auth login" >&2; exit 1; }

umask 077
mkdir -p "$home"
if [ ! -f "$key" ]; then
    openssl rand -hex 24 | tr -d '\n' >"$word"
    work="$(mktemp -d)"
    trap 'rm -rf "$work"' EXIT
    openssl req -x509 -newkey rsa:4096 -sha256 -days 10950 -nodes -subj "/CN=hoomate" \
        -keyout "$work/key.pem" -out "$work/cert.pem" 2>/dev/null
    openssl pkcs12 -export -name hoomate -inkey "$work/key.pem" -in "$work/cert.pem" \
        -passout "file:$word" -out "$work/new.p12"
    mv "$work/new.p12" "$key"
fi

base64 <"$key" | tr -d '\n' | gh secret set ANDROID_KEYSTORE_BASE64 --repo "$repo"
gh secret set ANDROID_KEYSTORE_PASSWORD --repo "$repo" <"$word"
echo "Done. Keep a copy of $home somewhere safe: every update needs this key."
