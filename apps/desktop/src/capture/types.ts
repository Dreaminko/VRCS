export type {
  AudioDevice,
  AudioLevel,
  LiveTranscription,
} from "../shared/protocol/runtime";

export interface AudioOutputSettings {
  mode: "system" | "vrchat" | "vrchat_players" | "disabled";
  device_id: number | null;
  device_key?: string | null;
  trigger_threshold_dbfs: number;
  player_audio?: PlayerAudioSettings;
}

export interface PlayerAudioSettings {
  enabled?: boolean;
  pagefile_drive: string;
  opus_library_path: string;
  max_players: number;
  max_visible_players?: number;
  proximity?: PlayerProximitySettings;
  view_priority?: PlayerViewPrioritySettings;
  selected_user_names?: Record<string, string>;
  /** Per-player source rules keyed by stable VRChat user IDs. */
  source_overrides?: Record<string, PlayerSourceOverride>;
  /** `allowlist` keeps both sources off until enabled; `everyone` keeps both on until disabled. */
  source_mode?: PlayerSourceMode;
}

export type PlayerSourceMode = "everyone" | "allowlist";

export interface PlayerSourceOverride {
  chatbox_disabled: boolean;
  voice_disabled: boolean;
}

export interface PlayerProximitySettings {
  enabled: boolean;
  radius_m: number;
}

export interface PlayerViewPrioritySettings {
  enabled: boolean;
  horizontal_fov_deg: number;
}

export interface MicrophoneSettings {
  mode: "default" | "device" | "disabled";
  device_id: number | null;
  device_key?: string | null;
  trigger_threshold_dbfs: number;
}

export interface VadSettings {
  endpointing: "silence" | "smart_turn";
  silence_seconds: number;
  max_speech_seconds: number;
}
