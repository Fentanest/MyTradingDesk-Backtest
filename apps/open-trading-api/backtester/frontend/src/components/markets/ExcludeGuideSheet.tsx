"use client";

import { useId } from "react";
import { ModalDialog } from "./ModalDialog";

export function ExcludeGuideSheet({
  open,
  label,
  code,
  busy = false,
  onClose,
  onDisableMinute,
  onChooseList,
  onOpenStorage,
}: {
  open: boolean;
  label?: string;
  code?: string;
  busy?: boolean;
  onClose: () => void;
  onDisableMinute: () => void;
  onChooseList: () => void;
  onOpenStorage: () => void;
}) {
  const titleId = useId();
  const name = label ?? code ?? "이 종목";
  const handleClose = () => {
    if (!busy) onClose();
  };
  return (
    <ModalDialog open={open} onClose={handleClose} dismissible={!busy} labelledBy={titleId}>
      <h2 id={titleId} className="mr-modal-title">&lsquo;{name}&rsquo;를 받지 않으려면</h2>
      <p className="mr-modal-note">
        지금은 &lsquo;전 종목 자동&rsquo;이라 종목을 하나씩 뺄 수 없어요. 원하는 쪽을 고르세요.
      </p>
      <div className="mr-stack">
        <section className="mr-option-card">
          <h3>① 분봉만 끄기</h3>
          <p>일봉은 계속 받고 분봉만 멈춥니다. 수집 시간이 가장 많이 줄어듭니다.</p>
          <div className="mr-inline-controls">
            <button type="button" className="ds-btn ds-btn--primary ds-btn--sm" disabled={busy} onClick={onDisableMinute}>
              분봉 끄기
            </button>
          </div>
        </section>
        <section className="mr-option-card">
          <h3>② 고른 종목만 받기로 바꾸기</h3>
          <p>받을 종목을 직접 정합니다. 지금 받는 종목 중 고르지 않은 종목은 수집이 멈춥니다.</p>
          <div className="mr-inline-controls">
            <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={onChooseList}>
              종목 고르러 가기
            </button>
          </div>
        </section>
        <section className="mr-option-card">
          <h3>③ 저장된 봉만 지우기</h3>
          <p>저장된 봉만 지웁니다. 디스크 공간을 비웁니다.</p>
          <div className="mr-inline-controls">
            <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={onOpenStorage}>
              저장 데이터 삭제…
            </button>
          </div>
        </section>
      </div>
      <div className="mr-modal-actions">
        <button type="button" className="ds-btn ds-btn--ghost ds-btn--sm" disabled={busy} onClick={onClose}>
          닫기
        </button>
      </div>
    </ModalDialog>
  );
}
