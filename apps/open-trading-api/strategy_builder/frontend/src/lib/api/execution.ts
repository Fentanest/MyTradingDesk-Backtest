import { apiGet } from "./client";

export type ExecutionFillKind = "native" | "reconciled" | "none";

export interface ProviderProfiles {
  provider: string;
  label: string;
  profiles: string[];
  fill_kind: ExecutionFillKind;
}

export interface ExecutionProvidersData {
  providers: ProviderProfiles[];
  default_provider: string;
  default_profile: string;
}

/**
 * Which order-broker accounts (KIS/Kiwoom, prod/paper) actually have credentials
 * configured via env. The watch-bot / settings UI uses this to offer account
 * selection limited to configured accounts.
 */
export async function getExecutionProviders(): Promise<ExecutionProvidersData> {
  return apiGet<ExecutionProvidersData>("/api/execution/providers");
}
