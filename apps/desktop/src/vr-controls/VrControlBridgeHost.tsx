import { useEffect } from "react";

import { useVrControlBridge, type VrControlBridgeOptions } from "./useVrControlBridge";

export function VrControlBridgeHost({
  onEpochChange,
  ...options
}: VrControlBridgeOptions & {
  onEpochChange: (epoch: number) => void;
}) {
  const epoch = useVrControlBridge(options);

  useEffect(() => {
    onEpochChange(epoch);
  }, [epoch, onEpochChange]);

  useEffect(() => () => {
    onEpochChange(0);
  }, [onEpochChange]);

  return null;
}
