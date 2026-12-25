#!/usr/bin/env bash
# 공개 저장소 push 전 비밀값·호스트 홈 경로 검사 (PROJECT_RULES 「공개 저장소 — 비밀값·계좌 정보」).
#
# 이 저장소는 공개다. push 하려는 커밋 범위(기본: origin/main..HEAD)의 추가·삭제 줄과
# 커밋 메시지에 로컬 설정(.env 등)의 실제 비밀값·계좌번호·HTS ID 가 들어 있거나,
# 추가 줄·커밋 메시지에 호스트 홈 경로 표기가 들어 있으면 실패한다.
# 또한 로컬 설정의 모든 값에서 뽑은 이메일 주소(.env.example 공개 기본값 제외)가
# 추가 줄(+) 또는 커밋 메시지에 들어 있으면 실패한다(기존 공개 이력에서 지우는 줄(-)은 허용).
# 값은 메모리에서만 쓰고 화면에는 키 이름·커밋·경로만 찍는다(값·일부도 출력하지 않음).
#
# 사용: scripts/check-public-push.sh [기준=origin/main] [대상=HEAD]
#   분류 조회(값은 읽거나 출력하지 않음, 시험용):
#     --classify-key KEY
#     --classify-keys-from [--include-commented] FILE
#   .env 의 모든 키는 기본 비밀이다. 아래 NON_SECRET_KEYS(명백한 운영 설정)만 제외한다(fail-closed).
#   추가 값 파일: PUBLIC_PUSH_SECRET_FILES="경로1 경로2" (KEY=VALUE 형식, 읽을 수 있는 것만)
set -euo pipefail

NON_SECRET_KEYS=" \
  API_GATEWAY_DATA_DIR API_GATEWAY_PORT API_GATEWAY_REQUIRED_CREDENTIAL_FILES APP_GID APP_UID AWS_DEFAULT_REGION BACKTESTER_DATA_DIR \
  CANDLE_BONDS_DATA_DIR CANDLE_DERIVATIVES_DATA_DIR CANDLE_INDEX_CALENDAR_EVIDENCE_AT \
  CANDLE_INDEX_DATA_DIR CANDLE_INGESTION_AUTO_PROMOTE CANDLE_INGESTION_RUN_REQUEST_CAP \
  CANDLE_INGESTION_RUN_WALL_SECONDS CANDLE_INGESTION_SEED_ASSET CANDLE_INGESTION_SEED_ONCE \
  CANDLE_INGESTION_SEED_SYMBOL CANDLE_MINUTE_PERIODS CANDLE_SLOT_CONTRACT_DIR \
  CANDLE_STORE_DATA_DIR CANDLE_UPDATE_AT CANDLE_UPDATE_AT_KRX CANDLE_UPDATE_AT_NXT \
  CANDLE_UPDATE_ENABLED CANDLE_UPDATE_THROTTLE_MS CANDLE_UPDATE_VENUES \
  CANDLE_UPDATE_WINDOW_DAYS_D CONTEXT_SERVICE_DATA_DIR CONTEXT_SERVICE_KR_BUNDLE_TOSS_LIMIT \
  CORE_ENGINE_DATA_DIR CORE_ENGINE_PORT DAILY_PORTFOLIO_SNAPSHOT_ENABLED DIAGNOSTICS_DATA_DIR DOCKER_GID \
  FEED_AUCTION_INDICATION FEED_FILL_BUDGET_MODE FILL_NOTICE_SOURCE IMAGE_TAG \
  INVESTOR_FLOW_DATA_DIR KIS_API_TIMEOUT KIS_COLLECTION_RPS KIS_PRODUCT_CODE \
  KIS_PROD_COLLECTION_PERCENT KIS_PROD_URL KIS_PROD_WS_URL KIS_REIMPORT_DATA_DIR KIWOOM_PRODUCT_CODE KIWOOM_PROD_URL \
  KIWOOM_PROD_WS_URL LEAN_BACKTEST_TIMEOUT_SECONDS LEAN_CONTAINER_CPUS LEAN_CONTAINER_MEMORY \
  LEAN_CONTAINER_PIDS_LIMIT LEAN_ENGINE_IMAGE LEAN_IMAGE_PULL_TIMEOUT_SECONDS \
  LEAN_MAX_CONCURRENT_RUNS LS_COORDINATOR_PORT LS_COORDINATOR_SECRETS_DIR \
  LS_EGRESS_FIREWALL_STATE_REQUIRED LS_FEED_AUTHORITY_DATA_DIR LS_FEED_AUTHORITY_GID \
  LS_FEED_AUTHORITY_UID LS_FEED_CONNECT_STAGGER_MS LS_FEED_INCLUDE_NONCOMMON LS_FEED_MARKETS \
  LS_FEED_MARKET_MODE LS_FEED_REGISTER_INTERVAL_MS LS_FEED_SUBSCRIBE \
  LS_FEED_WATCHLIST_POLL_SECONDS LS_FEED_WATCHLIST_ROOT LS_PROD_URL LS_PROD_WS_URL \
  MARKET_CANDLE_CAPTURE_ENABLED MCP_HOST MCP_PORT N1_RECONCILE_MAX_BYTES \
  N1_RECONCILE_MAX_ENTRIES N1_RECONCILE_MAX_SERIES N1_RECONCILE_MAX_WALL_SECONDS \
  NXT_ARCHIVER_DATA_DIR OLLAMA_BASE_URL OPENAI_API_VERSION OPEN_TRADING_API_MODE \
  OPERATIONS_DATA_DIR ORDER_ACCOUNT_PROFILE_DEFAULT ORDER_BROKER_PROVIDER_DEFAULT \
  POSTGRES_DATA_DIR POSTGRES_DB POSTGRES_PORT POSTGRES_USER \
  PREDICTION_MARKET_SNAPSHOT_SCHEDULER_ENABLED REDIS_PORT RUST_LOG \
  SEC_EGRESS_DIAGNOSTICS_HOST_DIR SEC_RECOVERY_DIAGNOSTIC_ANCHOR SEC_RECOVERY_FILE_GID \
  SEC_REQUEST_MIN_INTERVAL_SECONDS SHARED_DATA_DIR STRATEGY_BUILDER_DATA_DIR \
  TOSSINVEST_COMMUNITY_EXPORT_DIR TOSSINVEST_COMMUNITY_EXPORT_PATH TOSSINVEST_COMMUNITY_HTML \
  TOSSINVEST_PROD_URL TRADINGAGENTS_ANTHROPIC_EFFORT TRADINGAGENTS_BENCHMARK_TICKER \
  TRADINGAGENTS_CACHE_DIR TRADINGAGENTS_CHECKPOINT_ENABLED TRADINGAGENTS_DATA_DIR \
  TRADINGAGENTS_DEEP_THINK_LLM TRADINGAGENTS_GID TRADINGAGENTS_GOOGLE_THINKING_LEVEL \
  TRADINGAGENTS_LLM_BACKEND_URL TRADINGAGENTS_LLM_MAX_RETRIES TRADINGAGENTS_LLM_PROVIDER \
  TRADINGAGENTS_MARKET_PROFILE TRADINGAGENTS_MAX_DEBATE_ROUNDS TRADINGAGENTS_MAX_RISK_ROUNDS \
  TRADINGAGENTS_MEMORY_LOG_PATH TRADINGAGENTS_OPENAI_REASONING_EFFORT \
  TRADINGAGENTS_OUTPUT_LANGUAGE TRADINGAGENTS_QUICK_THINK_LLM TRADINGAGENTS_RESULTS_DIR \
  TRADINGAGENTS_STATE_DIR TRADINGAGENTS_TEMPERATURE TRADINGAGENTS_TOSS_EXPORTS_DIR \
  TRADINGAGENTS_UID TZ US_CANDLE_DEEPEN_AT_KST US_CANDLE_DEEPEN_ENABLED US_CANDLE_UPDATE_AT_ET \
  US_CANDLE_UPDATE_ENABLED US_MINUTE_EVICTION_RISK_THRESHOLD US_MINUTE_OVERHEAD_FACTOR WATCH_BOT_DEFAULT_LIMIT_AMOUNT WATCH_BOT_DEFAULT_LIMIT_BASIS \
  WATCH_BOT_DEFAULT_LIMIT_RATIO_PCT WEB_GATEWAY_BIND WEB_GATEWAY_PORT WTS_AUTH_DISABLED \
  WTS_LIVE_ORDERS_ENABLED \
"

is_non_secret() { case " $NON_SECRET_KEYS " in *" $1 "*) return 0 ;; esac; return 1; }

# 한 줄 파싱 → MTD_ENV_KEY/MTD_ENV_VALUE (scripts/lib/env-parse.sh 공용, 값 실행 없음).
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [[ -f "${SCRIPT_DIR}/lib/env-parse.sh" ]]; then
  # shellcheck source=lib/env-parse.sh
  source "${SCRIPT_DIR}/lib/env-parse.sh"
else
  # 단일 파일 임시 저장소 시험용 최소 대체 구현(라이브러리가 없을 때만 사용).
  mtd_parse_env_line() {
    local line="${1:-}" inc="${2:-0}"
    MTD_ENV_KEY=""; MTD_ENV_VALUE=""
    line="${line%$'\r'}"
    line="${line#"${line%%[![:space:]]*}"}"
    if [ "${line:0:1}" = "#" ]; then
      [ "${inc}" = "1" ] || return 1
      line="${line#\#}"; line="${line#"${line%%[![:space:]]*}"}"
    fi
    [ -n "${line}" ] || return 1
    case "${line}" in export[[:space:]]*) line="${line#export}"; line="${line#"${line%%[![:space:]]*}"}" ;; esac
    case "${line}" in *=*) ;; *) return 1 ;; esac
    local key="${line%%=*}" value="${line#*=}"
    [[ "${key}" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || return 1
    if [ "${#value}" -ge 2 ]; then
      case "${value}" in \"*\") value="${value:1:${#value}-2}" ;; \'*\') value="${value:1:${#value}-2}" ;; esac
    fi
    MTD_ENV_KEY="${key}"; MTD_ENV_VALUE="${value}"
    return 0
  }
fi

parse_env_line() {
  mtd_parse_env_line "$@" || return 1
  PK="${MTD_ENV_KEY}"
  PV="${MTD_ENV_VALUE}"
  return 0
}

if [ "${1:-}" = "--classify-key" ]; then
  [[ "${2:-}" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || { echo "유효하지 않은 키 이름" >&2; exit 2; }
  if is_non_secret "$2"; then echo non-secret; else echo secret; fi
  exit 0
fi
if [ "${1:-}" = "--classify-keys-from" ]; then
  shift; inc=0
  if [ "${1:-}" = "--include-commented" ]; then inc=1; shift; fi
  [ -r "${1:-}" ] || { echo "읽을 수 없는 파일" >&2; exit 2; }
  while IFS= read -r line || [ -n "$line" ]; do
    parse_env_line "$line" "$inc" || continue
    if is_non_secret "$PK"; then echo "$PK=non-secret"; else echo "$PK=secret"; fi
  done < "$1" | sort -u
  exit 0
fi

root="$(git rev-parse --show-toplevel)"
base="${1:-origin/main}"
target="${2:-HEAD}"

# 1) push 대상 확인: 공개 원격에는 main 만 둔다. 태그·stash·다른 브랜치 push 는 규칙 위반.
if [ "$(git -C "$root" rev-parse --abbrev-ref "$target" 2>/dev/null || echo HEAD)" != "main" ] && [ "$target" = "HEAD" ]; then
  echo "알림: 현재 HEAD 가 main 이 아니다 — 공개 원격에는 main 만 push 한다." >&2
fi

# 2) 비밀값 수집(메모리만). .env.example 의 공개 기본값은 제외.
declare -A secret=()
declare -A example_loaded=()
declare -A example_val=()
declare -A example_email=()
email_keys=()
email_vals=()
declare -A email_seen=()
email_regex='[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}'
load_example() { # 파일 경로 — 키\0값 과 공개 기본 이메일을 적재
  local ex="$1" line ex_em
  [ -n "${example_loaded[$ex]:-}" ] && return 0
  example_loaded["$ex"]=1
  [ -f "$ex" ] || return 0
  while IFS= read -r line || [ -n "$line" ]; do
    parse_env_line "$line" 0 || continue
    example_val["$ex|$PK"]="$PV"
    while IFS= read -r ex_em; do
      [ -n "$ex_em" ] && example_email["$ex|${ex_em,,}"]=1
    done < <(grep -oE "$email_regex" <<<"$PV" || true)
  done < "$ex"
}
is_example_email() { # email source-file
  local em_lc="${1,,}" src="${2:-}" ex
  for ex in "$root/.env.example" "${src%/*}/.env.example"; do
    load_example "$ex"
    [ -n "${example_email["$ex|$em_lc"]:-}" ] && return 0
  done
  return 1
}
add_email_needle() { # label value
  local k="$1" v="$2" v_lc="${2,,}"
  [ -n "$v" ] || return 0
  if [ -z "${email_seen[$v_lc]+x}" ]; then
    email_seen["$v_lc"]=1
    email_keys+=("$k")
    email_vals+=("$v")
  fi
}
mark_emails() { # key value source-file — 키 이름과 상관없이 값 안의 이메일을 추출
  local k="$1" v="$2" src="${3:-}" em
  while IFS= read -r em; do
    [ -n "$em" ] || continue
    is_example_email "$em" "$src" && continue
    add_email_needle "${k}(이메일)" "$em"
  done < <(grep -oE "$email_regex" <<<"$v" || true)
}
mark() { # key value source-file (value 는 이미 따옴표 제거됨)
  local k="$1" v="$2" src="${3:-}"
  is_non_secret "$k" && return 0
  [ "${#v}" -ge 6 ] || return 0
  case "$v" in true|false|changeme*|example*|your_*|YOUR_*|xxx*|http://localhost*|https://localhost*|http://127.0.0.1*|https://127.0.0.1*) return 0 ;; esac
  # 공개 기본값(.env.example 에 같은 값으로 적힌 것)은 비밀이 아니다 — 값 파일 옆과 이 저장소의 예시 둘 다 본다.
  local ex
  for ex in "$root/.env.example" "${src%/*}/.env.example"; do
    load_example "$ex"
    [ "${example_val["$ex|$k"]-__unset__}" = "$v" ] && return 0
  done
  # 이메일을 포함한 비밀 값(예: SEC_API_USER_AGENT)은 기존 공개 이력 삭제(-)를 통과시키고
  # 추가 줄(+)·커밋 메시지만 차단하도록 이메일 대조 경로로 보낸다.
  if [[ "$v" =~ $email_regex ]]; then
    add_email_needle "$k" "$v"
    return 0
  fi
  secret["$k"]="$v"
  local d="${v//-/}"
  [ "$d" != "$v" ] && [ "${#d}" -ge 6 ] && secret["$k(하이픈 제거)"]="$d"
  return 0
}
files=("$root/.env" "$root/.env.local")
for f in ${PUBLIC_PUSH_SECRET_FILES:-}; do files+=("$f"); done
for f in "${files[@]}"; do
  [ -r "$f" ] || continue
  while IFS= read -r line || [ -n "$line" ]; do
    parse_env_line "$line" 0 || continue
    mark "$PK" "$PV" "$f"
    mark_emails "$PK" "$PV" "$f"
  done < "$f"
done

total_checked=$(( ${#secret[@]} + ${#email_vals[@]} ))
if [ "$total_checked" -eq 0 ]; then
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
        git -C "$root" show "$c" -- "$p" 2>/dev/null | grep -qF -- "$v" && echo "$p" || true; done | tr '\n' ' ')"
      echo "✗ $k 값이 커밋 $c 의 diff 에 있음: ${paths:-(경로 확인 필요)}"
    done
    [ -n "$msg" ] && echo "✗ $k 값이 커밋 메시지에 있음"
  fi
done

# 3b) 이메일 주소 대조: 추가 줄(+)과 커밋 메시지에서만 실패(기존 공개 이력 삭제 줄(-)은 허용).
for i in "${!email_vals[@]}"; do
  k="${email_keys[$i]}"
  v="${email_vals[$i]}"
  for c in $commits; do
    short_c="$(git -C "$root" rev-parse --short "$c")"
    # EMAIL_ADDED_LINE_CHECK_BEGIN
    added_paths="$(git -C "$root" -c core.quotepath=false show --format= --unified=0 --no-color -m --first-parent "$c" 2>/dev/null | \
      awk -v needle="${v,,}" '
        /^diff --git / {
          in_hunk = 0
          cur = ""
          next
        }
        /^\+\+\+ / {
          p = substr($0, 5)
          if (substr(p, 1, 1) == "\"" && substr(p, length(p), 1) == "\"") {
            p = substr(p, 2, length(p) - 2)
          }
          if (substr(p, 1, 2) == "b/") {
            cur = substr(p, 3)
          } else {
            cur = p
          }
          next
        }
        /^@@ / {
          in_hunk = 1
          next
        }
        in_hunk && /^\+/ {
          if (index(tolower(substr($0, 2)), needle) > 0) {
            p_out = (cur != "" ? cur : "(경로 확인 필요)")
            if (!seen[p_out]++) {
              print p_out
            }
          }
        }
      ' | tr '\n' ' ')"
    if [ -n "$added_paths" ]; then
      fail=1
      echo "✗ ${k} 값이 커밋 ${short_c} 의 추가 줄에 있음: ${added_paths}"
    fi
    # EMAIL_ADDED_LINE_CHECK_END
    if git -C "$root" show -s --format='%B' "$c" | grep -qiF -- "$v"; then
      fail=1
      echo "✗ ${k} 값이 커밋 ${short_c} 의 메시지에 있음"
    fi
  done
done

# 4) 호스트 홈 경로 표기 검출(차단): 추가 줄과 커밋 메시지에 절대 홈 경로·WSL·JSON 이스케이프·작업폴더 홈 표기가 들어가면 실패.
#    컨테이너/CI 기본 사용자(appuser·node·runner·ubuntu·vscode·linuxbrew)와 문서 자리표시(user·username 등)만 허용한다.
home_path_re='(^|[^A-Za-z0-9._-])(((\\)?/home(\\)?/|(\\)?/Users(\\)?/|/mnt/[A-Za-z]/[Uu]sers/|-home-)[A-Za-z0-9._-]+|[A-Za-z]:[\\/]+[Uu]sers[\\/]+[A-Za-z0-9._-]+)'
home_allow_re='^((\\)?/home(\\)?/(appuser|node|runner|ubuntu|vscode|linuxbrew|user|username|yourname|your_user|example)|(\\)?/Users(\\)?/(Shared|you|user|username|yourname|your_user|example)|/mnt/[A-Za-z]/[Uu]sers/(user|username|yourname|your_user|example)|-home-(appuser|node|runner|ubuntu|vscode|linuxbrew|user|username|yourname|your_user|example)|[A-Za-z]:[\\/]+[Uu]sers[\\/]+(user|username|yourname|your_user|example))$'
host_home=""
host_user=""
if [ -n "${HOME:-}" ]; then
  host_home="${HOME%/}"
  case "$host_home" in
    /|/root|/home/appuser|/home/node|/home/runner|/home/ubuntu|/home/vscode|/home/user|/Users/user) host_home="" ;;
    /*/*)
      cand_user="${host_home##*/}"
      case "$cand_user" in
        ""|root|appuser|node|runner|ubuntu|vscode|linuxbrew|user|username|yourname|your_user|example|Shared|you) ;;
        *) [ "${#cand_user}" -ge 4 ] && host_user="$cand_user" ;;
      esac
      ;;
    *) host_home="" ;;
  esac
fi

has_host_home_path() {
  local text="$1"
  if [ -n "$host_home" ] && grep -aFq -- "$host_home" <<<"$text"; then
    return 0
  fi
  if [ -n "$host_user" ] && grep -aFq -- "-home-${host_user}" <<<"$text"; then
    return 0
  fi
  local matches
  matches="$(grep -aoE "$home_path_re" <<<"$text" || true)"
  [ -n "$matches" ] || return 1
  if printf '%s\n' "$matches" \
      | sed -E 's#^.*((\\)?/home(\\)?/|(\\)?/Users(\\)?/|/mnt/[A-Za-z]/[Uu]sers/|-home-|[A-Za-z]:[\\/]+[Uu]sers[\\/]+)#\1#' \
      | grep -avE "$home_allow_re" >/dev/null; then
    return 0
  fi
  return 1
}

for c in $commits; do
  short_c="$(git -C "$root" rev-parse --short "$c")"
  commit_added="$(git -C "$root" show --format= -m --first-parent "$c" 2>/dev/null | grep -aE '^\+' | grep -av '^+++' | sed 's/^+//' || true)"
  if [ -n "$commit_added" ] && has_host_home_path "$commit_added"; then
    fail=1
    paths="$(git -C "$root" diff-tree --root -m --first-parent --no-commit-id --name-only -r --diff-filter=AMRC "$c" | while IFS= read -r p; do
      [ -n "$p" ] || continue
      file_added="$(git -C "$root" show --format= -m --first-parent "$c" -- "$p" 2>/dev/null | grep -aE '^\+' | grep -av '^+++' | sed 's/^+//' || true)"
      [ -n "$file_added" ] && has_host_home_path "$file_added" && printf '%s\n' "$p"
    done | tr '\n' ' ')"
    echo "✗ 호스트 홈 경로 표기가 커밋 $short_c 의 추가 줄에 있음: ${paths:-(경로 확인 필요)}"
  fi
  commit_msg="$(git -C "$root" log -1 --format='%B' "$c" 2>/dev/null || true)"
  if [ -n "$commit_msg" ] && has_host_home_path "$commit_msg"; then
    fail=1
    echo "✗ 호스트 홈 경로 표기가 커밋 $short_c 의 메시지에 있음"
  fi
done

# 5) 패턴 경고(값을 몰라도 잡히는 형태): 추가 줄의 장문 JWT·KIS 형 토큰.
added="$(git -C "$root" log -p --format= "$range" | grep -E '^\+' | grep -v '^+++' || true)"
jwt=$(grep -cE 'eyJ[A-Za-z0-9_-]{40,}\.[A-Za-z0-9_-]{40,}\.' <<<"$added" || true)
if [ "${jwt:-0}" -gt 0 ]; then
  echo "⚠ 추가 줄에 JWT 형 문자열 ${jwt}건 — 공개 문서 예시인지 직접 확인(값 출력 안 함)."
fi

if [ "$fail" -ne 0 ]; then
  echo "push 금지: 위 커밋에서 비밀값·호스트 홈 경로를 빼고(이력에서 제거) 다시 검사하라." >&2
  exit 1
fi
echo "통과: $range ($(wc -l <<<"$commits")커밋) 에 로컬 비밀값·계좌·HTS ID·이메일·호스트 홈 경로 없음(대조 ${total_checked}종)."
