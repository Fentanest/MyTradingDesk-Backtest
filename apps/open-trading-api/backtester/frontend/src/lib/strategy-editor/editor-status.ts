/** 전략 편집기 dirty·상태 표시 순수 규칙. 초기 기본 전략과 읽기 전용 프리셋 열람은 dirty 가 아니다. */
export function strategyEditorDirty(yaml: string, savedSource: string, draft: string | null): boolean {
  return yaml !== savedSource || draft !== null;
}

export function strategyEditorStatusText(artifact: { readonly?: boolean } | null, dirty: boolean): string {
  if (artifact?.readonly) {
    return dirty ? "프리셋 · 수정 중 · 새 저장 이름으로 저장하세요" : "프리셋 · 새 저장 이름으로 저장하세요";
  }
  if (!dirty) return artifact ? "저장됨" : "새 전략";
  return "저장하지 않은 전략 · 수정 중";
}
