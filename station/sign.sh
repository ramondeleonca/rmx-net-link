#!/bin/sh
# Signs an app the same way every time, so macOS remembers its permissions across rebuilds.
# The first run makes a self-signed certificate in a keychain file of its own. It is trusted by
# nothing and never leaves this Mac. Its password lies beside it, so programs you run can use it. Delete the two signing files to start over.
set -e
app=$1
folder="$HOME/.config/rmx-net-link"
keychain="$folder/signing.keychain-db"
name="rmx-net-link local signing"
umask 077
mkdir -p "$folder"
if [ ! -f "$keychain" ]; then
  work=$(mktemp -d)
  trap 'rm -r "${work:?}"' EXIT
  /usr/bin/openssl rand -hex 16 > "$folder/signing.password"
  password=$(cat "$folder/signing.password")
  printf '[req]\ndistinguished_name=n\nx509_extensions=e\nprompt=no\n[n]\nCN=%s\n[e]\nbasicConstraints=critical,CA:false\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=critical,codeSigning\n' "$name" > "$work/config"
  /usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 7300 -config "$work/config" -keyout "$work/key" -out "$work/cert"
  /usr/bin/openssl pkcs12 -export -inkey "$work/key" -in "$work/cert" -out "$work/both.p12" -passout "file:$folder/signing.password"
  security create-keychain -p "$password" "$work/signing.keychain-db"
  security import "$work/both.p12" -k "$work/signing.keychain-db" -P "$password" -T /usr/bin/codesign >/dev/null
  security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$work/signing.keychain-db" >/dev/null
  mv "$work/signing.keychain-db" "$keychain"
fi
security unlock-keychain -p "$(cat "$folder/signing.password")" "$keychain"
certificate=$(security find-certificate -c "$name" -Z "$keychain" | awk '/SHA-1/ { print $NF }')
codesign --force --sign "$certificate" --keychain "$keychain" "$app"
