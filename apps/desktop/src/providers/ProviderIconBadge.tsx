import { Cpu, Server } from "lucide-react";

import {
  localModelIcon,
  providerIcon,
  providerIconFallbackInitial,
  type LocalModelIconInput,
} from "./provider-icon";

export function ProviderIconBadge({
  provider,
  label,
}: {
  provider: string;
  label?: string;
}) {
  const Logo = providerIcon({ provider });
  return (
    <span className="provider-icon-badge" aria-hidden="true">
      {Logo ? (
        <Logo size={14} aria-hidden="true" />
      ) : provider === "vrcs_lan" ? (
        <Server size={13} aria-hidden="true" />
      ) : (
        <strong>{providerIconFallbackInitial(label || provider)}</strong>
      )}
    </span>
  );
}

export function LocalModelIconBadge(input: LocalModelIconInput) {
  const Logo = localModelIcon(input);
  return (
    <span className="provider-icon-badge" aria-hidden="true">
      {Logo ? (
        <Logo size={14} aria-hidden="true" />
      ) : (
        <Cpu size={13} aria-hidden="true" />
      )}
    </span>
  );
}
