#!/usr/bin/env bash
# Signs the app with a certificate that stays on this Mac. macOS keeps what the user allows an app under who signed it:
# signed for one build alone, it would ask again for the camera, the microphone and the rest after each install.
#   scripts/sign-mac.sh <Kikimimi.app>
set -euo pipefail
app=$1
keys="$HOME/Library/Application Support/dev.imgabriel.meeting-recorder/signing"
keychain=$keys/Kikimimi.keychain-db
work=$(mktemp -d)
usual=()
while IFS= read -r one; do usual+=("$one"); done < <(security list-keychains -d user | sed -nE 's/^ *"(.*)"$/\1/p')
# Where this user's programs look for a certificate: in the usual keychains, and in these too.
look_in() { security list-keychains -d user -s ${usual[@]+"${usual[@]}"} "$@"; }
trap 'look_in || true; rm -rf "$work"' EXIT

# The certificate is made once, and again when it is lost. It has a keychain of its own, so that nobody has to give the
# password of the Mac's.
opens() { security unlock-keychain -p "$(cat "$keys/password" 2>/dev/null)" "$keychain" 2>/dev/null; }
if ! opens; then
  mkdir -p "$keys"
  chmod 700 "$keys"
  cat > "$work/request" <<REQUEST
[req]
prompt = no
distinguished_name = who
x509_extensions = what
[who]
CN = Kikimimi
[what]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
REQUEST
  # macOS' own openssl: a newer one packs the two in a way that a keychain does not read.
  openssl=/usr/bin/openssl
  password=$($openssl rand -hex 24)
  $openssl req -x509 -newkey rsa:2048 -nodes -days 7300 -config "$work/request" -keyout "$work/key" -out "$work/certificate"
  $openssl pkcs12 -export -name Kikimimi -inkey "$work/key" -in "$work/certificate" -out "$work/both" -passout "pass:$password"
  # What is left of a time when this went wrong.
  rm -f "$keys/password"
  security delete-keychain "$keychain" 2>/dev/null || rm -f "$keychain"
  security create-keychain -p "$password" "$keychain"
  security set-keychain-settings "$keychain"
  security import "$work/both" -f pkcs12 -k "$keychain" -P "$password" -T /usr/bin/codesign
  # Without this macOS asks for the password each time.
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain" >/dev/null
  (umask 077 && printf %s "$password" > "$keys/password")
fi

who=$(security find-identity -p codesigning "$keychain" | sed -nE 's/^ *1\) ([0-9A-F]{40}) .*/\1/p' | head -1)
look_in "$keychain"
codesign --force --keychain "$keychain" -s "${who:?there is no certificate in $keychain}" "$app"
codesign --verify --strict "$app"
