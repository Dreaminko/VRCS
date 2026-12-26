use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use regex::RegexBuilder;
use tokio::sync::watch;

use super::types::{
    AutomationContext, AutomationDefinition, Block, BlockTrace, Condition, ConditionCombinator,
    ConditionField, ConditionOperator, ConditionValue, NotifyChannel, NotifyTone, RunStatus,
    TraceStatus,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmittedNotification {
    pub title: Option<String>,
    pub message: String,
    pub tone: NotifyTone,
    pub channel: NotifyChannel,
}

pub struct ActionOutcome {
    pub detail: String,
    pub mutated_runtime: bool,
    pub notification: Option<EmittedNotification>,
}

pub trait ActionExecutor: Send + Sync {
    fn execute<'a>(
        &'a self,
        block: &'a Block,
        ctx: &'a AutomationContext,
    ) -> Pin<Box<dyn Future<Output = Result<ActionOutcome, String>> + Send + 'a>>;
}

pub struct EvalOutcome {
    pub status: RunStatus,
    pub trace: Vec<BlockTrace>,
    pub error: Option<String>,
    pub stop_matching: bool,
    pub mutated_runtime: bool,
    pub executed_any: bool,
    pub notifications: Vec<EmittedNotification>,
}

fn format_hh_mm(time: jiff::civil::Time) -> String {
    format!("{:02}:{:02}", time.hour(), time.minute())
}

pub fn render_template(template: &str, ctx: &AutomationContext) -> String {
    let world = ctx.world_name.as_deref().unwrap_or("");
    let prev_world = ctx.previous_world_name.as_deref().unwrap_or("");
    let region = ctx.world_region.as_deref().unwrap_or("");
    let access = ctx.instance_access.as_deref().unwrap_or("");
    let last_lang = ctx.last_detected_language.as_deref().unwrap_or("");
    let muted = match ctx.muted {
        Some(true) => "true",
        Some(false) => "false",
        None => "unknown",
    };
    let current_time = format_hh_mm(jiff::ZonedDateTime::now().time());
    template
        .replace("{{world_name}}", world)
        .replace("{{previous_world_name}}", prev_world)
        .replace("{{world_region}}", region)
        .replace("{{instance_access}}", access)
        .replace("{{member_count}}", &ctx.member_count.to_string())
        .replace(
            "{{active_member_count}}",
            &ctx.active_member_count.to_string(),
        )
        .replace(
            "{{world_duration_seconds}}",
            &ctx.world_duration_seconds.to_string(),
        )
        .replace("{{last_detected_language}}", last_lang)
        .replace("{{muted}}", muted)
        .replace("{{time}}", &current_time)
}

pub fn evaluate_conditions(
    combinator: ConditionCombinator,
    conditions: &[Condition],
    ctx: &AutomationContext,
) -> Result<bool, String> {
    if conditions.is_empty() {
        return Ok(true);
    }
    match combinator {
        ConditionCombinator::All => {
            for condition in conditions {
                if !evaluate_condition(condition, ctx)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        ConditionCombinator::Any => {
            for condition in conditions {
                if evaluate_condition(condition, ctx)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
    }
}

pub fn evaluate_condition(cond: &Condition, ctx: &AutomationContext) -> Result<bool, String> {
    if cond.field == ConditionField::MemberNames {
        return evaluate_list_field(&ctx.member_names, cond);
    }
    let text_field = || -> Option<&str> {
        match cond.field {
            ConditionField::WorldName => ctx.world_name.as_deref(),
            ConditionField::PreviousWorldName => ctx.previous_world_name.as_deref(),
            ConditionField::WorldRegion => ctx.world_region.as_deref(),
            ConditionField::InstanceAccess => ctx.instance_access.as_deref(),
            ConditionField::ActivePresetId => ctx.active_preset_id.as_deref(),
            ConditionField::LanguageSessionKind => Some(ctx.language_session_kind.as_str()),
            ConditionField::TranslationMode => Some(ctx.translation_mode.as_str()),
            ConditionField::LastDetectedLanguage => ctx.last_detected_language.as_deref(),
            ConditionField::DayOfWeek => Some(ctx.day_of_week.as_str()),
            _ => None,
        }
    };
    let bool_field = || -> Option<bool> {
        match cond.field {
            ConditionField::Muted => ctx.muted,
            ConditionField::VrchatRunning => Some(ctx.vrchat_running),
            ConditionField::CaptureRunning => Some(ctx.capture_running),
            ConditionField::OscEnabled => Some(ctx.osc_enabled),
            ConditionField::UnitextEnabled => Some(ctx.unitext_enabled),
            ConditionField::VrOverlayHeadsetVisible => Some(ctx.vr_overlay_headset_visible),
            ConditionField::VrOverlayWristVisible => Some(ctx.vr_overlay_wrist_visible),
            _ => None,
        }
    };
    let num_field = || -> Option<f64> {
        match cond.field {
            ConditionField::MemberCount => Some(ctx.member_count as f64),
            ConditionField::ActiveMemberCount => Some(ctx.active_member_count as f64),
            ConditionField::WorldDurationSeconds => Some(ctx.world_duration_seconds as f64),
            ConditionField::CurrentHour => Some(ctx.current_hour as f64),
            _ => None,
        }
    };

    match cond.operator {
        ConditionOperator::IsTrue => Ok(bool_field() == Some(true)),
        ConditionOperator::IsFalse => Ok(bool_field() == Some(false)),
        ConditionOperator::IsEmpty => Ok(text_field().is_none_or(|s| s.trim().is_empty())),
        ConditionOperator::IsNotEmpty => Ok(text_field().is_some_and(|s| !s.trim().is_empty())),
        ConditionOperator::Contains
        | ConditionOperator::NotContains
        | ConditionOperator::StartsWith
        | ConditionOperator::EndsWith
        | ConditionOperator::Equals
        | ConditionOperator::NotEquals => {
            if let Some(lhs) = num_field()
                && let Some(rhs) = value_as_number(&cond.value)
            {
                let eq = (lhs - rhs).abs() < f64::EPSILON;
                return Ok(match cond.operator {
                    ConditionOperator::Equals => eq,
                    ConditionOperator::NotEquals => !eq,
                    _ => false,
                });
            }
            let lhs = text_field().unwrap_or("");
            let rhs = value_as_text(&cond.value);
            let (a, b) = normalize_pair(lhs, &rhs, cond.case_sensitive);
            Ok(match cond.operator {
                ConditionOperator::Contains => !b.is_empty() && a.contains(&b),
                ConditionOperator::NotContains => b.is_empty() || !a.contains(&b),
                ConditionOperator::StartsWith => !b.is_empty() && a.starts_with(&b),
                ConditionOperator::EndsWith => !b.is_empty() && a.ends_with(&b),
                ConditionOperator::Equals => a == b,
                ConditionOperator::NotEquals => a != b,
                _ => false,
            })
        }
        ConditionOperator::ContainsAny | ConditionOperator::NotContainsAny => {
            let lhs = text_field().unwrap_or("");
            let hay = normalize_one(lhs, cond.case_sensitive);
            let needles = value_as_list(&cond.value);
            let hit = needles.into_iter().any(|needle| {
                let n = needle.trim();
                !n.is_empty() && hay.contains(&normalize_one(n, cond.case_sensitive))
            });
            Ok(if cond.operator == ConditionOperator::ContainsAny {
                hit
            } else {
                !hit
            })
        }
        ConditionOperator::InList | ConditionOperator::NotInList => {
            let lhs = normalize_one(text_field().unwrap_or("").trim(), cond.case_sensitive);
            let items = value_as_list(&cond.value);
            let hit = !lhs.is_empty()
                && items
                    .into_iter()
                    .any(|item| normalize_one(item.trim(), cond.case_sensitive) == lhs);
            Ok(if cond.operator == ConditionOperator::InList {
                hit
            } else {
                !hit
            })
        }
        ConditionOperator::MatchesRegex => {
            let lhs = text_field().unwrap_or("");
            let pattern = value_as_text(&cond.value);
            let regex = RegexBuilder::new(&pattern)
                .case_insensitive(!cond.case_sensitive)
                .build()
                .map_err(|err| format!("Invalid regex pattern: {err}"))?;
            Ok(regex.is_match(lhs))
        }
        ConditionOperator::Gt
        | ConditionOperator::Gte
        | ConditionOperator::Lt
        | ConditionOperator::Lte => {
            let Some(lhs) = num_field() else {
                return Ok(false);
            };
            let Some(rhs) = value_as_number(&cond.value) else {
                return Ok(false);
            };
            Ok(match cond.operator {
                ConditionOperator::Gt => lhs > rhs,
                ConditionOperator::Gte => lhs >= rhs,
                ConditionOperator::Lt => lhs < rhs,
                ConditionOperator::Lte => lhs <= rhs,
                _ => false,
            })
        }
        ConditionOperator::Between => {
            let Some(lhs) = num_field() else {
                return Ok(false);
            };
            let Some((start, end)) = value_as_range(&cond.value) else {
                return Ok(false);
            };
            if cond.field == ConditionField::CurrentHour && start > end {
                // Support overnight hour ranges such as 22..6.
                Ok(lhs >= start || lhs <= end)
            } else {
                let (low, high) = if start <= end {
                    (start, end)
                } else {
                    (end, start)
                };
                Ok(lhs >= low && lhs <= high)
            }
        }
    }
}

fn evaluate_list_field(values: &[String], cond: &Condition) -> Result<bool, String> {
    match cond.operator {
        ConditionOperator::IsEmpty => Ok(values.is_empty()),
        ConditionOperator::IsNotEmpty => Ok(!values.is_empty()),
        ConditionOperator::Contains | ConditionOperator::NotContains => {
            let rhs = normalize_one(value_as_text(&cond.value).trim(), cond.case_sensitive);
            let hit = !rhs.is_empty()
                && values
                    .iter()
                    .any(|item| normalize_one(item, cond.case_sensitive).contains(&rhs));
            Ok(if cond.operator == ConditionOperator::Contains {
                hit
            } else {
                !hit
            })
        }
        ConditionOperator::ContainsAny | ConditionOperator::NotContainsAny => {
            let needles: Vec<String> = value_as_list(&cond.value)
                .into_iter()
                .map(|n| normalize_one(n.trim(), cond.case_sensitive))
                .filter(|n| !n.is_empty())
                .collect();
            let hit = values.iter().any(|item| {
                let hay = normalize_one(item, cond.case_sensitive);
                needles.iter().any(|n| hay.contains(n))
            });
            Ok(if cond.operator == ConditionOperator::ContainsAny {
                hit
            } else {
                !hit
            })
        }
        ConditionOperator::Equals | ConditionOperator::NotEquals => {
            let rhs = normalize_one(value_as_text(&cond.value).trim(), cond.case_sensitive);
            let hit = !rhs.is_empty()
                && values
                    .iter()
                    .any(|item| normalize_one(item.trim(), cond.case_sensitive) == rhs);
            Ok(if cond.operator == ConditionOperator::Equals {
                hit
            } else {
                !hit
            })
        }
        ConditionOperator::InList | ConditionOperator::NotInList => {
            let needles: Vec<String> = value_as_list(&cond.value)
                .into_iter()
                .map(|n| normalize_one(n.trim(), cond.case_sensitive))
                .filter(|n| !n.is_empty())
                .collect();
            let hit = values.iter().any(|item| {
                let hay = normalize_one(item.trim(), cond.case_sensitive);
                needles.contains(&hay)
            });
            Ok(if cond.operator == ConditionOperator::InList {
                hit
            } else {
                !hit
            })
        }
        ConditionOperator::MatchesRegex => {
            let pattern = value_as_text(&cond.value);
            let regex = RegexBuilder::new(&pattern)
                .case_insensitive(!cond.case_sensitive)
                .build()
                .map_err(|err| format!("Invalid regex pattern: {err}"))?;
            Ok(values.iter().any(|item| regex.is_match(item)))
        }
        _ => Ok(false),
    }
}

fn normalize_one(s: &str, case_sensitive: bool) -> String {
    if case_sensitive {
        s.to_owned()
    } else {
        s.to_lowercase()
    }
}

fn normalize_pair(a: &str, b: &str, case_sensitive: bool) -> (String, String) {
    (
        normalize_one(a, case_sensitive),
        normalize_one(b, case_sensitive),
    )
}

fn value_as_text(value: &ConditionValue) -> String {
    match value {
        ConditionValue::Text(s) => s.clone(),
        ConditionValue::Number(n) => n.to_string(),
        ConditionValue::Bool(b) => b.to_string(),
        ConditionValue::Range([a, b]) => format!("{a},{b}"),
        ConditionValue::List(items) => items.join(","),
        ConditionValue::Empty => String::new(),
    }
}

fn value_as_list(value: &ConditionValue) -> Vec<String> {
    match value {
        ConditionValue::List(items) => items.clone(),
        ConditionValue::Range([a, b]) => vec![a.to_string(), b.to_string()],
        ConditionValue::Text(s) => s
            .split([',', '，', '\n'])
            .map(|part| part.trim().to_owned())
            .filter(|part| !part.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn value_as_number(value: &ConditionValue) -> Option<f64> {
    match value {
        ConditionValue::Number(n) => Some(*n),
        ConditionValue::Text(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

fn value_as_range(value: &ConditionValue) -> Option<(f64, f64)> {
    match value {
        ConditionValue::Range([a, b]) if a.is_finite() && b.is_finite() => Some((*a, *b)),
        ConditionValue::List(items) if items.len() >= 2 => {
            let a = items[0].trim().parse::<f64>().ok()?;
            let b = items[1].trim().parse::<f64>().ok()?;
            (a.is_finite() && b.is_finite()).then_some((a, b))
        }
        ConditionValue::Text(s) => {
            let parts: Vec<&str> = s
                .split([',', '，', '-', '~', ' '])
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .collect();
            if parts.len() >= 2 {
                let a = parts[0].parse::<f64>().ok()?;
                let b = parts[1].parse::<f64>().ok()?;
                (a.is_finite() && b.is_finite()).then_some((a, b))
            } else {
                None
            }
        }
        _ => None,
    }
}

enum ControlFlow {
    Continue,
    Stop { stop_matching: bool },
    Cancelled,
}

#[allow(clippy::too_many_arguments)]
pub async fn run_definition(
    definition: &AutomationDefinition,
    ctx: &AutomationContext,
    dry_run: bool,
    match_all_flows: bool,
    only_flow_id: Option<&str>,
    executor: &dyn ActionExecutor,
    mut stale_rx: Option<watch::Receiver<u64>>,
    expected_gen: u64,
) -> EvalOutcome {
    let mut state = RunState {
        trace: Vec::new(),
        mutated_runtime: false,
        notifications: Vec::new(),
        executed_any: false,
    };

    let all_flows = definition.effective_flows();
    let has_explicit_manual = ctx.trigger_type == super::types::TriggerType::Manual
        && all_flows.iter().any(|flow| {
            !flow.disabled && flow.trigger.trigger_type == super::types::TriggerType::Manual
        });

    let mut stop_matching_any = false;

    for flow in &all_flows {
        if flow.disabled {
            continue;
        }
        if let Some(target_id) = only_flow_id
            && flow.id != target_id
        {
            continue;
        }
        let matches = only_flow_id.is_some()
            || match_all_flows
            || flow.trigger.trigger_type == ctx.trigger_type
            || (ctx.trigger_type == super::types::TriggerType::Manual && !has_explicit_manual);
        if !matches {
            continue;
        }

        if flow.trigger.trigger_type == super::types::TriggerType::ConditionMatched
            && flow.trigger.conditions.is_empty()
        {
            state.trace.push(BlockTrace {
                block_id: format!("trigger:{}", flow.id),
                block_type: "trigger".into(),
                status: TraceStatus::Skipped,
                detail: Some("empty".into()),
            });
            continue;
        }

        if !flow.trigger.conditions.is_empty() {
            let cond_matched =
                match evaluate_conditions(flow.trigger.combinator, &flow.trigger.conditions, ctx) {
                    Ok(val) => val,
                    Err(error) => {
                        return EvalOutcome {
                            status: RunStatus::Failed,
                            trace: state.trace,
                            error: Some(error),
                            stop_matching: false,
                            mutated_runtime: state.mutated_runtime,
                            executed_any: state.executed_any,
                            notifications: state.notifications,
                        };
                    }
                };
            state.trace.push(BlockTrace {
                block_id: format!("trigger:{}", flow.id),
                block_type: "trigger".into(),
                status: if cond_matched {
                    TraceStatus::Matched
                } else {
                    TraceStatus::Skipped
                },
                detail: None,
            });
            if !cond_matched {
                continue;
            }
        }

        let before_executed = state.executed_any;
        match run_blocks(
            &flow.blocks,
            ctx,
            dry_run,
            executor,
            &mut stale_rx,
            expected_gen,
            &mut state,
        )
        .await
        {
            Ok(ControlFlow::Continue) => {
                let flow_executed = state.executed_any && !before_executed || state.executed_any;
                if flow.trigger.stop_propagation_on_match && flow_executed {
                    stop_matching_any = true;
                    break;
                }
            }
            Ok(ControlFlow::Stop { stop_matching }) => {
                if stop_matching || (flow.trigger.stop_propagation_on_match && state.executed_any) {
                    stop_matching_any = true;
                    break;
                }
            }
            Ok(ControlFlow::Cancelled) => {
                return EvalOutcome {
                    status: RunStatus::Cancelled,
                    trace: state.trace,
                    error: Some("Cancelled by a newer trigger event".into()),
                    stop_matching: false,
                    mutated_runtime: state.mutated_runtime,
                    executed_any: state.executed_any,
                    notifications: state.notifications,
                };
            }
            Err(error) => {
                return EvalOutcome {
                    status: RunStatus::Failed,
                    trace: state.trace,
                    error: Some(error),
                    stop_matching: false,
                    mutated_runtime: state.mutated_runtime,
                    executed_any: state.executed_any,
                    notifications: state.notifications,
                };
            }
        }
    }

    EvalOutcome {
        status: if state.executed_any || !state.trace.is_empty() {
            RunStatus::Succeeded
        } else {
            RunStatus::Skipped
        },
        trace: state.trace,
        error: None,
        stop_matching: stop_matching_any,
        mutated_runtime: state.mutated_runtime,
        executed_any: state.executed_any,
        notifications: state.notifications,
    }
}

struct RunState {
    trace: Vec<BlockTrace>,
    mutated_runtime: bool,
    notifications: Vec<EmittedNotification>,
    executed_any: bool,
}

fn run_blocks<'a>(
    blocks: &'a [Block],
    ctx: &'a AutomationContext,
    dry_run: bool,
    executor: &'a dyn ActionExecutor,
    stale_rx: &'a mut Option<watch::Receiver<u64>>,
    expected_gen: u64,
    state: &'a mut RunState,
) -> Pin<Box<dyn Future<Output = Result<ControlFlow, String>> + Send + 'a>> {
    Box::pin(async move {
        for block in blocks {
            if let Some(rx) = stale_rx.as_ref()
                && *rx.borrow() != expected_gen
            {
                return Ok(ControlFlow::Cancelled);
            }

            if block.disabled() {
                state.trace.push(BlockTrace {
                    block_id: block.id().into(),
                    block_type: block.block_type().into(),
                    status: TraceStatus::Disabled,
                    detail: None,
                });
                continue;
            }

            match block {
                Block::IfElse {
                    id,
                    combinator,
                    conditions,
                    then_blocks,
                    else_blocks,
                    ..
                } => {
                    let matched = evaluate_conditions(*combinator, conditions, ctx)?;
                    state.trace.push(BlockTrace {
                        block_id: id.clone(),
                        block_type: "if_else".into(),
                        status: if matched {
                            TraceStatus::Matched
                        } else {
                            TraceStatus::Skipped
                        },
                        detail: Some(if matched {
                            "then".into()
                        } else {
                            "else".into()
                        }),
                    });
                    let branch = if matched { then_blocks } else { else_blocks };
                    let flow = run_blocks(
                        branch,
                        ctx,
                        dry_run,
                        executor,
                        stale_rx,
                        expected_gen,
                        state,
                    )
                    .await?;
                    if !matches!(flow, ControlFlow::Continue) {
                        return Ok(flow);
                    }
                }
                Block::Wait { id, seconds, .. } => {
                    if dry_run {
                        state.trace.push(BlockTrace {
                            block_id: id.clone(),
                            block_type: "wait".into(),
                            status: TraceStatus::Executed,
                            detail: Some(format!("Simulated wait {seconds:.1}s")),
                        });
                    } else {
                        let duration = Duration::from_secs_f64(*seconds);
                        if let Some(rx) = stale_rx.as_mut() {
                            let cancelled = tokio::select! {
                                _ = tokio::time::sleep(duration) => *rx.borrow() != expected_gen,
                                _ = rx.changed() => *rx.borrow() != expected_gen,
                            };
                            if cancelled {
                                state.trace.push(BlockTrace {
                                    block_id: id.clone(),
                                    block_type: "wait".into(),
                                    status: TraceStatus::Stopped,
                                    detail: Some("Cancelled during wait".into()),
                                });
                                return Ok(ControlFlow::Cancelled);
                            }
                        } else {
                            tokio::time::sleep(duration).await;
                        }
                        state.trace.push(BlockTrace {
                            block_id: id.clone(),
                            block_type: "wait".into(),
                            status: TraceStatus::Executed,
                            detail: Some(format!("Waited {seconds:.1}s")),
                        });
                    }
                }
                Block::Stop {
                    id, stop_matching, ..
                } => {
                    state.trace.push(BlockTrace {
                        block_id: id.clone(),
                        block_type: "stop".into(),
                        status: TraceStatus::Stopped,
                        detail: None,
                    });
                    return Ok(ControlFlow::Stop {
                        stop_matching: *stop_matching,
                    });
                }
                action => match executor.execute(action, ctx).await {
                    Ok(outcome) => {
                        state.executed_any = true;
                        state.mutated_runtime |= outcome.mutated_runtime;
                        if let Some(notification) = outcome.notification {
                            state.notifications.push(notification);
                        }
                        state.trace.push(BlockTrace {
                            block_id: action.id().into(),
                            block_type: action.block_type().into(),
                            status: TraceStatus::Executed,
                            detail: Some(outcome.detail),
                        });
                    }
                    Err(err) => {
                        state.trace.push(BlockTrace {
                            block_id: action.id().into(),
                            block_type: action.block_type().into(),
                            status: TraceStatus::Failed,
                            detail: Some(err.clone()),
                        });
                        return Err(err);
                    }
                },
            }
        }
        Ok(ControlFlow::Continue)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::types::TriggerType;

    #[test]
    fn format_hh_mm_zero_pads_hours_and_minutes() {
        assert_eq!(format_hh_mm(jiff::civil::time(0, 5, 59, 0)), "00:05");
        assert_eq!(format_hh_mm(jiff::civil::time(9, 30, 0, 0)), "09:30");
        assert_eq!(format_hh_mm(jiff::civil::time(23, 59, 0, 0)), "23:59");
    }

    #[test]
    fn render_template_formats_time_placeholder_as_hh_mm() {
        let ctx = AutomationContext {
            trigger_type: TriggerType::Manual,
            world_name: Some("Test World".into()),
            previous_world_name: None,
            world_region: None,
            instance_access: None,
            member_names: Vec::new(),
            muted: Some(false),
            member_count: 1,
            active_member_count: 1,
            world_duration_seconds: 0,
            vrchat_running: true,
            capture_running: false,
            osc_enabled: false,
            unitext_enabled: false,
            vr_overlay_headset_visible: false,
            vr_overlay_wrist_visible: false,
            active_preset_id: None,
            language_session_kind: "global".into(),
            translation_mode: "disabled".into(),
            last_detected_language: None,
            current_hour: 12,
            day_of_week: "mon".into(),
        };
        let rendered = render_template("World={{world_name}} Time={{time}}", &ctx);
        let time = rendered
            .strip_prefix("World=Test World Time=")
            .expect("prefix matches");
        assert_eq!(time.len(), 5, "expected HH:MM, got {time}");
        let (hh, mm) = time.split_once(':').expect("HH:MM separator");
        assert!(hh.parse::<u8>().is_ok_and(|h| h < 24));
        assert!(mm.parse::<u8>().is_ok_and(|m| m < 60));
    }
}
