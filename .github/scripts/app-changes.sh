#!/usr/bin/env bash
set -euo pipefail

if [[ "$#" -ne 2 ]]; then
  echo "usage: $0 <base> <head>" >&2
  exit 2
fi

base="$1"
head="$2"

mac=false
ios=false

while IFS= read -r path; do
  case "$path" in
    "desktop/appstore/"*|*.md)
      ;;
    desktop/plugins/ios|"desktop/plugins/ios/"*|"desktop/plugins/"*"/ios"|"desktop/plugins/"*"/ios/"*|"desktop/src-tauri/gen/apple/"*|desktop/src-tauri/Info.ios.plist)
      ios=true
      ;;
    desktop/src-tauri/Info.macos.plist|desktop/src-tauri/Entitlements.plist)
      mac=true
      ;;
    "desktop/"*|"frontend/packages/shared/"*)
      mac=true
      ios=true
      ;;
    *)
      ;;
  esac
done < <(git diff --name-only "$base" "$head")

echo "mac=$mac"
echo "ios=$ios"