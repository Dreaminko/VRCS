import { useVrPlayerDisplayBridge, type PlayerDisplayBridgeWorkspace } from "./useVrPlayerDisplayBridge";

export function VrPlayerDisplayBridgeHost({
  epoch,
  workspace,
}: {
  epoch: number;
  workspace: PlayerDisplayBridgeWorkspace;
}) {
  useVrPlayerDisplayBridge(epoch, workspace);
  return null;
}
