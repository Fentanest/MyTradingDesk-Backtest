"use client";

import { useId } from "react";
import { ModalDialog } from "./ModalDialog";

export function ModeSwitchDialog({
  open,
  fromMode,
  toMode,
  allCount,
  listCount,
  busy,
  onConfirm,
  onPickSymbols,
  onEditList,
  onCancel,
  selectedCount,
}: {
  open: boolean;
  fromMode: "all" | "list";
  toMode: "all" | "list";
  allCount: number | null;
  listCount: number;
  busy: boolean;
  onConfirm: () => void;
  onPickSymbols: () => void;
  onEditList?: () => void;
  onCancel: () => void;
  selectedCount?: number;
}) {
  const titleId = useId();
  const switchingToList = fromMode === "all" && toMode === "list";
  const switchingToAll = fromMode === "list" && toMode === "all";
  const preselected = selectedCount ?? 0;
  const handleCancel = () => {
    if (!busy) onCancel();
  };
  return (
    <ModalDialog open={open && switchingToList || open && switchingToAll} onClose={handleCancel} dismissible={!busy} labelledBy={titleId}>
      {switchingToList && listCount === 0 ? (
        <>
          <h2 id={titleId} className="mr-modal-title">먼저 받을 종목을 골라 주세요.</h2>
          <p className="mr-modal-note">
            지금은 고른 종목이 없어요. 검색 결과에서 받을 종목을 [담기]로 모은 뒤 고른 종목만 받기로 바꿀 수 있어요.
          </p>
          {preselected > 0 ? (
            <p className="mr-modal-note">
              표에서 선택해 둔 {preselected.toLocaleString("ko-KR")}종목이 있어요. [종목 고르기]를 누르면 그 종목으로 바로 시작합니다.
            </p>
          ) : null}
          <div className="mr-modal-actions">
            <button type="button" className="ds-btn ds-btn--primary ds-btn--sm" disabled={busy} onClick={onPickSymbols}>
              종목 고르기
            </button>
            <button type="button" className="ds-btn ds-btn--ghost ds-btn--sm" disabled={busy} onClick={onCancel}>
              취소
            </button>
          </div>
        </>
      ) : switchingToList ? (
        <>
          <h2 id={titleId} className="mr-modal-title">고른 {listCount.toLocaleString("ko-KR")}종목만 받을까요?</h2>
          <p className="mr-modal-note">
            {allCount !== null ? `${allCount.toLocaleString("ko-KR")} → ` : ""}{listCount.toLocaleString("ko-KR")}종목. 빠지는 종목은 새 봉 수집이 멈추고, 이미 저장된 봉은 그대로 백테스트에 쓸 수 있어요.
          </p>
          <div className="mr-modal-actions">
            <button type="button" className="ds-btn ds-btn--primary ds-btn--sm" disabled={busy} onClick={onConfirm}>
              {listCount.toLocaleString("ko-KR")}종목만 받기
            </button>
            <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={onEditList ?? onPickSymbols}>
              목록 수정 후 전환
            </button>
            <button type="button" className="ds-btn ds-btn--ghost ds-btn--sm" disabled={busy} onClick={onCancel}>
              취소
            </button>
          </div>
        </>
      ) : switchingToAll ? (
        <>
          <h2 id={titleId} className="mr-modal-title">상장된 전 종목을 받을까요?</h2>
          <p className="mr-modal-note">
            고른 {listCount.toLocaleString("ko-KR")}종목 목록은 보관되어 언제든 돌아올 수 있어요.
          </p>
          <div className="mr-modal-actions">
            <button type="button" className="ds-btn ds-btn--primary ds-btn--sm" disabled={busy} onClick={onConfirm}>
              전 종목 자동으로 받기
            </button>
            <button type="button" className="ds-btn ds-btn--ghost ds-btn--sm" disabled={busy} onClick={onCancel}>
              취소
            </button>
          </div>
        </>
      ) : null}
    </ModalDialog>
  );
}
