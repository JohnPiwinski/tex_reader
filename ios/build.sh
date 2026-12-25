#!/bin/sh
# Build TeX Reader for iOS and wrap it in an .app bundle. Runs on macOS with
# Xcode installed (Apple's SDK is only available there).
#
#   ios/build.sh sim      -> out/ios/sim/TeXReader.app     (Apple-silicon simulator)
#   ios/build.sh device   -> out/ios/device/TeXReader.app  (unsigned, arm64 iPhone/iPad)
#                            and out/ios/TeXReader-unsigned.ipa
#
# BUNDLE_ID can be set to your own identifier before signing.
set -eu
cd "$(dirname "$0")/.."

kind="${1:-sim}"
bundle_id="${BUNDLE_ID:-org.example.texreader}"
export IPHONEOS_DEPLOYMENT_TARGET=15.0

case "$kind" in
    sim) target=aarch64-apple-ios-sim; platform=iPhoneSimulator ;;
    device) target=aarch64-apple-ios; platform=iPhoneOS ;;
    *) echo "usage: $0 sim|device" >&2; exit 2 ;;
esac

rustup target add "$target"
cargo build --release -p reader-app --bin tex-reader --target "$target"

app="out/ios/$kind/TeXReader.app"
rm -rf "$app"
mkdir -p "$app"
cp "target/$target/release/tex-reader" "$app/tex-reader"
platform_lower=$(echo "$platform" | tr '[:upper:]' '[:lower:]')
sed -e "s/@BUNDLE_ID@/$bundle_id/" -e "s/@PLATFORM@/$platform/" -e "s/@PLATFORM_LOWER@/$platform_lower/" \
    ios/Info.plist.in > "$app/Info.plist"
plutil -lint "$app/Info.plist"

if [ "$kind" = sim ]; then
    # The simulator accepts an ad-hoc signature.
    codesign --force --sign - --timestamp=none "$app"
else
    # Unsigned: a real device needs it signed with your Apple ID first.
    (cd out/ios/device && rm -rf Payload && mkdir Payload && cp -R TeXReader.app Payload/ \
        && rm -f ../TeXReader-unsigned.ipa && zip -qry ../TeXReader-unsigned.ipa Payload && rm -rf Payload)
    echo "out/ios/TeXReader-unsigned.ipa"
fi
echo "$app"
