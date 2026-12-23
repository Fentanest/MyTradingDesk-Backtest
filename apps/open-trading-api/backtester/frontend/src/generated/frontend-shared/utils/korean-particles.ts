/**
 * 한국어 조사(이/가, 을/를) 자동 선택 — 빌더·백테스터·WTS 공용 정본.
 *
 * 끝부분 공백·괄호는 제외한 마지막 유효 문자 기준으로 받침 유무를 판정한다.
 */

const TRAILING_PUNCTUATION = /[\s()[\]{}]+$/;

/** 한국어 받침 여부. 끝부분 공백·괄호는 제외한 마지막 유효 문자 기준. */
export function hasBatchim(text: string): boolean {
  const trimmed = text.replace(TRAILING_PUNCTUATION, "");
  if (!trimmed) return false;
  const code = trimmed.charCodeAt(trimmed.length - 1);
  if (code >= 0xac00 && code <= 0xd7a3) return (code - 0xac00) % 28 !== 0;
  if (code >= 0x30 && code <= 0x39) return "013678".includes(String.fromCharCode(code));
  const lower = String.fromCharCode(code).toLowerCase();
  if (lower >= "a" && lower <= "z") return "lmnr".includes(lower);
  return false;
}

export function attachSubjectParticle(text: string): string {
  return `${text}${hasBatchim(text) ? "이" : "가"}`;
}

export function attachObjectParticle(text: string): string {
  return `${text}${hasBatchim(text) ? "을" : "를"}`;
}
