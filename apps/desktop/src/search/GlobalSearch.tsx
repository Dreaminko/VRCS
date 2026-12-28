import { GlobalSearchPopover, type GlobalSearchProps } from "./GlobalSearchPopover";

export type { GlobalSearchProps };

export function GlobalSearch(props: GlobalSearchProps) {
  return <GlobalSearchPopover {...props} />;
}
