"use client";

import { useCallback, useRef, useState } from "react";
import { Upload, FileText, AlertCircle, Check } from "@/generated/frontend-shared/ui/icons";
import { cn } from "@/lib/utils";
import { validateFile } from "@/lib/api";
import { userMessage } from "@/lib/api/user-message";
import type { ValidationResult } from "@/types";

interface FileDropZoneProps {
  onFileSelect: (file: File, content: string) => void;
  onImportReset: () => void;
  isImportActive: boolean;
  onValidationResult?: (result: ValidationResult) => void;
  className?: string;
}

export function FileDropZone({
  onFileSelect,
  onImportReset,
  isImportActive,
  onValidationResult,
  className,
}: FileDropZoneProps) {
  const [isDragging, setIsDragging] = useState(false);
  const [isValidating, setIsValidating] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [selectedFile, setSelectedFile] = useState<string | null>(null);
  const validationSequence = useRef(0);

  const handleFile = useCallback(
    async (file: File) => {
      const sequence = ++validationSequence.current;
      // A replacement owns the input immediately, including read/validation failure.
      onImportReset();
      setSelectedFile(null);
      setIsValidating(false);
      // 확장자 검증
      if (!file.name.match(/\.(yaml|yml|kis\.yaml)$/i)) {
        setError("전략 파일(.yaml, .yml)만 선택할 수 있습니다.");
        return;
      }

      setError(null);
      setIsValidating(true);
      setSelectedFile(file.name);

      try {
        // 파일 내용 읽기
        const content = await file.text();

        // 서버 검증
        const result = await validateFile(file);
        if (sequence !== validationSequence.current) return;
        onValidationResult?.(result);

        if (result.success && result.data.valid) {
          onFileSelect(file, content);
        } else {
          const fallback = "전략 파일의 형식이나 설정이 올바르지 않습니다. 파일 내용을 확인해 주세요.";
          setError(result.data.errors?.map(reason => userMessage(reason, fallback)).join(" · ") || fallback);
        }
      } catch (e) {
        if (sequence !== validationSequence.current) return;
        setError(userMessage(e, "전략 파일을 확인하지 못했습니다. 잠시 후 다시 시도해 주세요."));
      } finally {
        if (sequence === validationSequence.current) setIsValidating(false);
      }
    },
    [onFileSelect, onImportReset, onValidationResult],
  );

  const handleDrop = useCallback(
    (e: React.DragEvent) => {
      e.preventDefault();
      setIsDragging(false);

      const file = e.dataTransfer.files[0];
      if (file) {
        handleFile(file);
      }
    },
    [handleFile],
  );

  const handleDragOver = useCallback((e: React.DragEvent) => {
    e.preventDefault();
    setIsDragging(true);
  }, []);

  const handleDragLeave = useCallback((e: React.DragEvent) => {
    e.preventDefault();
    setIsDragging(false);
  }, []);

  const handleInputChange = useCallback(
    (e: React.ChangeEvent<HTMLInputElement>) => {
      const file = e.target.files?.[0];
      // Allow retrying the same file after a failed read or validation request.
      e.target.value = "";
      if (file) {
        handleFile(file);
      }
    },
    [handleFile],
  );

  return (
    <div
      onDrop={handleDrop}
      onDragOver={handleDragOver}
      onDragLeave={handleDragLeave}
      className={cn(
        "ds-backtest-drop-zone",
        isDragging && "is-dragging",
        isValidating && "is-disabled",
        className,
      )}
    >
      <input
        type="file"
        aria-label="전략 파일 선택"
        accept=".yaml,.yml"
        onChange={handleInputChange}
        className="ds-backtest-drop-input"
        disabled={isValidating}
      />

      <div className="ds-backtest-drop-content">
        {isValidating ? (
          <>
            <div className="ds-backtest-drop-icon ds-backtest-pulse">
              <FileText className="ds-icon ds-icon--lg" />
            </div>
            <p className="ds-prose-sm">
              검증 중... <span className="ds-num">{selectedFile}</span>
            </p>
          </>
        ) : error ? (
          <>
            <div className="ds-backtest-drop-icon is-error">
              <AlertCircle className="ds-icon ds-icon--lg" />
            </div>
            <p className="ds-prose-sm ds-backtest-danger-text">{error}</p>
            <p className="ds-caption">다시 시도해 주세요.</p>
          </>
        ) : selectedFile && isImportActive ? (
          <>
            <div className="ds-backtest-drop-icon is-success">
              <Check className="ds-icon ds-icon--lg" />
            </div>
            <p className="ds-prose-sm ds-backtest-success-text">
              파일 불러오기 완료
            </p>
            <p className="ds-caption ds-num">{selectedFile}</p>
          </>
        ) : (
          <>
            <div className="ds-backtest-drop-icon">
              <Upload className="ds-icon ds-icon--lg" />
            </div>
            <p className="ds-prose-sm">
              전략 파일(.yaml, .yml)을 끌어 놓거나 클릭해 선택
            </p>
            <p className="ds-caption">
              전략 파일을 올리면 형식과 설정을 검사합니다.
            </p>
          </>
        )}
      </div>
    </div>
  );
}

export default FileDropZone;
