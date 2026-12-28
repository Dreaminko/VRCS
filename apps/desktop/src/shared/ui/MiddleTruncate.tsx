import { splitMiddleTruncate } from "../lib/middle-truncate";

export function MiddleTruncate({
  text,
  tailChars,
  minLength,
  className,
  tooltip = true,
}: {
  text: string;
  tailChars?: number;
  minLength?: number;
  className?: string;
  tooltip?: boolean;
}) {
  const { head, tail } = splitMiddleTruncate(text, { tailChars, minLength });
  const classes = ["middle-truncate", className].filter(Boolean).join(" ");

  if (!tail) {
    return (
      <span
        className={classes}
        data-tooltip={tooltip ? text : undefined}
        data-tooltip-overflow={tooltip ? "" : undefined}
      >
        <span className="middle-truncate-single">{text}</span>
      </span>
    );
  }

  return (
    <span
      className={classes}
      aria-label={text}
      data-tooltip={tooltip ? text : undefined}
      data-tooltip-overflow={tooltip ? "" : undefined}
    >
      <span className="middle-truncate-head">{head}</span>
      <span className="middle-truncate-tail">{tail}</span>
    </span>
  );
}
