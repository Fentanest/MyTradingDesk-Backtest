"use client";

import { ChevronDown } from "@/generated/frontend-shared/ui/icons";
import type { ReactNode } from "react";

export interface MobileDataField {
  label: string;
  value: ReactNode;
}

export function MobileDataCard({
  title,
  subtitle,
  highlights,
  details,
  onOpen,
}: {
  title: ReactNode;
  subtitle?: ReactNode;
  highlights: MobileDataField[];
  details: MobileDataField[];
  onOpen?: () => void;
}) {
  return (
    <details
      className="ds-mobile-data-card"
      onToggle={(event) => {
        if (event.currentTarget.open) onOpen?.();
      }}
    >
      <summary>
        <span className="ds-mobile-data-title">
          <strong>{title}</strong>
          {subtitle ? <small>{subtitle}</small> : null}
        </span>
        {highlights.map((field) => (
          <span className="ds-mobile-data-highlight" key={field.label}>
            <small>{field.label}</small>
            <span>{field.value}</span>
          </span>
        ))}
        <ChevronDown className="ds-icon ds-icon--sm ds-mobile-data-chevron" aria-hidden="true" />
      </summary>
      <dl>
        {details.map((field) => (
          <div key={field.label}>
            <dt>{field.label}</dt>
            <dd>{field.value}</dd>
          </div>
        ))}
      </dl>
    </details>
  );
}
