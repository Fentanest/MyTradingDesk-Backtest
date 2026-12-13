"use client";
import { useEffect, useMemo, useState } from "react";
import { ApiError } from "@/lib/api/client";
import type { StrategyYamlArtifact } from "@/lib/api/strategies";
import { computeLineDiff, getStrategyVersion, listStrategyVersions, restoreStrategyVersion, type StrategyVersionDetail, type StrategyVersionMeta } from "@/lib/api/strategy-history";

interface Props {
  strategyId: string;
  currentYaml: string;
  /** 현재 저장본의 SHA-256 (복원 CAS 값). */
  expectedSha256: string;
  disabled?: boolean;
  onRestored: (artifact: StrategyYamlArtifact) => void;
}

export function StrategyHistoryPanel({ strategyId, currentYaml, expectedSha256, disabled, onRestored }: Props) {
  const [versions, setVersions] = useState<StrategyVersionMeta[]>([]);
  const [selected, setSelected] = useState<StrategyVersionDetail | null>(null);
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let live = true;
    setSelected(null); setMessage("");
    listStrategyVersions(strategyId).then(items => { if (live) setVersions(items); }).catch(() => { if (live) setMessage("버전 이력을 불러오지 못했습니다."); });
    return () => { live = false; };
  }, [strategyId, expectedSha256]);

  const diff = useMemo(() => selected ? computeLineDiff(selected.yaml, currentYaml) : [], [selected, currentYaml]);

  async function pick(versionId: string) {
    setMessage("");
    try { setSelected(await getStrategyVersion(strategyId, versionId)); } catch { setMessage("버전을 불러오지 못했습니다."); }
  }
  async function restore() {
    if (!selected) return;
    setBusy(true); setMessage("");
    try {
      const artifact = await restoreStrategyVersion(strategyId, selected.version_id, expectedSha256);
      setSelected(null); onRestored(artifact);
    } catch (e) {
      setMessage(e instanceof ApiError && e.statusCode === 409 ? "다른 곳에서 전략이 바뀌었습니다. 전략을 다시 불러온 뒤 복원해 주세요." : "복원하지 못했습니다. 다시 시도해 주세요.");
    } finally { setBusy(false); }
  }

  return <div className="se-stack">
    {message && <p role="alert">{message}</p>}
    {!versions.length && !message && <p>저장된 이전 버전이 없습니다.</p>}
    <ul>{versions.map(v => <li key={v.version_id}><button type="button" disabled={disabled || busy} aria-pressed={selected?.version_id === v.version_id} onClick={() => void pick(v.version_id)}>{v.saved_at} · {v.sha256.slice(0, 12)} · {v.size_bytes}B</button></li>)}</ul>
    {selected && <>
      <pre aria-label="현재 편집 내용과 비교">{diff.map((line, i) => <div key={i} style={{ background: line.kind === "add" ? "#e6ffed" : line.kind === "del" ? "#ffeef0" : undefined }}>{line.kind === "add" ? "+ " : line.kind === "del" ? "- " : "  "}{line.text}</div>)}</pre>
      <p>「-」는 선택한 버전에만, 「+」는 현재 편집 내용에만 있는 줄입니다.</p>
      <button type="button" disabled={disabled || busy} onClick={() => void restore()}>이 버전으로 복원</button>
    </>}
  </div>;
}
