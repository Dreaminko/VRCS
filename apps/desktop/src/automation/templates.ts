import type { LanguagePreset } from "../shared/protocol/settings";
import { createBlockId, createFlowId } from "./block-tree";
import type { AutomationInput } from "./types";

export interface AutomationTemplate {
  id: string;
  titleKey: string;
  descriptionKey: string;
  icon: string;
  color: string;
  build: (presets: LanguagePreset[], t: (key: string) => string) => AutomationInput;
}

export const AUTOMATION_TEMPLATES: readonly AutomationTemplate[] = [
  {
    id: "world_japanese_override",
    titleKey: "automation.templates.worldJapanese.title",
    descriptionKey: "automation.templates.worldJapanese.description",
    icon: "globe",
    color: "blue",
    build: (_presets, t) => ({
      name: t("automation.templates.worldJapanese.title"),
      icon: "globe",
      color: "blue",
      enabled: true,
      definition: {
        format_version: 1,
        trigger: {
          type: "condition.matched",
          cooldown_ms: 1500,
          stop_propagation_on_match: false,
          combinator: "any",
          conditions: [
            {
              field: "world_region",
              operator: "equals",
              value: "jp",
              case_sensitive: false,
            },
            {
              field: "world_name",
              operator: "contains_any",
              value: ["JP", "Japan", "日本", "雑談", "日本語"],
              case_sensitive: false,
            },
          ],
        },
        blocks: [],
        flows: [
          {
            id: createFlowId(),
            trigger: {
              type: "condition.matched",
              cooldown_ms: 1500,
              stop_propagation_on_match: false,
              combinator: "any",
              conditions: [
                {
                  field: "world_region",
                  operator: "equals",
                  value: "jp",
                  case_sensitive: false,
                },
                {
                  field: "world_name",
                  operator: "contains_any",
                  value: ["JP", "Japan", "日本", "雑談", "日本語"],
                  case_sensitive: false,
                },
              ],
            },
            x: 40,
            y: 40,
            disabled: false,
            blocks: [
              {
                id: createBlockId(),
                type: "set_language_override",
                disabled: false,
                translation_mode: "automatic",
                speaker_recognition_languages: ["ja"],
                speaker_target_language: "zh-Hans",
                microphone_target_language: "ja",
              },
              {
                id: createBlockId(),
                type: "notify",
                disabled: false,
                title: "",
                message: t("automation.templates.worldJapanese.notify"),
                tone: "info",
                channel: "both",
              },
            ],
          },
          {
            id: createFlowId(),
            trigger: {
              type: "vrchat.world_left",
              cooldown_ms: 1000,
              stop_propagation_on_match: false,
              combinator: "all",
              conditions: [
                {
                  field: "world_duration_seconds",
                  operator: "gte",
                  value: 30,
                  case_sensitive: false,
                },
              ],
            },
            x: 508,
            y: 40,
            disabled: false,
            blocks: [
              {
                id: createBlockId(),
                type: "reset_language_global",
                disabled: false,
              },
            ],
          },
        ],
      },
    }),
  },
  {
    id: "world_preset_switch",
    titleKey: "automation.templates.worldPreset.title",
    descriptionKey: "automation.templates.worldPreset.description",
    icon: "languages",
    color: "purple",
    build: (presets, t) => ({
      name: t("automation.templates.worldPreset.title"),
      icon: "languages",
      color: "purple",
      enabled: true,
      definition: {
        format_version: 1,
        trigger: {
          type: "vrchat.world_entered",
          cooldown_ms: 1500,
          stop_propagation_on_match: false,
        },
        blocks: [
          {
            id: createBlockId(),
            type: "if_else",
            disabled: false,
            combinator: "any",
            conditions: [
              {
                field: "world_name",
                operator: "contains_any",
                value: ["JP", "English", "Korea"],
                case_sensitive: false,
              },
            ],
            then_blocks: [
              {
                id: createBlockId(),
                type: "apply_language_preset",
                disabled: false,
                preset_id: presets[0]?.id ?? "",
              },
            ],
            else_blocks: [],
          },
        ],
      },
    }),
  },
  {
    id: "leave_world_reset",
    titleKey: "automation.templates.leaveReset.title",
    descriptionKey: "automation.templates.leaveReset.description",
    icon: "zap",
    color: "teal",
    build: (_presets, t) => ({
      name: t("automation.templates.leaveReset.title"),
      icon: "zap",
      color: "teal",
      enabled: true,
      definition: {
        format_version: 1,
        trigger: {
          type: "vrchat.world_left",
          cooldown_ms: 1000,
          stop_propagation_on_match: false,
        },
        blocks: [
          {
            id: createBlockId(),
            type: "reset_language_global",
            disabled: false,
          },
        ],
      },
    }),
  },
  {
    id: "mute_pause_osc",
    titleKey: "automation.templates.muteOsc.title",
    descriptionKey: "automation.templates.muteOsc.description",
    icon: "mic",
    color: "amber",
    build: (_presets, t) => ({
      name: t("automation.templates.muteOsc.title"),
      icon: "mic",
      color: "amber",
      enabled: true,
      definition: {
        format_version: 1,
        trigger: {
          type: "vrchat.mute_changed",
          cooldown_ms: 500,
          stop_propagation_on_match: false,
        },
        blocks: [
          {
            id: createBlockId(),
            type: "if_else",
            disabled: false,
            combinator: "all",
            conditions: [
              {
                field: "muted",
                operator: "is_true",
                value: true,
                case_sensitive: false,
              },
            ],
            then_blocks: [
              {
                id: createBlockId(),
                type: "set_osc_enabled",
                disabled: false,
                enabled: false,
              },
            ],
            else_blocks: [
              {
                id: createBlockId(),
                type: "set_osc_enabled",
                disabled: false,
                enabled: true,
              },
            ],
          },
        ],
      },
    }),
  },
  {
    id: "world_new_conversation",
    titleKey: "automation.templates.worldConversation.title",
    descriptionKey: "automation.templates.worldConversation.description",
    icon: "globe",
    color: "green",
    build: (_presets, t) => ({
      name: t("automation.templates.worldConversation.title"),
      icon: "globe",
      color: "green",
      enabled: true,
      definition: {
        format_version: 1,
        trigger: {
          type: "vrchat.world_entered",
          cooldown_ms: 2000,
          stop_propagation_on_match: false,
        },
        blocks: [
          {
            id: createBlockId(),
            type: "create_conversation",
            disabled: false,
            title_template: "{{world_name}}",
          },
        ],
      },
    }),
  },
  {
    id: "cinema_hide_overlay",
    titleKey: "automation.templates.cinemaOverlay.title",
    descriptionKey: "automation.templates.cinemaOverlay.description",
    icon: "layers",
    color: "rose",
    build: (_presets, t) => ({
      name: t("automation.templates.cinemaOverlay.title"),
      icon: "layers",
      color: "rose",
      enabled: true,
      definition: {
        format_version: 1,
        trigger: {
          type: "vrchat.world_entered",
          cooldown_ms: 1500,
          stop_propagation_on_match: false,
        },
        blocks: [
          {
            id: createBlockId(),
            type: "if_else",
            disabled: false,
            combinator: "any",
            conditions: [
              {
                field: "world_name",
                operator: "contains_any",
                value: ["Movie", "Cinema", "Popcorn", "映画"],
                case_sensitive: false,
              },
            ],
            then_blocks: [
              {
                id: createBlockId(),
                type: "set_vr_overlay_visible",
                disabled: false,
                target: "headset",
                visible: false,
              },
              {
                id: createBlockId(),
                type: "set_unitext",
                disabled: false,
                action: "clear",
              },
            ],
            else_blocks: [
              {
                id: createBlockId(),
                type: "set_vr_overlay_visible",
                disabled: false,
                target: "headset",
                visible: true,
              },
            ],
          },
        ],
      },
    }),
  },
];
