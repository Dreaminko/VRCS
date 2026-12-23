import type { Settings } from "../shared/protocol/settings";
import type { SpeakerIdentity } from "../subtitles/types";

export function isPlayerUserId(value: string | null | undefined): value is string {
  return !!value && /^usr_[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(value);
}

export function playerUserId(speaker: SpeakerIdentity): string | null {
  const id = speaker.user_id;
  return isPlayerUserId(id) ? id : null;
}

/** Refresh labels only for selected accounts; names never determine selection. */
export function withCurrentPlayerNames(settings: Settings, speakers: readonly SpeakerIdentity[]): Settings {
  const options = settings.audio.output.player_audio;
  if (!options) return settings;
  const tracked = new Set(Object.keys(options.source_overrides ?? {}));
  if (!tracked.size) return settings;
  let names = options.selected_user_names ?? {};
  let changed = false;
  for (const speaker of speakers) {
    const id = playerUserId(speaker);
    const name = speaker.display_name;
    if (!id || !tracked.has(id) || !name || [...name].length > 128 || /[\p{Cc}]/u.test(name) || names[id] === name) continue;
    if (!changed) names = { ...names };
    names[id] = name;
    changed = true;
  }
  return changed ? { ...settings, audio: { ...settings.audio, output: { ...settings.audio.output,
    player_audio: { ...options, selected_user_names: names },
  } } } : settings;
}
