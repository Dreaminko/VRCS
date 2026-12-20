import { useVrDashboardBridge } from "./useVrDashboardBridge";

export function VrDashboardBridgeHost(props: {
  settings: Parameters<typeof useVrDashboardBridge>[0];
  save: Parameters<typeof useVrDashboardBridge>[1];
  profiles: Parameters<typeof useVrDashboardBridge>[2];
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
