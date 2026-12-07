#!/usr/bin/env bash
# 공개 저장소 push 전 비밀값 검사 (PROJECT_RULES 「공개 저장소 — 비밀값·계좌 정보」).
#
# 이 저장소는 공개다. push 하려는 커밋 범위(기본: origin/main..HEAD)의 추가·삭제 줄과
# 커밋 메시지에 로컬 설정(.env 등)의 실제 비밀값·계좌번호·HTS ID 가 들어 있으면 실패한다.
# 값은 메모리에서만 쓰고 화면에는 키 이름·커밋·경로만 찍는다(값·일부도 출력하지 않음).
#
# 사용: scripts/check-public-push.sh [기준=origin/main] [대상=HEAD]
#   추가 값 파일: PUBLIC_PUSH_SECRET_FILES="경로1 경로2" (KEY=VALUE 형식, 읽을 수 있는 것만)
set -euo pipefail

root="$(git rev-parse --show-toplevel)"
base="${1:-origin/main}"
target="${2:-HEAD}"

# 1) push 대상 확인: 공개 원격에는 main 만 둔다. 태그·stash·다른 브랜치 push 는 규칙 위반.
if [ "$(git -C "$root" rev-parse --abbrev-ref "$target" 2>/dev/null || echo HEAD)" != "main" ] && [ "$target" = "HEAD" ]; then
  echo "알림: 현재 HEAD 가 main 이 아니다 — 공개 원격에는 main 만 push 한다." >&2
fi

# 2) 비밀값 수집(메모리만). .env.example 의 공개 기본값은 제외.
declare -A secret=()
mark() { # key value source-file
  local k="$1" v="$2" src="${3:-}"
  v="${v%$'\r'}"; v="${v#\"}"; v="${v%\"}"; v="${v#\'}"; v="${v%\'}"
  [ "${#v}" -ge 6 ] || return 0
  case "$v" in /*|./*|http://*|https://*|true|false|changeme*|example*|your_*|YOUR_*|xxx*) return 0 ;; esac
  # 공개 기본값(.env.example 에 같은 값으로 적힌 것)은 비밀이 아니다 — 값 파일 옆과 이 저장소의 예시 둘 다 본다.
  local ex
  for ex in "$root/.env.example" "${src%/*}/.env.example"; do
    [ -f "$ex" ] && grep -qE "^[[:space:]]*(export[[:space:]]+)?$k=[\"']?$(printf '%s' "$v" | sed 's/[][\.*^$/]/\\&/g')[\"']?[[:space:]]*$" "$ex" 2>/dev/null && return 0
  done
  secret["$k"]="$v"
  local d="${v//-/}"
  [ "$d" != "$v" ] && [ "${#d}" -ge 6 ] && secret["$k(하이픈 제거)"]="$d"
  return 0
}
files=("$root/.env" "$root/.env.local")
for f in ${PUBLIC_PUSH_SECRET_FILES:-}; do files+=("$f"); done
pattern='^[[:space:]]*(export[[:space:]]+)?[A-Z0-9_]*(APPKEY|APP_KEY|APPSECRET|APP_SECRET|SECRET|TOKEN|ACCOUNT|CANO|ACNT|ACCT|HTS|PASSWORD|PASSWD|PRIVATE_KEY|API_KEY)[A-Z0-9_]*='
for f in "${files[@]}"; do
  [ -r "$f" ] || continue
  while IFS= read -r line; do
    line="${line#export }"
    mark "${line%%=*}" "${line#*=}" "$f"
  done < <(grep -E "$pattern" "$f" || true)
done

if [ "${#secret[@]}" -eq 0 ]; then
  echo "실패: 대조할 비밀값을 하나도 읽지 못했다(.env 없음). 값이 있는 설정 파일을 PUBLIC_PUSH_SECRET_FILES 로 지정하라" >&2
  echo "      (예: 백테스트 저장소는 PUBLIC_PUSH_SECRET_FILES=../mytradingdesk/.env). 값 대조 없이 통과시키지 않는다." >&2
  exit 3
fi

# 3) 범위 안 커밋의 메시지·diff 에서 값 대조.
range="$base..$target"
if ! git -C "$root" rev-parse -q --verify "$base" >/dev/null; then
  echo "기준 $base 를 찾을 수 없다 — git fetch 후 다시 실행." >&2
  exit 2
fi
commits="$(git -C "$root" rev-list "$range")"
if [ -z "$commits" ]; then
  echo "push 할 커밋 없음($range)."
  exit 0
fi
fail=0
for k in "${!secret[@]}"; do
  v="${secret[$k]}"
  hits="$(git -C "$root" log --format='%h' -S"$v" "$range" 2>/dev/null || true)"
  msg="$(git -C "$root" log --format='%h %B' "$range" | grep -F -- "$v" >/dev/null && echo 1 || true)"
  if [ -n "$hits" ] || [ -n "$msg" ]; then
    fail=1
    for c in $hits; do
      paths="$(git -C "$root" show --format= --name-only "$c" | while read -r p; do
        git -C "$root" show "$c" -- "$p" 2>/dev/null | grep -qF -- "$v" && echo "$p"; done | tr '\n' ' ')"
      echo "✗ $k 값이 커밋 $c 의 diff 에 있음: ${paths:-(경로 확인 필요)}"
    done
    [ -n "$msg" ] && echo "✗ $k 값이 커밋 메시지에 있음"
  fi
done

# 4) 패턴 경고(값을 몰라도 잡히는 형태): 추가 줄의 장문 JWT·KIS 형 토큰.
added="$(git -C "$root" log -p --format= "$range" | grep -E '^\+' | grep -v '^+++' || true)"
jwt=$(grep -cE 'eyJ[A-Za-z0-9_-]{40,}\.[A-Za-z0-9_-]{40,}\.' <<<"$added" || true)
if [ "${jwt:-0}" -gt 0 ]; then
  echo "⚠ 추가 줄에 JWT 형 문자열 ${jwt}건 — 공개 문서 예시인지 직접 확인(값 출력 안 함)."
fi

if [ "$fail" -ne 0 ]; then
  echo "push 금지: 위 커밋에서 비밀값을 빼고(이력에서 제거) 다시 검사하라." >&2
  exit 1
fi
echo "통과: $range ($(wc -l <<<"$commits")커밋) 에 로컬 비밀값·계좌·HTS ID 없음(대조 ${#secret[@]}종)."
