pub(crate) mod engine;
pub(crate) mod eval;
pub(crate) mod types;

pub(crate) use engine::{
    AutomationRuntime, execute_rule, live_context, spawn_automation_engine, undo_last,
};
pub(crate) use types::{
    AutomationContext, AutomationDefinition, AutomationInput, AutomationRule, AutomationRunRecord,
    TriggerType, validate_input,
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
            muted: Some(false),
            member_count: 6,
            capture_running: true,
            osc_enabled: true,
            active_preset_id: None,
            current_hour: 21,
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
        };
        assert!(validate_definition(&def).is_ok());

        let hit = run_definition(&def, &sample_ctx(Some("jp tutorial")), true, &MockExecutor, None, 0).await;
        assert_eq!(hit.status, RunStatus::Succeeded);
        assert_eq!(hit.trace.len(), 2);
        assert_eq!(hit.trace[0].status, TraceStatus::Matched);
        assert_eq!(hit.trace[1].block_id, "b2");

        let miss = run_definition(&def, &sample_ctx(Some("Black Cat")), true, &MockExecutor, None, 0).await;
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
}
