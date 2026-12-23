import type { SVGProps } from "react";

export function OscInboundIcon({
  size = 24,
  strokeWidth = 2,
  ...props
}: {
  size?: number | string;
  strokeWidth?: number;
} & Omit<SVGProps<SVGSVGElement>, "width" | "height" | "strokeWidth">) {
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={strokeWidth}
      strokeLinecap="round"
      strokeLinejoin="round"
      {...props}
    >
      <circle cx="6" cy="5" r="3" />
      <path d="M9 5h8.5a1 1 0 0 1 0 7h-11a1 1 0 0 0 0 7H21" />
      <path d="m18 22 3-3-3-3" />
    </svg>
  );
}
