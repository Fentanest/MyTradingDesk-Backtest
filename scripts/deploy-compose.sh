#!/usr/bin/env bash
# 결론: 소스 이미지 이름은 docker-compose.yml의 x-source-images만 소유하고,
# 배포는 coordinator를 먼저 교체해 현 identity의 firewall ready를 확정한 다음
# 전체 의존 서비스를 교체한다.
# 기각: ambient IMAGE_NAMESPACE/IMAGE_TAG는 실행자마다 조용히 다른 이미지를 고르고,
# coordinator·core를 동시 교체하면 60초 refresh 전 자동 ingestion이 구 identity
# state를 보고 실패한다. 일회성 namespace/tag 변경은 아래 명시적 CLI와 임시
# Compose override만 쓴다.
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [[ -f "${SCRIPT_DIR}/lib/common.sh" ]]; then
  # shellcheck source=lib/common.sh
  source "${SCRIPT_DIR}/lib/common.sh"
else
  mtd_sanitize_git_env() { unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_NAMESPACE GIT_PREFIX; }
fi
if [[ -f "${SCRIPT_DIR}/lib/docker-images.sh" ]]; then
  # shellcheck source=lib/docker-images.sh
  source "${SCRIPT_DIR}/lib/docker-images.sh"
else
  mtd_validate_image_namespace() { if [[ ! "${1}" =~ ^[A-Za-z0-9._/-]+$ || "${1}" == /* || "${1}" == */ || "${1}" == *//* ]]; then echo "잘못된 이미지 namespace입니다: ${1}" >&2; return 2; fi; }
  mtd_validate_image_tag() { if [[ -n "${1}" && ! "${1}" =~ ^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$ ]]; then echo "잘못된 이미지 tag입니다: ${1}" >&2; return 2; fi; }
  mtd_validate_bake_with_latest() { if [[ "${1}" == "1" && ( "${2}" != "1" || -z "${3}" || "${3}" == "latest" || "${3}" == "dev" ) ]]; then echo "--with-latest는 --multi-arch와 버전 --tag(latest·dev 제외)가 함께 필요합니다" >&2; return 2; fi; }
  mtd_reject_legacy_image_envs() { local k; for k in IMAGE_NAMESPACE IMAGE_TAG IMAGE_PULL_POLICY NO_CACHE; do if [[ -n "${!k:-}" ]]; then echo "${k} 환경변수 override는 지원하지 않습니다. 명시적 CLI 인자를 사용하세요." >&2; return 2; fi; done; }
fi
if [[ -f "${SCRIPT_DIR}/lib/deploy-common.sh" ]]; then
  # shellcheck source=lib/deploy-common.sh
  source "${SCRIPT_DIR}/lib/deploy-common.sh"
else
  mtd_deploy_set_mode() { if [[ "${MODE_WAS_SET:-0}" == "1" ]]; then echo "실행 모드는 하나만 지정할 수 있습니다" >&2; usage; exit 2; fi; MODE="$1"; MODE_WAS_SET=1; }
  mtd_deploy_cleanup_override_file() { if [[ -n "${OVERRIDE_FILE:-}" && -f "${OVERRIDE_FILE}" ]]; then rm -f -- "${OVERRIDE_FILE}"; fi; }
  mtd_deploy_verify_images() { local image label; for image in "${!UNIQUE_IMAGES[@]}"; do label="$(docker image inspect --format '{{index .Config.Labels "org.opencontainers.image.revision"}}' "${image}")"; if [[ "${label}" != "${EXPECTED_REVISION}" ]]; then echo "source image revision 불일치: ${image}: ${label:-<empty>} != ${EXPECTED_REVISION}" >&2; exit 1; fi; done; }
  mtd_deploy_verify_running_containers() { local service container_id label state; for service in "${BUILD_SERVICES[@]}"; do container_id="$(compose ps --all --quiet "${service}")"; if [[ -z "${container_id}" || "${container_id}" == *$'\n'* ]]; then echo "실행 source container를 하나로 확정할 수 없습니다: ${service}" >&2; exit 1; fi; state="$(docker inspect --format '{{.State.Status}}' "${container_id}")"; label="$(docker inspect --format '{{index .Config.Labels "org.opencontainers.image.revision"}}' "${container_id}")"; if [[ "${state}" != "running" || "${label}" != "${EXPECTED_REVISION}" ]]; then echo "실행 source container 검증 실패: ${service}: state=${state} revision=${label:-<empty>}" >&2; exit 1; fi; done; }
  mtd_deploy_wait_for_coordinator_ready() { local timeout="$1" ready_message="$2" exited_message="$3" timeout_message="$4" container_id health deadline; deadline=$((SECONDS + timeout)); while (( SECONDS < deadline )); do container_id="$(compose ps --all --quiet ls-coordinator)"; if [[ -n "${container_id}" && "${container_id}" != *$'\n'* ]]; then health="$(docker inspect --format '{{if .State.Health}}{{.State.Health.Status}}{{else}}{{.State.Status}}{{end}}' "${container_id}")"; if [[ "${health}" == "healthy" ]]; then printf '%s container=%s\n' "${ready_message}" "${container_id:0:12}"; return 0; fi; if [[ "${health}" == "exited" || "${health}" == "dead" ]]; then printf '%s state=%s\n' "${exited_message}" "${health}" >&2; return 1; fi; fi; sleep 2; done; echo "${timeout_message}" >&2; return 1; }
fi


REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ALLOWLIST_PATH="${REPO_ROOT}/scripts/source-build-images.tsv"
MODE="deploy"
MODE_WAS_SET=0
IMAGE_NAMESPACE_OVERRIDE=""
IMAGE_TAG_OVERRIDE=""
NO_CACHE_REQUESTED=0
MULTI_ARCH=0
WITH_LATEST=0
OVERRIDE_FILE=""
MANIFEST_PATH=""
MANIFEST_REQUESTED=0

usage() {
  echo "사용법: $0 [--check|--build-only|--verify|--list-images] [--namespace NAME] [--tag TAG|--dev] [--no-cache] [--multi-arch [--with-latest]] [--manifest PATH]" >&2
}

set_mode() {
  mtd_deploy_set_mode "$@"
}

while [[ "$#" -gt 0 ]]; do
  case "$1" in
    --check) set_mode check; shift ;;
    --build-only) set_mode build; shift ;;
    --verify) set_mode verify; shift ;;
    --manifest)
      [[ "$#" -ge 2 && "${MANIFEST_REQUESTED}" == "0" ]] || { usage; exit 2; }
      MANIFEST_REQUESTED=1
      MANIFEST_PATH="$2"
      shift 2
      ;;
    --list-images) set_mode list; shift ;;
    --namespace)
      [[ "$#" -ge 2 ]] || { usage; exit 2; }
      IMAGE_NAMESPACE_OVERRIDE="$2"
      shift 2
      ;;
    --tag)
      [[ "$#" -ge 2 ]] || { usage; exit 2; }
      [[ -z "${IMAGE_TAG_OVERRIDE}" ]] || { echo "이미지 태그를 중복 지정했습니다" >&2; exit 2; }
      IMAGE_TAG_OVERRIDE="$2"
      shift 2
      ;;
    --dev)
      [[ -z "${IMAGE_TAG_OVERRIDE}" ]] || { echo "--dev와 --tag를 함께 쓸 수 없습니다" >&2; exit 2; }
      IMAGE_TAG_OVERRIDE="dev"
      shift
      ;;
    --no-cache) NO_CACHE_REQUESTED=1; shift ;;
    --multi-arch) MULTI_ARCH=1; shift ;;
    --with-latest) WITH_LATEST=1; shift ;;
    *) usage; exit 2 ;;
  esac
done

if [[ "${MANIFEST_REQUESTED}" == "1" ]]; then
  if [[ "${MODE}" != "verify" || ! -f "${MANIFEST_PATH}" ]]; then
    echo "--manifest는 --verify의 정규 파일만 허용합니다" >&2
    exit 2
  fi
  # Resolve relative to the invocation directory before changing to REPO_ROOT.
  [[ "${MANIFEST_PATH}" == /* ]] || MANIFEST_PATH="${PWD}/${MANIFEST_PATH}"
fi

if [[ -n "${IMAGE_NAMESPACE_OVERRIDE}" ]]; then
  mtd_validate_image_namespace "${IMAGE_NAMESPACE_OVERRIDE}" || exit 2
fi
if [[ -n "${IMAGE_TAG_OVERRIDE}" ]]; then
  mtd_validate_image_tag "${IMAGE_TAG_OVERRIDE}" || exit 2
fi
if [[ "${NO_CACHE_REQUESTED}" == "1" && "${MODE}" != "build" && "${MODE}" != "deploy" ]]; then
  echo "--no-cache는 build/deploy 모드에서만 쓸 수 있습니다" >&2
  exit 2
fi

if [[ "${MULTI_ARCH}" == "1" && "${MODE}" != "build" ]]; then
  echo "--multi-arch는 --build-only 모드에서만 쓸 수 있습니다" >&2
  exit 2
fi
mtd_validate_bake_with_latest "${WITH_LATEST}" "${MULTI_ARCH}" "${IMAGE_TAG_OVERRIDE}" || exit 2
mtd_reject_legacy_image_envs || exit 2

for command_name in git docker jq; do
  if ! command -v "${command_name}" >/dev/null 2>&1; then
    echo "필수 명령을 찾을 수 없습니다: ${command_name}" >&2
    exit 2
  fi
done
if [[ ! -f "${ALLOWLIST_PATH}" ]]; then
  echo "source-build 허용목록을 찾을 수 없습니다: ${ALLOWLIST_PATH}" >&2
  exit 2
fi

cleanup() {
  mtd_deploy_cleanup_override_file
}
trap cleanup EXIT

cd "${REPO_ROOT}"
# 호출 환경의 저장소 지정 변수는 cwd/-C 를 무시한다 — 아래 git 판정이 이 저장소만 보게 한다.
mtd_sanitize_git_env
EXPECTED_REVISION="$(git rev-parse --verify HEAD)"
git cat-file -e "${EXPECTED_REVISION}^{commit}"
if [[ -n "${IMAGE_REVISION:-}" && "${IMAGE_REVISION}" != "${EXPECTED_REVISION}" ]]; then
  echo "외부 IMAGE_REVISION이 actual HEAD와 다릅니다: ${IMAGE_REVISION} != ${EXPECTED_REVISION}" >&2
  exit 2
fi
export IMAGE_REVISION="${EXPECTED_REVISION}"

declare -a SOURCE_SERVICES=()
declare -a BUILD_SERVICES=()
declare -A EXPECTED_ROLES=()
declare -A IMAGE_OWNERS=()
while IFS=$'\t' read -r service image_owner role; do
  if [[ -z "${service}" || -z "${image_owner}" || -z "${role}" ]]; then
    echo "잘못된 source-build 허용목록 행입니다" >&2
    exit 2
  fi
  if [[ -n "${EXPECTED_ROLES[${service}]:-}" ]]; then
    echo "source-build 허용목록에 중복 서비스가 있습니다: ${service}" >&2
    exit 2
  fi
  case "${role}" in
    build) BUILD_SERVICES+=("${service}") ;;
    shared) ;;
    *) echo "지원하지 않는 source-build 역할입니다: ${service}=${role}" >&2; exit 2 ;;
  esac
  SOURCE_SERVICES+=("${service}")
  EXPECTED_ROLES["${service}"]="${role}"
  IMAGE_OWNERS["${service}"]="${image_owner}"
done < "${ALLOWLIST_PATH}"

if [[ "${#SOURCE_SERVICES[@]}" -ne 7 || "${#BUILD_SERVICES[@]}" -ne 7 ]]; then
  echo "source-build 허용목록 수가 계약과 다릅니다: services=${#SOURCE_SERVICES[@]} build=${#BUILD_SERVICES[@]}" >&2
  exit 2
fi
for service in "${SOURCE_SERVICES[@]}"; do
  owner="${IMAGE_OWNERS[${service}]}"
  if [[ -z "${EXPECTED_ROLES[${owner}]:-}" || "${EXPECTED_ROLES[${owner}]}" != "build" ]]; then
    echo "source image 정본 key가 build 소유자를 가리키지 않습니다: ${service}=${owner}" >&2
    exit 2
  fi
done

declare -A MANIFEST_REVISIONS=()
declare -A MANIFEST_IMAGE_IDS=()
if [[ "${MANIFEST_REQUESTED}" == "1" ]]; then
  if ! manifest_rows="$(jq -ers '
    $ARGS.positional as $services
    | select(length == 1) | .[0]
    | select(.schema_version == 1 and (.services | type == "object"))
    | select((.services | keys) == ($services | sort))
    | .services | to_entries
    | select(all(.[]; .value |
        (.revision | type == "string" and length == 40 and test("^[0-9a-f]{40}$")) and
        (.image_id | type == "string" and length == 71 and test("^sha256:[0-9a-f]{64}$"))))
    | .[] | [.key, .value.revision, .value.image_id] | @tsv
  ' --args -- "${SOURCE_SERVICES[@]}" < "${MANIFEST_PATH}")"; then
    echo "검증 manifest 스키마 또는 서비스 목록이 잘못되었습니다: ${MANIFEST_PATH}" >&2
    exit 2
  fi
  while IFS=$'\t' read -r service revision image_id; do
    if ! git cat-file -e "${revision}^{commit}"; then
      echo "검증 manifest 커밋을 찾을 수 없습니다: ${service}=${revision}" >&2
      exit 2
    fi
    MANIFEST_REVISIONS["${service}"]="${revision}"
    MANIFEST_IMAGE_IDS["${service}"]="${image_id}"
  done <<< "${manifest_rows}"
fi

BASE_COMPOSE_JSON="$(docker compose -p mtd-backtest -f docker-compose.yml --profile '*' config --format json)"
mapfile -t ACTUAL_BUILD_SERVICES < <(
  jq -r '.services | to_entries[] | select(.value.build != null) | .key' <<<"${BASE_COMPOSE_JSON}" | sort
)
mapfile -t EXPECTED_BUILD_SERVICES < <(printf '%s\n' "${SOURCE_SERVICES[@]}" | sort)
if [[ "${ACTUAL_BUILD_SERVICES[*]}" != "${EXPECTED_BUILD_SERVICES[*]}" ]]; then
  echo "Compose source-build 서비스가 명시적 허용목록과 다릅니다" >&2
  printf 'actual: %s\n' "${ACTUAL_BUILD_SERVICES[*]}" >&2
  printf 'expected: %s\n' "${EXPECTED_BUILD_SERVICES[*]}" >&2
  exit 2
fi

for service in "${SOURCE_SERVICES[@]}"; do
  owner="${IMAGE_OWNERS[${service}]}"
  service_image="$(jq -r --arg service "${service}" '.services[$service].image // empty' <<<"${BASE_COMPOSE_JSON}")"
  owner_image="$(jq -r --arg service "${owner}" '.services[$service].image // empty' <<<"${BASE_COMPOSE_JSON}")"
  if [[ -z "${service_image}" || "${service_image}" != "${owner_image}" ]]; then
    echo "Compose image와 정본 key가 다릅니다: ${service}=${owner}" >&2
    exit 2
  fi
done

declare -a COMPOSE_FILES=(-f docker-compose.yml)
if [[ -n "${IMAGE_NAMESPACE_OVERRIDE}" || -n "${IMAGE_TAG_OVERRIDE}" ]]; then
  override_json='{"services":{}}'
  for service in "${SOURCE_SERVICES[@]}"; do
    base_image="$(jq -r --arg service "${service}" '.services[$service].image' <<<"${BASE_COMPOSE_JSON}")"
    repository="${base_image%:*}"
    resolved_tag="${base_image##*:}"
    if [[ -n "${IMAGE_NAMESPACE_OVERRIDE}" ]]; then
      repository="${IMAGE_NAMESPACE_OVERRIDE}/${repository##*/}"
    fi
    if [[ -n "${IMAGE_TAG_OVERRIDE}" ]]; then
      resolved_tag="${IMAGE_TAG_OVERRIDE}"
    fi
    resolved_image="${repository}:${resolved_tag}"
    override_json="$(jq -c --arg service "${service}" --arg image "${resolved_image}" '.services[$service].image = $image' <<<"${override_json}")"
  done
  OVERRIDE_FILE="$(mktemp /tmp/mtd-backtest-compose-images.XXXXXX.json)"
  printf '%s\n' "${override_json}" > "${OVERRIDE_FILE}"
  COMPOSE_FILES+=(-f "${OVERRIDE_FILE}")
fi

compose() {
  docker compose -p mtd-backtest "${COMPOSE_FILES[@]}" "$@"
}

COMPOSE_JSON="$(compose --profile '*' config --format json)"
declare -A RESOLVED_IMAGES=()
declare -A UNIQUE_IMAGES=()
for service in "${SOURCE_SERVICES[@]}"; do
  resolved_image="$(jq -r --arg service "${service}" '.services[$service].image // empty' <<<"${COMPOSE_JSON}")"
  resolved_revision="$(jq -r --arg service "${service}" '.services[$service].build.args.VCS_REF // empty' <<<"${COMPOSE_JSON}")"
  if [[ -z "${resolved_image}" || "${resolved_revision}" != "${EXPECTED_REVISION}" ]]; then
    echo "Compose source-build 매핑 또는 revision이 잘못됐습니다: ${service}" >&2
    exit 2
  fi
  RESOLVED_IMAGES["${service}"]="${resolved_image}"
  UNIQUE_IMAGES["${resolved_image}"]=1
done
if [[ "${#UNIQUE_IMAGES[@]}" -ne 7 ]]; then
  echo "고유 source image 수가 계약과 다릅니다: ${#UNIQUE_IMAGES[@]}" >&2
  exit 2
fi
for service in "${SOURCE_SERVICES[@]}"; do
  owner="${IMAGE_OWNERS[${service}]}"
  if [[ "${RESOLVED_IMAGES[${service}]}" != "${RESOLVED_IMAGES[${owner}]}" ]]; then
    echo "override 뒤 공유 image가 갈라졌습니다: ${service}=${owner}" >&2
    exit 2
  fi
done

# push 직전 빌드 입력 보호: HEAD 불변, 작업 트리 clean, Compose 해석 결과 불변.
require_clean_build_inputs() {
  local head status current_json
  # 이 함수는 `|| exit 2` 문맥에서 호출돼 set -e 가 꺼지므로 검사 명령마다 종료 코드를 직접 확인한다.
  head="$(git rev-parse --verify HEAD)" || { echo "HEAD 확인 실패. 게시하지 않습니다" >&2; return 1; }
  if [[ "${head}" != "${EXPECTED_REVISION}" ]]; then
    echo "빌드 중 HEAD가 바뀌었습니다: ${head} != ${EXPECTED_REVISION}" >&2
    return 1
  fi
  status="$(git status --porcelain)" || { echo "git status 실패. 게시하지 않습니다" >&2; return 1; }
  if [[ -n "${status}" ]]; then
    echo "빌드 입력(작업 트리)이 clean이 아닙니다. 게시하지 않습니다" >&2
    return 1
  fi
  current_json="$(compose --profile '*' config --format json)" || { echo "Compose 해석 실패. 게시하지 않습니다" >&2; return 1; }
  if [[ "${current_json}" != "${COMPOSE_JSON}" ]]; then
    echo "빌드 중 Compose 계약이 바뀌었습니다. 게시하지 않습니다" >&2
    return 1
  fi
}

verify_images() {
  mtd_deploy_verify_images
}

verify_running_containers() {
  mtd_deploy_verify_running_containers
}

# 선언된 bind 마운트가 실제 컨테이너에 같은 모드로 붙어 있는지 확인한다.
# 원인: running/revision 만 보면 중첩 bind 하나가 빠진 컨테이너(예: /app/data 아래 shared)가
# 정상으로 통과한다. docker inspect 의 Mounts 와 컨테이너 /proc/1/mountinfo 를 모두 대조한다.
# 셸·cat 이 없는 이미지(exec 종료 코드 126/127)만 mountinfo 대조를 건너뛴다.
bind_mounts_of() {
  jq -r --arg service "$1" '
    .services[$service].volumes // [] | .[] | select(.type == "bind")
    | [.target, ((.read_only // false) | tostring)] | @tsv' <<<"${COMPOSE_JSON}"
}

service_container() {
  local container_id
  if ! container_id="$(compose ps --all --quiet "$1")" ||
     [[ -z "${container_id}" || "${container_id}" == *$'\n'* ]]; then
    echo "실행 source container를 하나로 확정할 수 없습니다: $1" >&2
    return 1
  fi
  printf '%s' "${container_id}"
}

verify_container_mounts() {
  local service container_id target read_only actual_rw mountinfo status
  for service in "${SOURCE_SERVICES[@]}"; do
    container_id="$(service_container "${service}")" || exit 1
    mountinfo=""
    status=0
    mountinfo="$(docker exec "${container_id}" cat /proc/1/mountinfo 2>/dev/null)" || status=$?
    if [[ "${status}" != "0" && "${status}" != "126" && "${status}" != "127" ]]; then
      echo "컨테이너 mountinfo를 읽을 수 없습니다: ${service}" >&2
      exit 1
    fi
    while IFS=$'\t' read -r target read_only; do
      [[ -n "${target}" ]] || continue
      actual_rw="$(docker inspect --format '{{json .Mounts}}' "${container_id}" | jq -r --arg target "${target}" '
        [.[] | select(.Destination == $target and .Type == "bind")] | if length == 1 then (.[0].RW | tostring) else "missing" end')"
      if [[ "${actual_rw}" == "missing" ]]; then
        echo "컨테이너 bind 마운트 누락: ${service}: ${target}" >&2
        exit 1
      fi
      if [[ ( "${read_only}" == "true" && "${actual_rw}" != "false" ) || ( "${read_only}" != "true" && "${actual_rw}" != "true" ) ]]; then
        echo "컨테이너 bind 마운트 읽기/쓰기 모드 불일치: ${service}: ${target} read_only=${read_only} RW=${actual_rw}" >&2
        exit 1
      fi
      # /var/run 은 /run 으로 풀려 mountinfo 에 다른 경로로 보이므로 소켓은 inspect 대조만 한다.
      if [[ "${status}" == "0" && "${target}" != *.sock ]]; then
        if ! awk -v target="${target}" -v ro="${read_only}" '
          $5 == target { found = 1; n = split($6, o, ","); mode = "rw";
            for (i = 1; i <= n; i++) if (o[i] == "ro") mode = "ro";
            if ((ro == "true") == (mode == "ro")) ok = 1 }
          END { exit !(found && ok) }' <<<"${mountinfo}"; then
          echo "컨테이너 mountinfo와 선언 마운트 불일치: ${service}: ${target}" >&2
          exit 1
        fi
      fi
    done < <(bind_mounts_of "${service}")
  done
}

# 호스트 data root 권한과 무관하게 서비스 프로세스가 보는 컨테이너 안쪽에서 확인한다(읽기 전용 명령만).
# 달력 정본은 shared/market-calendar(원장)와 nxt-archiver/official-calendar.json 이며,
# 두 경로의 상위 마운트가 보이고 서비스 자신의 calendar_reader 가 healthy 여야 한다.
declare -A CALENDAR_HEALTH_URLS=(
  [api-gateway]="http://127.0.0.1:2997/health/ready"
  [core-engine]="http://127.0.0.1:2998/health/ready"
)

verify_calendar_visibility() {
  local service container_id target read_only url calendar_status
  for service in "${SOURCE_SERVICES[@]}"; do
    container_id="$(service_container "${service}")" || exit 1
    while IFS=$'\t' read -r target read_only; do
      [[ -n "${target}" && "${target}" != *.sock ]] || continue
      if ! docker exec "${container_id}" test -d "${target}" >/dev/null 2>&1; then
        echo "컨테이너에서 마운트 경로가 보이지 않습니다: ${service}: ${target}" >&2
        exit 1
      fi
    done < <(bind_mounts_of "${service}")
    url="${CALENDAR_HEALTH_URLS[${service}]:-}"
    [[ -n "${url}" ]] || continue
    if ! calendar_status="$(docker exec "${container_id}" wget -qO- "${url}" | jq -r '.calendar_reader.status // empty')" ||
       [[ "${calendar_status}" != "healthy" ]]; then
      echo "달력 reader가 healthy가 아닙니다: ${service}: status=${calendar_status:-<unavailable>}" >&2
      exit 1
    fi
  done
}

verify_manifest() {
  local service image expected actual container_id
  local revision_format='{{index .Config.Labels "org.opencontainers.image.revision"}}'
  for service in "${SOURCE_SERVICES[@]}"; do
    image="${RESOLVED_IMAGES[${service}]}"
    expected="${MANIFEST_IMAGE_IDS[${service}]} ${MANIFEST_REVISIONS[${service}]}"
    if ! actual="$(docker image inspect --format "{{.Id}} ${revision_format}" "${image}")" ||
       [[ "${actual}" != "${expected}" ]]; then
      echo "manifest 로컬 이미지 검증 실패: ${service} (${image}): ${actual:-<empty>} != ${expected}" >&2
      exit 1
    fi
    if ! container_id="$(compose ps --all --quiet "${service}")" ||
       [[ -z "${container_id}" || "${container_id}" == *$'\n'* ]]; then
      echo "실행 source container를 하나로 확정할 수 없습니다: ${service}" >&2
      exit 1
    fi
    if ! actual="$(docker inspect --format "{{.State.Status}} {{.Image}} ${revision_format}" "${container_id}")" ||
       [[ "${actual}" != "running ${expected}" ]]; then
      echo "manifest 실행 컨테이너 검증 실패: ${service}: ${actual:-<empty>} != running ${expected}" >&2
      exit 1
    fi
  done
  verify_container_mounts
  verify_calendar_visibility
  echo "부분 반영 배포 검증 완료: manifest=${MANIFEST_PATH} services=7 images=7 containers=7"
}

wait_for_coordinator_firewall_ready() {
  mtd_deploy_wait_for_coordinator_ready "${COMPOSE_WAIT_TIMEOUT:-3600}" \
    "LS coordinator firewall identity 확인 완료:" \
    "LS coordinator가 firewall ready 전 종료됐습니다:" \
    "LS coordinator firewall identity ready 대기가 제한 시간을 넘었습니다"
}

case "${MODE}" in
  check)
    echo "source-build 계약 확인 완료: revision=${EXPECTED_REVISION} services=7 images=7"
    ;;
  list)
    printf '%s\n' "${!UNIQUE_IMAGES[@]}" | sort
    ;;
  build)
    if [[ "${MULTI_ARCH}" == "1" ]]; then
      # 다중 아키텍처 이미지는 로컬 docker에 적재할 수 없다. 2단계로 한다:
      # 1) push 없이 bake(빌더 캐시에만),
      # 2) require_clean_build_inputs(HEAD·작업 트리·Compose 재확인) 통과 뒤 같은 입력으로 bake --push(캐시 적중). 검사 전에 공개 태그를 게시하지 않는다.
      # CLI 태그/namespace override 는 임시 .json Compose 파일이 bake 에 병합되지 않으므로
      # (buildx 는 .json 을 Compose 로 보지 않음) 서비스별 --set tags 로 직접 전달한다.
      bake_args=(buildx bake -f docker-compose.yml --set '*.platform=linux/amd64,linux/arm64')
      for service in "${BUILD_SERVICES[@]}"; do
        bake_args+=(--set "${service}.tags=${RESOLVED_IMAGES[${service}]}")
        [[ "${WITH_LATEST}" == "0" ]] || bake_args+=(--set "${service}.tags=${RESOLVED_IMAGES[${service}]%:*}:latest")
      done
      [[ "${NO_CACHE_REQUESTED}" == "0" ]] || bake_args+=(--no-cache)
      docker "${bake_args[@]}" "${BUILD_SERVICES[@]}"
      require_clean_build_inputs || exit 2
      docker "${bake_args[@]}" --push "${BUILD_SERVICES[@]}"
      echo "다중 아키텍처 빌드·게시 완료: revision=${EXPECTED_REVISION} images=7"
      exit 0
    fi
    build_args=(build)
    [[ "${NO_CACHE_REQUESTED}" == "0" ]] || build_args+=(--no-cache)
    compose "${build_args[@]}" "${BUILD_SERVICES[@]}"
    verify_images
    echo "source image 빌드 확인 완료: revision=${EXPECTED_REVISION} images=7"
    ;;
  verify)
    if [[ "${MANIFEST_REQUESTED}" == "1" ]]; then
      verify_manifest
      exit 0
    fi
    verify_images
    verify_running_containers
    verify_container_mounts
    verify_calendar_visibility
    echo "배포 revision 확인 완료: revision=${EXPECTED_REVISION} images=7 containers=7"
    ;;
  deploy)
    build_args=(build)
    [[ "${NO_CACHE_REQUESTED}" == "0" ]] || build_args+=(--no-cache)
    compose "${build_args[@]}" "${BUILD_SERVICES[@]}"
    python3 scripts/materialize-owner-secret-files.py
    # 파일 값 대신 메타데이터 지문을 Compose 설정에 넣는다. 이전 시도가 파일
    # 교체 후 실패했어도 실행 중 컨테이너와 라벨이 다르면 up이 재생성한다.
    API_GATEWAY_SECRET_FILES_FINGERPRINT="$(python3 scripts/secret-files-fingerprint.py data/secrets/api-gateway)"
    LS_COORDINATOR_SECRET_FILES_FINGERPRINT="$(python3 scripts/secret-files-fingerprint.py data/secrets/ls-coordinator/credentials)"
    export API_GATEWAY_SECRET_FILES_FINGERPRINT LS_COORDINATOR_SECRET_FILES_FINGERPRINT
    # core 자동 승격이 재시작된 coordinator의 구 firewall identity를 보지
    # 않도록 coordinator를 먼저 교체한다. core도 먼저 시작하여 host refresh가
    # 필요로 하는 source identity를 콜드 기동에서도 제공한다.
    compose up -d --no-deps ls-coordinator core-engine
    # .env 도 포함한 실제 Compose 값으로 판정한다(셸 환경만 보면 누락된다).
    firewall_state_required="$(jq -r '.services["ls-coordinator"].environment.LS_EGRESS_FIREWALL_STATE_REQUIRED' <<<"${BASE_COMPOSE_JSON}")"
    if [[ "${firewall_state_required,,}" == "true" ]]; then
      wait_for_coordinator_firewall_ready
    fi
    # gateway 재생성은 Compose의 coordinator/core/lean healthy 의존을 따른다.
    compose up -d --wait --wait-timeout "${COMPOSE_WAIT_TIMEOUT:-3600}"
    verify_images
    verify_running_containers
    verify_container_mounts
    verify_calendar_visibility
    echo "Compose 배포 완료: revision=${EXPECTED_REVISION} images=7 containers=7"
    ;;
esac
