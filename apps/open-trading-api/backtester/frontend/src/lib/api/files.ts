/**
 * 파일 Import/Export API
 */

import { apiGet, apiGetBlob, apiPostForm } from "./client";
import type {
  TemplateListResponse,
  TemplateDetailResponse,
  ImportResult,
  ValidationResult,
} from "@/types";

/**
 * 템플릿 목록 조회
 */
export async function listTemplates(): Promise<TemplateListResponse> {
  return apiGet("/api/files/templates");
}

/**
 * 템플릿 상세 조회 (YAML 포함)
 */
export async function getTemplate(id: string): Promise<TemplateDetailResponse> {
  return apiGet(`/api/files/templates/${encodeURIComponent(id)}`);
}

/**
 * 템플릿 다운로드
 */
export async function downloadTemplate(id: string): Promise<Blob> {
  return apiGetBlob(`/api/files/templates/${encodeURIComponent(id)}/download`);
}

/**
 * 전략 Import (YAML 파일 업로드)
 */
export async function importStrategy(file: File, replacement?: { expectedSha256: string }): Promise<ImportResult> {
  const formData = new FormData();
  formData.append("file", file);
  if (replacement) {
    formData.append("replace_existing", "true");
    formData.append("expected_sha256", replacement.expectedSha256);
  }
  return apiPostForm("/api/files/import", formData);
}

/**
 * 전략 Export (YAML, Python, ZIP 파일 다운로드)
 */
export async function exportStrategy(
  strategyId: string,
  format: "yaml" | "python" | "zip" = "yaml"
): Promise<Blob> {
  return apiGetBlob(`/api/files/export/${encodeURIComponent(strategyId)}?format=${format}`);
}

/**
 * 전략 파일 검증
 */
export async function validateFile(file: File): Promise<ValidationResult> {
  const formData = new FormData();
  formData.append("file", file);
  return apiPostForm("/api/files/validate", formData);
}

/**
 * 파일 다운로드 헬퍼
 */
export function downloadBlob(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}

export async function checkStrategyFile(
  yaml: string,
  mode: "document" | "execution",
  target: "rust" | "lean",
  contextJSON: string,
): Promise<import("@/types/file").StrategyCheckResult> {
  const form = new FormData();
  form.append("file", new Blob([yaml], { type: "application/yaml" }), "strategy.kis.yaml");
  form.append("validation_mode", mode);
  form.append("target", target);
  form.append("context", contextJSON);
  const response = await apiPostForm<{ data: import("@/types/file").StrategyCheckResult }>("/api/files/validate", form);
  return response.data;
}

/** One editor's current check; invalidate immediately whenever any input changes. */
export function createStrategyValidationSession(request = checkStrategyFile) {
  let sequence = 0;
  const hash = async (value: string) => Array.from(new Uint8Array(
    await crypto.subtle.digest("SHA-256", new TextEncoder().encode(value)),
  ), byte => byte.toString(16).padStart(2, "0")).join("");
  return {
    invalidate() { sequence += 1; },
    async check(yaml: string, mode: "document" | "execution", target: "rust" | "lean", context: import("@/types/file").StrategyCheckContext = {}) {
      const current = ++sequence;
      const contextJSON = JSON.stringify(context);
      const [sourceHash, contextHash] = await Promise.all([hash(yaml), hash(contextJSON)]);
      if (current !== sequence) return null;
      try {
        const result = await request(yaml, mode, target, contextJSON);
        if (current !== sequence || result.source_hash !== sourceHash || result.context_hash !== contextHash) return null;
        return result;
      } catch {
        if (current !== sequence) return null;
        return { source_hash: sourceHash, context_hash: contextHash, document: null,
          execution: { target, status: "unavailable" as const,
            first_error: { code: "CHECK_UNAVAILABLE", path: "", message: "검사에 연결하지 못했습니다. 잠시 후 다시 시도해 주세요." } } };
      }
    },
  };
}
