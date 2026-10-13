"use client";

import { useExecutionBrokerContext } from "@/contexts";
import {
  executionBrokerLabel,
  executionProfileLabel,
} from "@/types/execution";

export function useExecutionBroker() {
  const context = useExecutionBrokerContext();
  return {
    ...context,
    providerLabel: executionBrokerLabel(context.provider),
    profileLabel: executionProfileLabel(context.profile),
  };
}

export default useExecutionBroker;
