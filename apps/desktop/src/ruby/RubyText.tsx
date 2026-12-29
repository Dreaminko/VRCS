import { memo } from "react";

import type { JaRubyScript } from "../shared/protocol/ruby";
import {
  mayContainJapaneseRuby,
  shouldReserveRubyLine,
  useRubyAnnotation,
  useRubyConfig,
} from "./ruby-store";

const KANJI_RE = /[\u3400-\u4DBF\u4E00-\u9FFF\uF900-\uFAFF々ヶヵ〆]/u;

function RubyAnnotatedText({
  text,
  language,
  languageHint,
  script,
  streaming,
  isPreview,
}: {
  text: string;
  language?: string | null;
  languageHint?: string | null;
  script: JaRubyScript;
  streaming: boolean;
  isPreview: boolean;
}) {
  const annotation = useRubyAnnotation({
    text,
    language,
    languageHint,
    enabled: true,
    script,
    streaming,
    ignoreEnabledGate: isPreview,
  });

  if (!annotation?.has_ruby) {
    if (!isPreview && shouldReserveRubyLine(text, script, language, languageHint)) {
      return <span className="vrcs-ruby-inline vrcs-ruby-reserved">{text}</span>;
    }
    return text;
  }

  return (
    <span className="vrcs-ruby-inline has-ruby">
      {annotation.runs.map((run, index) =>
        run.k === "ruby" ? (
          <ruby key={index} className="vrcs-ruby">
            {run.b}
            <rt aria-hidden="true">{run.r}</rt>
          </ruby>
        ) : (
          run.t
        ),
      )}
    </span>
  );
}

export const RubyText = memo(function RubyText({
  text,
  language,
  languageHint,
  surface = "desktop",
  streaming = false,
  overrideReading,
  previewScript,
}: {
  text: string;
  language?: string | null;
  languageHint?: string | null;
  surface?: "desktop" | "compact";
  streaming?: boolean;
  overrideReading?: string | null;
  previewScript?: JaRubyScript;
}) {
  const config = useRubyConfig();
  const isPreview = previewScript !== undefined;
  const surfaceEnabled = isPreview
    || (config.enabled
      && config.languages.ja.enabled
      && (surface === "compact" ? config.surfaces.compact : config.surfaces.desktop));

  if (!surfaceEnabled) return text;

  const script = previewScript ?? config.languages.ja.script;
  const trimmedOverride = overrideReading?.trim() ?? "";
  const useOverride = !isPreview
    && Boolean(trimmedOverride)
    && trimmedOverride !== text.trim()
    && (script === "romaji_hepburn" || KANJI_RE.test(text));

  if (useOverride) {
    return (
      <span className="vrcs-ruby-inline has-ruby">
        <ruby className="vrcs-ruby">
          {text}
          <rt aria-hidden="true">{trimmedOverride}</rt>
        </ruby>
      </span>
    );
  }

  if (!mayContainJapaneseRuby(text, script, language)) {
    if (!isPreview && shouldReserveRubyLine(text, script, language, languageHint)) {
      return <span className="vrcs-ruby-inline vrcs-ruby-reserved">{text}</span>;
    }
    return text;
  }

  return (
    <RubyAnnotatedText
      text={text}
      language={language}
      languageHint={languageHint}
      script={script}
      streaming={streaming}
      isPreview={isPreview}
    />
  );
});
