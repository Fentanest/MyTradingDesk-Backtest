/** 표시 전용 포맷 도구. 저장 데이터·용량·한국어 조사를 사람이 읽는 형태로만 바꾼다. */

import { attachObjectParticle, hasBatchim } from "@/generated/frontend-shared/utils/korean-particles";

export function formatStorageSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0MB";
  const mb = bytes / (1024 * 1024);
  if (mb >= 1024) return `${(mb / 1024).toFixed(1)}GB`;
  if (mb >= 100) return `${Math.round(mb)}MB`;
  if (mb >= 1) return `${mb.toFixed(1)}MB`;
  return `${Math.max(0.1, mb).toFixed(1)}MB`;
}

/** 받침 유무에 따라 목적격 조사를 붙인다. 예: 삼성전자를 / 005930을 */
export function withObjectParticle(label: string, consonant = "을", vowel = "를"): string {
  const trimmed = label.trim();
  if (!trimmed) return label;
  if (consonant === "을" && vowel === "를") return attachObjectParticle(trimmed);
  return `${trimmed}${hasBatchim(trimmed) ? consonant : vowel}`;
}

export function parseCodeList(value: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of value.split(/[\s,]+/)) {
    const code = raw.trim();
    if (!code) continue;
    const key = code.toUpperCase();
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(key);
  }
  return out;
}

export function formatYears(from: string, to: string): string {
  const a = from.slice(0, 4);
  const b = to.slice(0, 4);
  if (!/^\d{4}$/.test(a) || !/^\d{4}$/.test(b)) return from === to ? from : `${from}~${to}`;
  return a === b ? a : `${a}~${b}`;
}
