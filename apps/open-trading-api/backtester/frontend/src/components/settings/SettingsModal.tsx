"use client";
import { useState, useEffect } from "react";
import Link from "next/link";
import { X, RefreshCw, Database, Shield, Clock } from "@/generated/frontend-shared/ui/icons";
import { useAuth } from "@/hooks";
import { getMasterStatus } from "@/lib/api/symbols";
import type { MasterStatus } from "@/types/symbols";
import type { AuthMode } from "@/types/auth";

interface SettingsModalProps {
  isOpen: boolean;
  onClose: () => void;
}

function formatCount(value: unknown): string {
  const n = typeof value === "number" ? value : Number(value);
  return Number.isFinite(n) ? n.toLocaleString() : "0";
}

function formatTimestamp(value: unknown): string {
  if (typeof value !== "string" || !value.trim()) return "";
  const normalized = value.includes("T") ? value : value.replace(" ", "T");
  const date = new Date(normalized);
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString();
}

export function SettingsModal({ isOpen, onClose }: SettingsModalProps) {
  const { status, isLoading, error, login } = useAuth();
  const [masterStatus, setMasterStatus] = useState<MasterStatus | null>(null);
  const [cooldownTimer, setCooldownTimer] = useState(0);

  useEffect(() => {
    if (isOpen) {
      fetchMasterStatus();
    }
  }, [isOpen]);

  // 서버에서 받은 쿨다운 값으로 초기화
  useEffect(() => {
    if (status.cooldown_remaining && status.cooldown_remaining > 0) {
      setCooldownTimer(status.cooldown_remaining);
    }
  }, [status.cooldown_remaining]);

  // 1초마다 감소
  useEffect(() => {
    if (cooldownTimer > 0) {
      const interval = setInterval(() => {
        setCooldownTimer((prev) => Math.max(0, prev - 1));
      }, 1000);
      return () => clearInterval(interval);
    }
  }, [cooldownTimer]);

  const fetchMasterStatus = async () => {
    try {
      setMasterStatus(await getMasterStatus());
    } catch {
      // 상태 조회 실패 시 무시
    }
  };

  const handleLogin = async (mode: AuthMode) => {
    await login(mode);
  };

  // 모드 전환은 없앴다 — 갈아탈 모드가 존재하지 않는다.

  if (!isOpen) return null;

  return (
    <div
      className="ds-backtest-modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="backtest-settings-title"
    >
      <div className="ds-backtest-modal-backdrop" onClick={onClose} />
      <div className="ds-card ds-card--raised ds-backtest-modal-panel">
        {/* Header */}
        <div className="ds-card-head">
          <div>
            <div className="ds-eyebrow">BACKTESTER SETTINGS</div>
            <h2 id="backtest-settings-title" className="ds-prose-title">
              설정
            </h2>
          </div>
          <button
            onClick={onClose}
            className="ds-icon-btn"
            aria-label="설정 닫기"
          >
            <X className="ds-icon ds-icon--md" />
          </button>
        </div>

        {/* Content */}
        <div className="ds-card-body ds-stack ds-backtest-modal-body">
          {/* 인증 및 모드 섹션 */}
          <section className="ds-stack">
            <div className="ds-row ds-prose-sm">
              <Shield className="ds-icon ds-icon--sm" />
              인증 및 모드
            </div>
            <div className="ds-card ds-card--sunken ds-stack">
              {/* 인증 상태 */}
              <div className="ds-backtest-metric-row">
                <span className="ds-data-lg">인증 상태</span>
                <span
                  className={`ds-badge ${status.authenticated ? "ds-backtest-status-success" : "ds-badge--muted"}`}
                >
                  {status.authenticated ? "인증됨" : "미인증"}
                </span>
              </div>

              {/* 현재 모드 */}
              {status.authenticated && (
                <div className="ds-backtest-metric-row">
                  <span className="ds-data-lg">현재 모드</span>
                  <span className="ds-badge ds-backtest-status-success">
                    실전투자
                  </span>
                </div>
              )}

              {/* 쿨다운 바 */}
              {cooldownTimer > 0 && (
                <div className="ds-backtest-alert ds-backtest-alert--warning">
                  <Clock className="ds-icon ds-icon--sm" />
                  <span className="ds-data-lg">
                    쿨다운: {cooldownTimer}초 남음
                  </span>
                  <div className="ds-backtest-progress ds-backtest-grow">
                    <div style={{ width: `${(cooldownTimer / 60) * 100}%` }} />
                  </div>
                </div>
              )}

              {/* 로그인 — 실전 하나뿐이다.
                  이 프로젝트는 KIS 모의투자를 쓰지 않는다. 모의는 시세
                  커버리지와 체결 규칙이 실전과 달라서, 모의로 검증한 결과가
                  실전에서 그대로 성립하지 않는다. 그래서 선택지 자체를 없앴다. */}
              {!status.authenticated && (
                <button
                  onClick={() => handleLogin("prod")}
                  disabled={isLoading}
                  className="ds-btn ds-btn--primary"
                >
                  {isLoading ? (
                    <RefreshCw className="ds-icon ds-icon--sm ds-backtest-spin" />
                  ) : (
                    <>
                      <span className="ds-dot ds-dot--live" />
                      실전투자 인증
                    </>
                  )}
                </button>
              )}

              {error && (
                <div className="ds-backtest-alert ds-backtest-alert--danger ds-data-md">
                  {error}
                </div>
              )}
            </div>
          </section>

          {/* 종목 마스터파일 섹션 */}
          <section className="ds-stack">
            <div className="ds-row ds-prose-sm">
              <Database className="ds-icon ds-icon--sm" />
              종목 마스터파일
            </div>
            <div className="ds-card ds-card--sunken ds-stack">
              {masterStatus ? (
                <>
                  <div className="ds-grid-2">
                    <div className="ds-backtest-metric-row">
                      <span className="ds-data-lg">코스피</span>
                      <span className="ds-data-lg ds-num">
                        {formatCount(masterStatus.kospi_count)}개
                      </span>
                    </div>
                    <div className="ds-backtest-metric-row">
                      <span className="ds-data-lg">코스닥</span>
                      <span className="ds-data-lg ds-num">
                        {formatCount(masterStatus.kosdaq_count)}개
                      </span>
                    </div>
                  </div>
                  <div className="ds-backtest-metric-row">
                    <span className="ds-data-lg">총 종목 수</span>
                    <strong className="ds-data-lg ds-num">
                      {formatCount(masterStatus.total_count)}개
                    </strong>
                  </div>
                  {masterStatus.kospi_updated && (
                    <div className="ds-caption">
                      마지막 업데이트:{" "}
                      {formatTimestamp(masterStatus.kospi_updated)}
                    </div>
                  )}
                  {masterStatus.needs_update && (
                    <div className="ds-backtest-warning-text ds-data-md">
                      업데이트가 필요합니다
                    </div>
                  )}
                </>
              ) : (
                <div className="ds-caption">로딩 중...</div>
              )}
              <Link href="/markets/candle-store" onClick={onClose} className="ds-btn ds-btn--secondary">
                캔들 관리에서 종목 목록 갱신
              </Link>
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}

export default SettingsModal;
