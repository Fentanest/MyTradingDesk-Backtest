"use client";

import { useCallback, useState } from "react";
import { Upload, FileText, AlertCircle, Check } from "@/generated/frontend-shared/ui/icons";
import { cn } from "@/lib/utils";
import { validateFile } from "@/lib/api";
import type { ValidationResult } from "@/types";

interface FileDropZoneProps {
  onFileSelect: (file: File, content: string) => void;
  onValidationResult?: (result: ValidationResult) => void;
  className?: string;
}

export function FileDropZone({
  onFileSelect,
  onValidationResult,
  className,
}: FileDropZoneProps) {
  const [isDragging, setIsDragging] = useState(false);
  const [isValidating, setIsValidating] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [selectedFile, setSelectedFile] = useState<string | null>(null);

  const handleFile = useCallback(
    async (file: File) => {
      // 확장자 검증
      if (!file.name.match(/\.(yaml|yml|kis\.yaml)$/i)) {
        setError("YAML 파일만 업로드할 수 있습니다 (.yaml, .yml)");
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
        onValidationResult?.(result);

        if (result.success && result.data.valid) {
          onFileSelect(file, content);
        } else {
          setError(result.data.errors.join(", ") || "파일 검증 실패");
        }
      } catch (e) {
        setError(e instanceof Error ? e.message : "파일 처리 중 오류 발생");
      } finally {
        setIsValidating(false);
      }
    },
    [onFileSelect, onValidationResult],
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
            <p className="ds-caption">다시 시도하세요.</p>
          </>
        ) : selectedFile ? (
          <>
            <div className="ds-backtest-drop-icon is-success">
              <Check className="ds-icon ds-icon--lg" />
            </div>
            <p className="ds-prose-sm ds-backtest-success-text">
              파일 로드 완료
            </p>
            <p className="ds-caption ds-num">{selectedFile}</p>
          </>
        ) : (
          <>
            <div className="ds-backtest-drop-icon">
              <Upload className="ds-icon ds-icon--lg" />
            </div>
            <p className="ds-prose-sm">
              .kis.yaml 파일을 드래그하거나 클릭하여 선택
            </p>
            <p className="ds-caption">
              전략 파일은 업로드 즉시 서버 계약으로 검증됩니다.
            </p>
          </>
        )}
      </div>
    </div>
  );
}

export default FileDropZone;
