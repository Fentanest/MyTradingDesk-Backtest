#!/usr/bin/env bash
# ops/systemd 의 unit 원본은 저장소 위치를 모른다(@PROJECT_ROOT@ 자리표시자).
# 이 스크립트가 지금 checkout 의 절대 경로로 채워 systemd unit 디렉터리에 설치한다.
# 저장소를 옮기거나 다른 호스트에 둘 때는 새 위치에서 다시 실행한다.
#
#   sudo scripts/install-systemd-units.sh                 # ops/systemd 전부
#   sudo scripts/install-systemd-units.sh a.service b.timer
#   SYSTEMD_UNIT_DIR=/tmp/out scripts/install-systemd-units.sh   # 렌더링만(daemon-reload 생략)
#
# 설치만 한다. enable/start/restart 는 하지 않는다.
set -euo pipefail

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
SOURCE_DIR="$PROJECT_ROOT/ops/systemd"
TARGET_DIR="${SYSTEMD_UNIT_DIR:-/etc/systemd/system}"

# systemd 는 % 를 specifier 로, 공백을 인수 구분으로 읽는다. sed 구분자 | 도 막는다.
case "$PROJECT_ROOT" in
  *[[:space:]%\|\\]*)
    echo "unsupported characters in project root: $PROJECT_ROOT" >&2
    exit 2
    ;;
esac

units=("$@")
if [ "${#units[@]}" -eq 0 ]; then
  mapfile -t units < <(cd "$SOURCE_DIR" && find . -maxdepth 1 -type f \( -name '*.service' -o -name '*.timer' \) -printf '%f\n' | sort)
fi

staging="$(mktemp -d)"
trap 'rm -rf "$staging"' EXIT

for unit in "${units[@]}"; do
  case "$unit" in
    */* | "") echo "unit name must be a bare file name: $unit" >&2; exit 2 ;;
  esac
  [ -f "$SOURCE_DIR/$unit" ] || { echo "no such unit in $SOURCE_DIR: $unit" >&2; exit 2; }
  rendered="$(sed "s|@PROJECT_ROOT@|$PROJECT_ROOT|g" "$SOURCE_DIR/$unit")"
  if grep -q '@[A-Z_]*@' <<<"$rendered"; then
    echo "unresolved placeholder in $unit" >&2
    exit 2
  fi
  printf '%s\n' "$rendered" >"$staging/$unit"
  install -m 0644 "$staging/$unit" "$TARGET_DIR/$unit"
  echo "installed $TARGET_DIR/$unit"
done

if [ -z "${SYSTEMD_UNIT_DIR:-}" ]; then
  systemctl daemon-reload
fi
