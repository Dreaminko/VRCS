import type { useAppWorkspace } from "../app/useAppWorkspace";
import { useVrDashboardBridge } from "./useVrDashboardBridge";

export function VrDashboardBridgeHost(props: {
  settings: ReturnType<typeof useAppWorkspace>["settings"]["value"];
  save: ReturnType<typeof useAppWorkspace>["settings"]["update"];
  profiles: ReturnType<typeof useAppWorkspace>["providers"]["catalog"]["profiles"];
  capture: Parameters<typeof useVrDashboardBridge>[3];
  display: Parameters<typeof useVrDashboardBridge>[4];
  sceneCapture: boolean;
  providerDefinitions: Parameters<typeof useVrDashboardBridge>[6];
}) {
  useVrDashboardBridge(
    props.settings,
    props.save,
    props.profiles,
    props.capture,
    props.display,
    props.sceneCapture,
    props.providerDefinitions,
  );
  return null;
}
