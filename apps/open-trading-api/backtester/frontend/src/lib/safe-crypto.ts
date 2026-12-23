/**
 * Browser-safe UUID v4 and SHA-256 utilities.
 *
 * 구현은 WTS·백테스터 공용 정본 `generated/frontend-shared/utils/safe-crypto`에
 * 있으며, 기존 호출부 경로를 유지하기 위해 여기서 re-export 한다.
 */
export {
  safeRandomUUID,
  sha256PureBytes,
  sha256Bytes,
  sha256Hex,
} from "@/generated/frontend-shared/utils/safe-crypto";
