"use client";

import { AuthProvider, ExecutionBrokerProvider } from "@/contexts";
import { ToastProvider } from "@/components/ui";
import type { ReactNode } from "react";

interface ProvidersProps {
  children: ReactNode;
}

export function Providers({ children }: ProvidersProps) {
  return (
    <AuthProvider>
      <ExecutionBrokerProvider>
        <ToastProvider>{children}</ToastProvider>
      </ExecutionBrokerProvider>
    </AuthProvider>
  );
}

export default Providers;
