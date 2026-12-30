import type { JaRubyScript } from "../../shared/protocol/ruby.ts";
import type { LanRubyEngine } from "../ruby.ts";

export interface RubyTextProps {
  text: string;
  engine: LanRubyEngine;
  enabled: boolean;
  script: JaRubyScript;
  language?: string | null;
  languageHint?: string | null;
  streamKey?: string | null;
  rubyVersion: number;
  streaming?: boolean;
}

export function resolveRubyClassName(
  text: string,
  engine: LanRubyEngine,
  enabled: boolean,
  script: JaRubyScript,
  language?: string | null,
  languageHint?: string | null,
  streamKey?: string | null,
): { hasRuby: boolean; reserved: boolean; runs: ReturnType<LanRubyEngine["resolve"]>["runs"] } {
  const res = engine.resolve(text, enabled, script, language, languageHint, streamKey);
  return {
    hasRuby: Boolean(res.runs && res.runs.length > 0),
    reserved: res.reserved,
    runs: res.runs,
  };
}

export function RubyRuns({
  text,
  runs,
  streaming = false,
}: {
  text: string;
  runs: ReturnType<LanRubyEngine["resolve"]>["runs"];
  streaming?: boolean;
}) {
  return (
    <>
      {runs && runs.length > 0
        ? runs.map((run, idx) =>
            run.k === "ruby" ? (
              <ruby key={idx} className="vrcs-ruby">
                {run.b}
                <rp>(</rp>
                <rt>{run.r}</rt>
                <rp>)</rp>
              </ruby>
            ) : (
              <span key={idx}>{run.t}</span>
            ),
          )
        : text}
      {streaming && (
        <span className="streaming-ellipsis" aria-hidden="true">
          …
        </span>
      )}
    </>
  );
}
