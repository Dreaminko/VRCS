import type { SVGProps } from "react";

export function UniTextIcon({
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
      <path d="M4 17V7a3.5 3.5 0 0 1 3.5-3.5H17.5" />
      <rect x="7.25" y="6.75" width="13.5" height="13.5" rx="3" />
      <path d="M10.5 10.5h.01M13.4 10.5h4" />
      <path d="M10.5 13.5h4M17.4 13.5h.01" />
      <path d="M10.5 16.5h.01M13.4 16.5h4" />
    </svg>
  );
}
