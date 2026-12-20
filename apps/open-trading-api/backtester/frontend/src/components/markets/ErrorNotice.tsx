"use client";

/** User-facing error block: what happened / impact / next action, with codes collapsed. */
export function ErrorNotice({ message, detail, className }: { message: string; detail?: string; className?: string }) {
  return (
    <div role="alert" className={`ds-card mr-alert ${className ?? ""}`.trim()}>
      <p className="mr-alert-text">{message}</p>
      {detail ? (
        <details className="mr-details">
          <summary>자세히</summary>
          <code className="mr-error-code">{detail}</code>
        </details>
      ) : null}
    </div>
  );
}
