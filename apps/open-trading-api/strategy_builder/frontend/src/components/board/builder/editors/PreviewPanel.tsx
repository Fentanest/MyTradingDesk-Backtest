"use client";

import { useCallback, useState } from "react";
import {
  Check,
  ChevronDown,
  ChevronUp,
  Copy,
  Download,
  Eye,
  FileText,
  Pencil,
} from "@/generated/frontend-shared/ui/icons";
import { cn } from "@/lib/utils";

interface PreviewPanelProps {
  yamlContent: string;
  onExport?: () => void;
  editable?: boolean;
  onYamlApply?: (yaml: string) => string | null;
  collapsible?: boolean;
  defaultCollapsed?: boolean;
}

function highlightYaml(content: string): React.ReactNode[] {
  return content.split("\n").map((line, index) => {
    if (line.trimStart().startsWith("#")) {
      return (
        <span key={index} className="text-slate-500 italic">
          {line}
          {"\n"}
        </span>
      );
    }

    const keyMatch = line.match(/^(\s*)([\w$-]+)(\s*:\s*)(.*)/);
    if (keyMatch) {
      const [, indent, key, colon, value] = keyMatch;
      return (
        <span key={index}>
          {indent}
          <span className="text-cyan-400">{key}</span>
          <span className="text-slate-400">{colon}</span>
          {highlightYamlValue(value)}
          {"\n"}
        </span>
      );
    }

    const listMatch = line.match(/^(\s*)(- )(.*)/);
    if (listMatch) {
      const [, indent, dash, value] = listMatch;
      return (
        <span key={index}>
          {indent}
          <span className="text-slate-400">{dash}</span>
          {highlightYamlValue(value)}
          {"\n"}
        </span>
      );
    }

    return (
      <span key={index}>
        {line}
        {"\n"}
      </span>
    );
  });
}

function highlightYamlValue(value: string): React.ReactNode {
  if (!value) return null;

  if (/^["'].*["']$/.test(value)) {
    return <span className="text-green-400">{value}</span>;
  }
  if (/^-?\d+(\.\d+)?$/.test(value.trim())) {
    return <span className="text-amber-400">{value}</span>;
  }
  if (/^(true|false|null)$/i.test(value.trim())) {
    return <span className="text-purple-400">{value}</span>;
  }
  if (/^\$[\w.-]+$/.test(value.trim())) {
    return <span className="text-orange-400 font-medium">{value}</span>;
  }

  return <span className="text-slate-200">{value}</span>;
}

export function PreviewPanel({
  yamlContent,
  onExport,
  editable = false,
  onYamlApply,
  collapsible = false,
  defaultCollapsed = false,
}: PreviewPanelProps) {
  const [copied, setCopied] = useState(false);
  const [isEditMode, setIsEditMode] = useState(false);
  const [editedYaml, setEditedYaml] = useState(yamlContent);
  const [isCollapsed, setIsCollapsed] = useState(defaultCollapsed);
  const [editError, setEditError] = useState<string | null>(null);

  const handleCopy = useCallback(() => {
    const contentToCopy = isEditMode ? editedYaml : yamlContent;
    if (!contentToCopy) return;
    navigator.clipboard.writeText(contentToCopy);
    setCopied(true);
    setTimeout(() => setCopied(false), 2000);
  }, [editedYaml, isEditMode, yamlContent]);

  const handleEditToggle = useCallback(() => {
    if (!editable) return;

    if (!isEditMode) {
      setEditedYaml(yamlContent);
      setEditError(null);
      setIsEditMode(true);
      return;
    }

    const error = onYamlApply?.(editedYaml) ?? null;
    if (error) {
      setEditError(error);
      return;
    }

    setEditError(null);
    setIsEditMode(false);
    setEditedYaml(yamlContent);
  }, [editable, editedYaml, isEditMode, onYamlApply, yamlContent]);

  const displayContent = isEditMode ? editedYaml : yamlContent;

  return (
    <div className="ds-builder-editor h-full flex flex-col">
      <div className="mb-3 flex items-center justify-between">
        <div className="flex items-center gap-2">
          {collapsible ? (
            <button
              onClick={() => setIsCollapsed((prev) => !prev)}
              className="rounded-md p-1.5 text-slate-500 transition-colors hover:bg-slate-100 dark:hover:bg-slate-800"
              aria-label={isCollapsed ? "YAML 펼치기" : "YAML 접기"}
              aria-expanded={!isCollapsed}
            >
              {isCollapsed ? <ChevronDown className="h-4 w-4" /> : <ChevronUp className="h-4 w-4" />}
            </button>
          ) : null}

          <div className="flex items-center gap-1 rounded-md bg-slate-100 p-0.5 dark:bg-slate-800">
            <div className="flex items-center gap-1 rounded bg-white px-2 py-1 text-xs font-medium text-slate-900 shadow-sm dark:bg-slate-700 dark:text-white">
              <FileText className="h-3 w-3" />
              YAML
            </div>
          </div>

          {editable && !isCollapsed ? (
            <button
              onClick={handleEditToggle}
              className={cn(
                "flex items-center gap-1 rounded-md px-2 py-1 text-xs font-medium transition-colors",
                isEditMode
                  ? "bg-amber-100 text-amber-700 dark:bg-amber-900/30 dark:text-amber-400"
                  : "text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800",
              )}
            >
              {isEditMode ? (
                <>
                  <Eye className="h-3 w-3" />
                  YAML 적용
                </>
              ) : (
                <>
                  <Pencil className="h-3 w-3" />
                  편집
                </>
              )}
            </button>
          ) : null}
        </div>

        {!isCollapsed ? (
          <div className="flex items-center gap-1">
            <button
              onClick={handleCopy}
              disabled={!displayContent}
              className="flex items-center gap-1 rounded-md px-2 py-1 text-xs text-slate-500 transition-colors hover:bg-slate-100 disabled:opacity-40 dark:hover:bg-slate-800"
              aria-label={copied ? "복사 완료" : "YAML 복사"}
            >
              {copied ? (
                <>
                  <Check className="h-3.5 w-3.5 text-green-500" />
                  <span className="text-green-600">복사됨</span>
                </>
              ) : (
                <>
                  <Copy className="h-3.5 w-3.5" />
                  <span>복사</span>
                </>
              )}
            </button>
            {onExport ? (
              <button
                onClick={onExport}
                disabled={!yamlContent}
                className="flex items-center gap-1 rounded-md px-2 py-1 text-xs text-slate-500 transition-colors hover:bg-slate-100 disabled:opacity-40 dark:hover:bg-slate-800"
                aria-label="YAML 내보내기"
              >
                <Download className="h-3.5 w-3.5" />
                <span>Export</span>
              </button>
            ) : null}
          </div>
        ) : null}
      </div>

      {!isCollapsed ? (
        <>
          <div className="flex-1 overflow-hidden rounded-lg border border-slate-200 dark:border-slate-700">
            {displayContent ? (
              isEditMode ? (
                <textarea
                  value={editedYaml}
                  onChange={(e) => setEditedYaml(e.target.value)}
                  className="h-full w-full resize-none bg-slate-900 p-4 font-mono text-xs text-slate-100 focus:outline-none focus:ring-2 focus:ring-amber-500/50"
                  spellCheck={false}
                  aria-label="YAML 편집기"
                />
              ) : (
                <pre className="h-full overflow-auto bg-slate-900 p-4 font-mono text-xs text-slate-100 whitespace-pre-wrap">
                  <code>{highlightYaml(displayContent)}</code>
                </pre>
              )
            ) : (
              <div className="flex h-full min-h-[240px] items-center justify-center bg-slate-50 dark:bg-slate-800/50">
                <div className="text-center text-slate-400">
                  <FileText className="mx-auto mb-2 h-10 w-10 opacity-50" />
                  <p className="text-sm">전략을 만들면 YAML이 여기에 표시됩니다</p>
                </div>
              </div>
            )}
          </div>

          {isEditMode ? (
            <div className="mt-2 rounded-lg bg-amber-50 px-3 py-2 text-xs text-amber-700 dark:bg-amber-900/20 dark:text-amber-400">
              {editError ? (
                <>
                  <strong>YAML 반영 실패:</strong> {editError}
                </>
              ) : (
                <>
                  <strong>YAML 단일 소스 모드:</strong> 편집 후 <span className="font-semibold">YAML 적용</span>을 누르면 빌더 상태와 캔버스가 새 YAML로 다시 로드됩니다.
                </>
              )}
            </div>
          ) : (
            <div className="mt-2 rounded-lg bg-slate-50 px-3 py-2 text-xs text-slate-500 dark:bg-slate-800/60 dark:text-slate-400">
              현재 빌더는 YAML을 기준으로 저장됩니다. 캔버스와 폼 편집 결과는 모두 같은 `.kis.yaml`에 직렬화됩니다.
            </div>
          )}
        </>
      ) : (
        <div className="py-2 text-center text-xs text-slate-400">YAML 미리보기가 접혀있습니다</div>
      )}
    </div>
  );
}
