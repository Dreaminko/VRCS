pub(crate) mod ai;
pub(crate) mod catalog;
pub(crate) mod engine;
pub(crate) mod eval;
pub(crate) mod types;

pub(crate) use catalog::{build_automation_catalog, normalize_automation_input};
pub(crate) use engine::{
    AutomationRuntime, dry_run_rule, execute_rule, list_automations_snapshot, live_context,
    spawn_automation_engine, undo_last,
};
pub(crate) use types::{
    AutomationContextOverrides, AutomationInput, AutomationRule, TriggerType, validate_input,
};

#[cfg(test)]
mod tests {
    use super::eval::{ActionExecutor, ActionOutcome, evaluate_conditions, run_definition};
    use super::types::*;

    struct MockExecutor;

    impl ActionExecutor for MockExecutor {
        fn execute<'a>(
            &'a self,
            block: &'a Block,
            _ctx: &'a AutomationContext,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<ActionOutcome, String>> + Send + 'a>,
        > {
            Box::pin(async move {
                Ok(ActionOutcome {
                    detail: format!("mock:{}", block.block_type()),
                    mutated_runtime: true,
                    notification: None,
                })
            })
        }
    }

    fn sample_ctx(world: Option<&str>) -> AutomationContext {
        AutomationContext {
            trigger_type: TriggerType::VrchatWorldEntered,
            world_name: world.map(str::to_owned),
            previous_world_name: None,
            world_region: Some("jp".into()),
            instance_access: Some("friends_plus".into()),
            member_names: vec!["Sakura".into(), "Alex".into()],
            muted: Some(false),
            member_count: 6,
            active_member_count: 2,
            world_duration_seconds: 180,
            vrchat_running: true,
            capture_running: true,
            osc_enabled: true,
            unitext_enabled: true,
            vr_overlay_headset_visible: true,
            vr_overlay_wrist_visible: false,
            active_preset_id: None,
            language_session_kind: "global".into(),
            translation_mode: "automatic".into(),
            last_detected_language: Some("ja".into()),
            current_hour: 23,
            day_of_week: "sat".into(),
        }
    }

    #[tokio::test]
    async fn evaluates_world_name_contains_any_and_branches() {
        let def = AutomationDefinition {
            format_version: AUTOMATION_FORMAT_VERSION,
            trigger: TriggerConfig {
                trigger_type: TriggerType::VrchatWorldEntered,
                cooldown_ms: 1000,
                stop_propagation_on_match: false,
                combinator: ConditionCombinator::All,
                conditions: vec![],
            },
            blocks: vec![Block::IfElse {
                id: "b1".into(),
                disabled: false,
                combinator: ConditionCombinator::Any,
                conditions: vec![Condition {
                    field: ConditionField::WorldName,
                    operator: ConditionOperator::ContainsAny,
                    value: ConditionValue::List(vec!["JP".into(), "雑談".into()]),
                    case_sensitive: false,
                }],
                then_blocks: vec![Block::ApplyLanguagePreset {
                    id: "b2".into(),
                    disabled: false,
                    preset_id: "ja-preset".into(),
                }],
                else_blocks: vec![Block::ResetLanguageGlobal {
                    id: "b3".into(),
                    disabled: false,
                }],
            }],
            flows: None,
            notify_on_success: false,
        };
        assert!(validate_definition(&def).is_ok());

        let hit = run_definition(
            &def,
            &sample_ctx(Some("jp tutorial")),
            true,
            false,
            None,
            &MockExecutor,
            None,
            0,
        )
        .await;
        assert_eq!(hit.status, RunStatus::Succeeded);
        assert_eq!(hit.trace.len(), 2);
        assert_eq!(hit.trace[0].status, TraceStatus::Matched);
        assert_eq!(hit.trace[1].block_id, "b2");

        let miss = run_definition(
            &def,
            &sample_ctx(Some("Black Cat")),
            true,
            false,
            None,
            &MockExecutor,
            None,
            0,
        )
        .await;
        assert_eq!(miss.status, RunStatus::Succeeded);
        assert_eq!(miss.trace[0].status, TraceStatus::Skipped);
        assert_eq!(miss.trace[1].block_id, "b3");
    }

    #[test]
    fn rejects_excessive_nesting_and_invalid_regex() {
        let bad_regex = AutomationDefinition {
            format_version: AUTOMATION_FORMAT_VERSION,
            trigger: TriggerConfig {
                trigger_type: TriggerType::Manual,
                cooldown_ms: 0,
                stop_propagation_on_match: false,
                combinator: ConditionCombinator::All,
                conditions: vec![],
            },
            blocks: vec![Block::IfElse {
                id: "b1".into(),
                disabled: false,
                combinator: ConditionCombinator::All,
                conditions: vec![Condition {
                    field: ConditionField::WorldName,
                    operator: ConditionOperator::MatchesRegex,
                    value: ConditionValue::Text("[unclosed".into()),
                    case_sensitive: false,
                }],
                then_blocks: vec![],
                else_blocks: vec![],
            }],
            flows: None,
            notify_on_success: false,
        };
        assert!(validate_definition(&bad_regex).is_err());

        let cond = Condition {
            field: ConditionField::MemberCount,
            operator: ConditionOperator::Gte,
            value: ConditionValue::Number(5.0),
            case_sensitive: false,
        };
        assert!(evaluate_conditions(ConditionCombinator::All, &[cond], &sample_ctx(None)).unwrap());

        assert_eq!(
            parse_osc_value(OscValueType::Bool, "true").unwrap(),
            rosc::OscType::Bool(true)
        );
        assert_eq!(
            parse_osc_value(OscValueType::Int, "3").unwrap(),
            rosc::OscType::Int(3)
        );
        assert_eq!(
            parse_osc_value(OscValueType::Float, "0.5").unwrap(),
            rosc::OscType::Float(0.5)
        );
        assert!(parse_osc_value(OscValueType::Int, "abc").is_err());
    }

    #[test]
    fn evaluates_extended_fields_and_operators() {
        let ctx = sample_ctx(Some("Black Cat"));
        let checks = vec![
            Condition {
                field: ConditionField::WorldRegion,
                operator: ConditionOperator::InList,
                value: ConditionValue::List(vec!["jp".into(), "eu".into()]),
                case_sensitive: false,
            },
            Condition {
                field: ConditionField::InstanceAccess,
                operator: ConditionOperator::NotEquals,
                value: ConditionValue::Text("public".into()),
                case_sensitive: false,
            },
            Condition {
                field: ConditionField::MemberNames,
                operator: ConditionOperator::ContainsAny,
                value: ConditionValue::List(vec!["sakura".into(), "bob".into()]),
                case_sensitive: false,
            },
            Condition {
                field: ConditionField::WorldName,
                operator: ConditionOperator::NotContainsAny,
                value: ConditionValue::List(vec!["CN".into(), "中文".into()]),
                case_sensitive: false,
            },
            Condition {
                field: ConditionField::WorldName,
                operator: ConditionOperator::IsNotEmpty,
                value: ConditionValue::Empty,
                case_sensitive: false,
            },
            Condition {
                field: ConditionField::CurrentHour,
                operator: ConditionOperator::Between,
                value: ConditionValue::Range([22.0, 6.0]),
                case_sensitive: false,
            },
            Condition {
                field: ConditionField::DayOfWeek,
                operator: ConditionOperator::InList,
                value: ConditionValue::List(vec!["sat".into(), "sun".into()]),
                case_sensitive: false,
            },
            Condition {
                field: ConditionField::UnitextEnabled,
                operator: ConditionOperator::IsTrue,
                value: ConditionValue::Empty,
                case_sensitive: false,
            },
            Condition {
                field: ConditionField::VrOverlayWristVisible,
                operator: ConditionOperator::IsFalse,
                value: ConditionValue::Empty,
                case_sensitive: false,
            },
            Condition {
                field: ConditionField::LastDetectedLanguage,
                operator: ConditionOperator::Equals,
                value: ConditionValue::Text("ja".into()),
                case_sensitive: false,
            },
        ];
        assert!(evaluate_conditions(ConditionCombinator::All, &checks, &ctx).unwrap());
    }

    #[tokio::test]
    async fn runs_multi_flow_definition_by_trigger_and_all_flows() {
        let def = AutomationDefinition {
            format_version: AUTOMATION_FORMAT_VERSION,
            trigger: TriggerConfig {
                trigger_type: TriggerType::VrchatWorldEntered,
                cooldown_ms: 1500,
                stop_propagation_on_match: false,
                combinator: ConditionCombinator::All,
                conditions: vec![],
            },
            blocks: vec![],
            flows: Some(vec![
                AutomationFlow {
                    id: "flow_enter".into(),
                    trigger: TriggerConfig {
                        trigger_type: TriggerType::VrchatWorldEntered,
                        cooldown_ms: 1500,
                        stop_propagation_on_match: false,
                        combinator: ConditionCombinator::All,
                        conditions: vec![],
                    },
                    blocks: vec![Block::Notify {
                        id: "b_enter".into(),
                        disabled: false,
                        title: String::new(),
                        message: "entered".into(),
                        tone: NotifyTone::Info,
                        channel: NotifyChannel::InApp,
                    }],
                    x: 40.0,
                    y: 40.0,
                    disabled: false,
                },
                AutomationFlow {
                    id: "flow_leave".into(),
                    trigger: TriggerConfig {
                        trigger_type: TriggerType::VrchatWorldLeft,
                        cooldown_ms: 1000,
                        stop_propagation_on_match: false,
                        combinator: ConditionCombinator::All,
                        conditions: vec![],
                    },
                    blocks: vec![Block::ResetLanguageGlobal {
                        id: "b_leave".into(),
                        disabled: false,
                    }],
                    x: 480.0,
                    y: 40.0,
                    disabled: false,
                },
                AutomationFlow {
                    id: "flow_cond".into(),
                    trigger: TriggerConfig {
                        trigger_type: TriggerType::ConditionMatched,
                        cooldown_ms: 1500,
                        stop_propagation_on_match: false,
                        combinator: ConditionCombinator::All,
                        conditions: vec![Condition {
                            field: ConditionField::WorldRegion,
                            operator: ConditionOperator::Equals,
                            value: ConditionValue::Text("jp".into()),
                            case_sensitive: false,
                        }],
                    },
                    blocks: vec![Block::Notify {
                        id: "b_cond".into(),
                        disabled: false,
                        title: "Region Alert".into(),
                        message: "jp!".into(),
                        tone: NotifyTone::Success,
                        channel: NotifyChannel::System,
                    }],
                    x: 40.0,
                    y: 360.0,
                    disabled: false,
                },
            ]),
            notify_on_success: false,
        };
        assert!(validate_definition(&def).is_ok());
        assert!(def.has_enabled_trigger(TriggerType::VrchatWorldEntered));
        assert!(def.has_enabled_trigger(TriggerType::VrchatWorldLeft));
        assert!(def.has_enabled_trigger(TriggerType::ConditionMatched));
        assert!(!def.has_enabled_trigger(TriggerType::VrchatMuteChanged));

        // WorldEntered runs only flow_enter
        let entered = run_definition(
            &def,
            &sample_ctx(Some("JP")),
            true,
            false,
            None,
            &MockExecutor,
            None,
            0,
        )
        .await;
        assert_eq!(entered.trace.len(), 1);
        assert_eq!(entered.trace[0].block_id, "b_enter");

        // WorldLeft runs only flow_leave
        let mut left_ctx = sample_ctx(None);
        left_ctx.trigger_type = TriggerType::VrchatWorldLeft;
        let left = run_definition(&def, &left_ctx, true, false, None, &MockExecutor, None, 0).await;
        assert_eq!(left.trace.len(), 1);
        assert_eq!(left.trace[0].block_id, "b_leave");

        // ConditionMatched evaluates Hat conditions and runs flow_cond
        let mut cond_ctx = sample_ctx(Some("JP"));
        cond_ctx.trigger_type = TriggerType::ConditionMatched;
        let cond_hit =
            run_definition(&def, &cond_ctx, true, false, None, &MockExecutor, None, 0).await;
        assert_eq!(cond_hit.trace.len(), 2);
        assert_eq!(cond_hit.trace[0].block_id, "trigger:flow_cond");
        assert_eq!(cond_hit.trace[0].status, TraceStatus::Matched);
        assert_eq!(cond_hit.trace[1].block_id, "b_cond");

        cond_ctx.world_region = Some("us".into());
        let cond_miss =
            run_definition(&def, &cond_ctx, true, false, None, &MockExecutor, None, 0).await;
        assert_eq!(cond_miss.trace.len(), 1);
        assert_eq!(cond_miss.trace[0].status, TraceStatus::Skipped);

        // match_all_flows runs all 3 flows
        let all = run_definition(
            &def,
            &sample_ctx(Some("JP")),
            true,
            true,
            None,
            &MockExecutor,
            None,
            0,
        )
        .await;
        assert_eq!(all.trace.len(), 4);

        // Explicit empty canvas (`flows: Some(vec![])`) stays empty and skips cleanly.
        let empty = AutomationDefinition {
            format_version: AUTOMATION_FORMAT_VERSION,
            trigger: TriggerConfig {
                trigger_type: TriggerType::ConditionMatched,
                cooldown_ms: 1500,
                stop_propagation_on_match: false,
                combinator: ConditionCombinator::All,
                conditions: vec![],
            },
            blocks: vec![],
            flows: Some(vec![]),
            notify_on_success: false,
        };
        let round_trip: AutomationDefinition =
            serde_json::from_str(&serde_json::to_string(&empty).unwrap()).unwrap();
        assert!(validate_definition(&round_trip).is_ok());
        assert!(round_trip.effective_flows().is_empty());
        let empty_run = run_definition(
            &round_trip,
            &sample_ctx(None),
            true,
            true,
            None,
            &MockExecutor,
            None,
            0,
        )
        .await;
        assert_eq!(empty_run.status, RunStatus::Skipped);
        assert!(empty_run.trace.is_empty());
        assert!(!empty_run.executed_any);
    }

    #[test]
    fn deserializes_legacy_and_system_notify_definitions() {
        let legacy_json = serde_json::json!({
            "format_version": 1,
            "trigger": { "type": "manual" },
            "blocks": [
                { "id": "b1", "type": "notify", "message": "hello", "tone": "info" }
            ]
        });
        let legacy: AutomationDefinition = serde_json::from_value(legacy_json).unwrap();
        assert!(!legacy.notify_on_success);
        match &legacy.blocks[0] {
            Block::Notify {
                title,
                message,
                channel,
                ..
            } => {
                assert!(title.is_empty());
                assert_eq!(message, "hello");
                assert_eq!(*channel, NotifyChannel::InApp);
            }
            _ => panic!("expected notify block"),
        }

        let system_json = serde_json::json!({
            "format_version": 1,
            "notify_on_success": true,
            "trigger": { "type": "vrchat.world_entered" },
            "blocks": [
                {
                    "id": "b2",
                    "type": "notify",
                    "title": "World {{world_name}}",
                    "message": "Members: {{member_count}}",
                    "tone": "success",
                    "channel": "both"
                }
            ]
        });
        let modern: AutomationDefinition = serde_json::from_value(system_json).unwrap();
        assert!(modern.notify_on_success);
        assert!(validate_definition(&modern).is_ok());
        match &modern.blocks[0] {
            Block::Notify { title, channel, .. } => {
                assert_eq!(title, "World {{world_name}}");
                assert_eq!(*channel, NotifyChannel::Both);
            }
            _ => panic!("expected notify block"),
        }
    }

    #[test]
    fn context_overrides_merge_all_fields_and_reject_unknown_keys() {
        let base = sample_ctx(Some("Base World"));

        // Default overrides preserve all base fields while updating trigger_type.
        let preserved =
            AutomationContextOverrides::default().apply_to(base.clone(), TriggerType::Manual);
        assert_eq!(preserved.trigger_type, TriggerType::Manual);
        assert_eq!(preserved.world_name, base.world_name);
        assert_eq!(preserved.member_names, base.member_names);
        assert_eq!(preserved.current_hour, base.current_hour);
        assert_eq!(preserved.day_of_week, base.day_of_week);

        // Deserializing all 21 override fields overrides every base field.
        let overrides: AutomationContextOverrides = serde_json::from_value(serde_json::json!({
            "trigger_type": "vrchat.world_left",
            "all_flows": false,
            "world_name": "Override World",
            "previous_world_name": "Prev World",
            "world_region": "eu",
            "instance_access": "invite",
            "member_names": ["Alice"],
            "muted": true,
            "member_count": 12,
            "active_member_count": 4,
            "world_duration_seconds": 900,
            "vrchat_running": false,
            "capture_running": false,
            "osc_enabled": false,
            "unitext_enabled": false,
            "vr_overlay_headset_visible": false,
            "vr_overlay_wrist_visible": true,
            "active_preset_id": "preset-1",
            "language_session_kind": "preset",
            "translation_mode": "manual",
            "last_detected_language": "en",
            "current_hour": 8,
            "day_of_week": "mon"
        }))
        .unwrap();
        assert_eq!(overrides.trigger_type, Some(TriggerType::VrchatWorldLeft));
        assert_eq!(overrides.all_flows, Some(false));

        let merged = overrides.apply_to(base, TriggerType::VrchatWorldLeft);
        assert_eq!(merged.trigger_type, TriggerType::VrchatWorldLeft);
        assert_eq!(merged.world_name.as_deref(), Some("Override World"));
        assert_eq!(merged.previous_world_name.as_deref(), Some("Prev World"));
        assert_eq!(merged.world_region.as_deref(), Some("eu"));
        assert_eq!(merged.instance_access.as_deref(), Some("invite"));
        assert_eq!(merged.member_names, vec!["Alice".to_owned()]);
        assert_eq!(merged.muted, Some(true));
        assert_eq!(merged.member_count, 12);
        assert_eq!(merged.active_member_count, 4);
        assert_eq!(merged.world_duration_seconds, 900);
        assert!(!merged.vrchat_running);
        assert!(!merged.capture_running);
        assert!(!merged.osc_enabled);
        assert!(!merged.unitext_enabled);
        assert!(!merged.vr_overlay_headset_visible);
        assert!(merged.vr_overlay_wrist_visible);
        assert_eq!(merged.active_preset_id.as_deref(), Some("preset-1"));
        assert_eq!(merged.language_session_kind, "preset");
        assert_eq!(merged.translation_mode, "manual");
        assert_eq!(merged.last_detected_language.as_deref(), Some("en"));
        assert_eq!(merged.current_hour, 8);
        assert_eq!(merged.day_of_week, "mon");

        // Unknown keys must be rejected by deny_unknown_fields.
        let err = serde_json::from_value::<AutomationContextOverrides>(serde_json::json!({
            "world_name": "JP",
            "bogus_override": true
        }))
        .unwrap_err();
        assert!(err.to_string().contains("unknown field"));
    }

    #[test]
    fn from_draft_builds_transient_rule() {
        let draft = AutomationInput {
            name: "Draft Rule".into(),
            icon: "globe".into(),
            color: "teal".into(),
            enabled: false,
            definition: AutomationDefinition {
                format_version: AUTOMATION_FORMAT_VERSION,
                trigger: TriggerConfig {
                    trigger_type: TriggerType::Manual,
                    cooldown_ms: 0,
                    stop_propagation_on_match: false,
                    combinator: ConditionCombinator::All,
                    conditions: vec![],
                },
                blocks: vec![],
                flows: None,
                notify_on_success: false,
            },
        };
        let rule = AutomationRule::from_draft("draft-1".into(), draft.clone());
        assert_eq!(rule.id, "draft-1");
        assert_eq!(rule.name, draft.name);
        assert_eq!(rule.icon, draft.icon);
        assert_eq!(rule.color, draft.color);
        assert_eq!(rule.enabled, draft.enabled);
        assert_eq!(rule.sort_order, 0);
        assert_eq!(rule.definition, draft.definition);
        assert!(rule.created_at.is_empty());
        assert!(rule.updated_at.is_empty());
    }
}
