#!/bin/zsh
# Готовий Voice для людей: dist/Voice-macOS.dmg — усередині Voice.app і ярлик «Програми», куди її перетягнути.
# Одна програма і для Apple Silicon, і для Intel. Так збирає GitHub (.github/workflows/release.yml), можна й локально:
#   ./release.sh 1.0
#
# Підпис. Без платного Apple Developer: Gatekeeper при першому запуску попросить «Open Anyway» (див. README).
# Якщо задано VOICE_CERT_P12 (сертифікат .p12 у base64) і VOICE_CERT_PASSWORD — підписуємо ним. Сертифікат
# самопідписаний, але сталий: macOS прив'язує дозволи (Мікрофон, Універсальний доступ) до підпису, тож з ним
# дозволи не злітають після оновлення. Без нього — підпис ad-hoc, і дозволи доведеться давати після кожного оновлення.
# Оновлення з самої програми (Updater.swift) ставить нову версію лише з тим самим підписом, тож потребує сталого сертифіката.
set -euo pipefail
cd "$(dirname "$0")"

VERSION="${1:-0.0.0}"
VERSION="${VERSION#v}"
APP="build/Voice.app"
DMG="dist/Voice-macOS.dmg"

# --- Збірка (той самий install.sh, лише для обох архітектур і без локальної в'язки) -------------------
VOICE_UNIVERSAL=1 VOICE_ADHOC=1 ./install.sh --build
/usr/bin/plutil -replace CFBundleShortVersionString -string "$VERSION" "$APP/Contents/Info.plist"
/usr/bin/plutil -replace CFBundleVersion -string "${GITHUB_RUN_NUMBER:-$VERSION}" "$APP/Contents/Info.plist"
echo "архітектури: $(lipo -archs "$APP/Contents/MacOS/Voice")"

# --- Підпис -----------------------------------------------------------------------------------------
TMP=$(mktemp -d)
KC="$TMP/release.keychain-db"
SAVED=()
LIST_TOUCHED=0
cleanup() {
  if (( LIST_TOUCHED )); then security list-keychains -d user -s "${SAVED[@]}" || true; fi
  [[ -f "$KC" ]] && security delete-keychain "$KC" 2>/dev/null || true
  rm -rf "$TMP"
}
trap cleanup EXIT

if [[ -n "${VOICE_CERT_P12:-}" ]]; then
  PASS=$(/usr/bin/openssl rand -hex 16)
  print -r -- "$VOICE_CERT_P12" | /usr/bin/base64 --decode > "$TMP/cert.p12"
  security create-keychain -p "$PASS" "$KC"
  security set-keychain-settings "$KC"
  security unlock-keychain -p "$PASS" "$KC"
  security import "$TMP/cert.p12" -k "$KC" -P "${VOICE_CERT_PASSWORD:-}" -T /usr/bin/codesign >/dev/null
  security set-key-partition-list -S apple-tool:,apple: -s -k "$PASS" "$KC" >/dev/null
  rm -f "$TMP/cert.p12"
  SHA1=$(security find-identity -p codesigning "$KC" | awk '/\)/ {print $2; exit}')
  [[ "$SHA1" =~ '^[0-9A-F]{40}$' ]] || { echo "у VOICE_CERT_P12 немає сертифіката для підпису" >&2; exit 1; }
  # codesign бачить в'язку лише в списку пошуку користувача — додаємо на час підпису, потім повертаємо як було
  for k in ${(f)"$(security list-keychains -d user | sed -E 's/^[[:space:]]*"(.*)"[[:space:]]*$/\1/')"}; do
    [[ -n "$k" ]] && SAVED+=("$k")
  done
  LIST_TOUCHED=1
  security list-keychains -d user -s "${SAVED[@]}" "$KC"
  codesign --force --timestamp=none --keychain "$KC" --sign "$SHA1" "$APP"
  echo "підписано сталим сертифікатом (дозволи не злітатимуть після оновлень)"
else
  codesign --force --sign - "$APP"
  echo "УВАГА: підпис ad-hoc — після кожного оновлення дозволи macOS доведеться давати заново," >&2
  echo "УВАГА: і Voice не поставить цю версію сам («Оновити» в програмі): підпис щоразу інший" >&2
fi
codesign --verify --strict "$APP"
codesign -d -r- "$APP" 2>&1 | grep '^designated' || true

# --- Образ диска ------------------------------------------------------------------------------------
STAGE="$TMP/stage"
mkdir -p "$STAGE" dist
ditto "$APP" "$STAGE/Voice.app"
ln -s /Applications "$STAGE/Applications"
rm -f "$DMG"
hdiutil create -volname "Voice" -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$DMG" >/dev/null
echo "готово: $DMG ($(du -h "$DMG" | cut -f1), версія $VERSION)"
