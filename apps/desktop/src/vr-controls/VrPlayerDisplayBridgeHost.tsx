import type { useAppWorkspace } from "../app/useAppWorkspace";
import { useVrPlayerDisplayBridge } from "./useVrPlayerDisplayBridge";

export function VrPlayerDisplayBridgeHost({
  epoch,
  workspace,
}: {
  epoch: number;
  workspace: ReturnType<typeof useAppWorkspace>;
}) {
  useVrPlayerDisplayBridge(epoch, workspace);
  return null;
}
