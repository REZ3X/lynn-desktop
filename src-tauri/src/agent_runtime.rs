//! Provider-independent task execution. Connectors retain authority over desktop effects.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

pub const MAX_MODEL_CALLS: usize = 20;
pub const MAX_TOOL_CALLS: usize = 30;
pub const MAX_ACTIVE_TIME: Duration = Duration::from_secs(600);
const MAX_OBSERVATION_BYTES: usize = 12_000;
fn model_budget() -> usize {
    MAX_MODEL_CALLS
}
fn tool_budget() -> usize {
    MAX_TOOL_CALLS
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Running,
    WaitingForApproval,
    WaitingForInput,
    Paused,
    Succeeded,
    Partial,
    Failed,
    Cancelled,
    Interrupted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Verified,
    Unverified,
    Denied,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Observation {
    pub effect: Effect,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub data: Value,
}

impl Observation {
    pub fn verified(summary: impl Into<String>) -> Self {
        Self {
            effect: Effect::Verified,
            summary: summary.into(),
            data: Value::Null,
        }
    }

    pub fn failed(summary: impl Into<String>) -> Self {
        Self {
            effect: Effect::Failed,
            summary: summary.into(),
            data: Value::Null,
        }
    }

    pub fn denied(summary: impl Into<String>) -> Self {
        Self {
            effect: Effect::Denied,
            summary: summary.into(),
            data: Value::Null,
        }
    }

    pub fn unverified(summary: impl Into<String>) -> Self {
        Self {
            effect: Effect::Unverified,
            summary: summary.into(),
            data: Value::Null,
        }
    }

    fn bounded(mut self) -> Self {
        if self.summary.len() > MAX_OBSERVATION_BYTES {
            let end = self.summary.floor_char_boundary(MAX_OBSERVATION_BYTES);
            self.summary.truncate(end);
        }
        if self.data.to_string().len() > MAX_OBSERVATION_BYTES {
            self.data = Value::Null;
        }
        self
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Step {
    pub id: u32,
    pub description: String,
    pub expected_result: String,
    pub dependencies: Vec<u32>,
    pub state: StepStatus,
    pub evidence: Option<u32>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Pending,
    Running,
    Completed,
    Blocked,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanItem {
    description: String,
    expected_result: String,
    after: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub id: u32,
    pub tool: String,
    pub label: String,
    #[serde(default)]
    pub fingerprint: String,
    #[serde(default)]
    pub dispatched: bool,
    pub observation: Option<Observation>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub turn: i64,
    pub objective: String,
    pub status: Status,
    pub plan: Vec<Step>,
    #[serde(default)]
    pub plan_changes: Vec<String>,
    pub records: Vec<Record>,
    pub model_calls: usize,
    pub tool_calls: usize,
    #[serde(default)]
    pub approval_wait_ms: u64,
    #[serde(default = "model_budget")]
    pub model_budget: usize,
    #[serde(default = "tool_budget")]
    pub tool_budget: usize,
    pub message: String,
    pub approval: Option<Approval>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Approval {
    pub id: String,
    pub label: String,
}

impl Run {
    pub fn new(turn: i64, objective: String) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            turn,
            objective,
            status: Status::Running,
            plan: Vec::new(),
            plan_changes: Vec::new(),
            records: Vec::new(),
            model_calls: 0,
            tool_calls: 0,
            approval_wait_ms: 0,
            model_budget: MAX_MODEL_CALLS,
            tool_budget: MAX_TOOL_CALLS,
            message: String::new(),
            approval: None,
        }
    }

    pub fn terminal(&mut self, status: Status, message: impl Into<String>) {
        self.status = status;
        self.approval = None;
        self.message = message.into();
    }

    pub fn context(&self) -> String {
        let records=self.records.iter().enumerate().map(|(index,record)| {
            let observation=record.observation.as_ref().map(|result| {
                let limit=600.min(result.summary.len());
                let end=result.summary.floor_char_boundary(limit);
                let data=if index + 3 >= self.records.len() {result.data.clone()} else {Value::Null};
                json!({"effect":result.effect,"summary": &result.summary[..end], "data":data})
            });
            json!({"evidence_id":record.id,"tool":record.tool,"label":record.label,"dispatched":record.dispatched,"observation":observation})
        }).collect::<Vec<_>>();
        json!({"objective":self.objective,"plan":self.plan,"records":records,"model_calls":self.model_calls,
            "tool_calls":self.tool_calls,"model_budget":self.model_budget,"tool_budget":self.tool_budget}).to_string()
    }

    pub fn report(&self) -> String {
        let label = match self.status {
            Status::Succeeded => "Task completed.",
            Status::Partial => "Task partially completed.",
            Status::WaitingForInput => "Task needs your input.",
            Status::Paused => "Task paused.",
            Status::Cancelled => "Task stopped.",
            Status::Interrupted => "Task interrupted.",
            Status::Failed => "Task failed.",
            _ => "Task is active.",
        };
        let mut lines = vec![format!("{label} {}", self.message)];
        for record in &self.records {
            if let Some(result) = &record.observation {
                lines.push(format!("• {}", result.summary));
            } else {
                lines.push(format!("• {} — outcome unverified.", record.label));
            }
        }
        lines.join("\n")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tool {
    Plan,
    CompleteStep,
    Finish,
    SearchYoutube,
    PlayYoutube,
    FindWindows,
    InspectWindow,
    ClickWindow,
    LaunchApp,
    MediaStatus,
    MediaControl,
    FocusTab,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Plan {
        steps: Vec<PlanItem>,
        reason: String,
    },
    CompleteStep {
        step: u32,
        evidence: u32,
    },
    Finish {
        summary: String,
        status: FinishStatus,
    },
    SearchYoutube {
        query: String,
    },
    PlayYoutube {
        video_id: String,
    },
    FindWindows {
        query: String,
    },
    InspectWindow {
        window: String,
    },
    ClickWindow {
        window: String,
        control: String,
    },
    LaunchApp {
        app: String,
    },
    MediaStatus {
        target: String,
    },
    MediaControl {
        target: String,
        operation: String,
    },
    FocusTab {
        title: String,
    },
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinishStatus {
    Completed,
    Partial,
    Blocked,
}

impl Action {
    fn changes_state(&self) -> bool {
        matches!(
            self,
            Self::PlayYoutube { .. }
                | Self::ClickWindow { .. }
                | Self::LaunchApp { .. }
                | Self::MediaControl { .. }
                | Self::FocusTab { .. }
        )
    }

    pub fn label(&self) -> String {
        match self {
            Self::Plan { .. } => "Update task plan".into(),
            Self::CompleteStep { .. } => "Verify plan step".into(),
            Self::Finish { .. } => "Finish task".into(),
            Self::SearchYoutube { query } => format!("Search YouTube for {query}"),
            Self::PlayYoutube { video_id } => format!("Play YouTube video {video_id}"),
            Self::FindWindows { query } => format!("Find windows matching {query}"),
            Self::InspectWindow { window } => format!("Inspect controls in {window}"),
            Self::ClickWindow { window, control } => format!("Click {control} in {window}"),
            Self::LaunchApp { app } => format!("Open {app}"),
            Self::MediaStatus { target } => format!("Read media status for {target}"),
            Self::MediaControl { target, operation } => format!("{operation} playback in {target}"),
            Self::FocusTab { title } => format!("Switch to browser tab {title}"),
        }
    }
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::CompleteStep => "complete_step",
            Self::Finish => "finish",
            Self::SearchYoutube => "search_youtube",
            Self::PlayYoutube => "play_youtube",
            Self::FindWindows => "find_windows",
            Self::InspectWindow => "inspect_window",
            Self::ClickWindow => "click_window",
            Self::LaunchApp => "launch_app",
            Self::MediaStatus => "media_status",
            Self::MediaControl => "media_control",
            Self::FocusTab => "focus_tab",
        }
    }

    pub fn definition(self) -> Value {
        let string = |description: &str| json!({"type":"string","description":description});
        let (description, properties) = match self {
            Self::Plan => ("Create or revise the visible plan. Keep completed step descriptions and order dependencies before dependent steps.",
                json!({"steps":{"type":"array","items":{"type":"object","properties":{
                    "description":{"type":"string"},"expected_result":{"type":"string"},"after":{"type":"array","items":{"type":"string"}}},
                    "required":["description","expected_result","after"],"additionalProperties":false}},
                    "reason":string("Why the plan was created or changed.")})),
            Self::CompleteStep => ("Mark a plan step complete using the ID of a verified tool observation.",
                json!({"step":{"type":"integer"},"evidence":{"type":"integer"}})),
            Self::Finish => ("Finish when the objective is verified, or report a partial outcome or blocker.",
                json!({"summary":string("Plain-language result or blocker, supported by the observations."),"status":{"type":"string","enum":["completed","partial","blocked"]}})),
            Self::SearchYoutube => ("Search YouTube through connected Playwright and return observed candidate titles and video IDs.",
                json!({"query":string("Search terms for the user's objective.")})),
            Self::PlayYoutube => ("Open an observed YouTube video and verify playback.",
                json!({"video_id":string("An 11-character video ID from an observed search result or the user's link.")})),
            Self::FindWindows => ("Discover currently visible native windows by application or title.",
                json!({"query":string("Application or window title.")})),
            Self::InspectWindow => ("Inspect a particular native window after user approval.",
                json!({"window":string("Exact observed window title or requested application.")})),
            Self::ClickWindow => ("Click a named accessible control in an approved native window.",
                json!({"window":string("Exact window title."),"control":string("Observed accessible control label.")})),
            Self::LaunchApp => ("Open an installed application identified by name, with user approval; verify its window.",
                json!({"app":string("Application name, without arguments or executable path.")})),
            Self::MediaStatus => ("Read the current native media playback status.",
                json!({"target":string("Exact player name, or empty for current player.")})),
            Self::MediaControl => ("Control an identified native media player after approval.",
                json!({"target":string("Exact observed player name."),"operation":{"type":"string","enum":["pause","resume","next","previous"]}})),
            Self::FocusTab => ("Focus a matching entertainment tab after approval.",
                json!({"title":string("Exact title or service name.")})),
        };
        let required = properties.as_object().unwrap().keys().collect::<Vec<_>>();
        json!({"type":"function","name":self.name(),"description":description,"strict":true,
            "parameters":{"type":"object","properties":properties,"required":required,"additionalProperties":false}})
    }
}

pub struct Registry {
    tools: Vec<Tool>,
}

impl Registry {
    pub fn new(available: impl IntoIterator<Item = Tool>) -> Self {
        let mut tools = vec![Tool::Plan, Tool::CompleteStep, Tool::Finish];
        for tool in available {
            if !tools.contains(&tool) {
                tools.push(tool);
            }
        }
        Self { tools }
    }

    pub fn definitions(&self) -> Vec<Value> {
        self.tools.iter().map(|tool| tool.definition()).collect()
    }

    fn resolve(&self, call: &Call) -> Result<Action, String> {
        if !self.tools.iter().any(|tool| tool.name() == call.name) {
            return Err("That tool is unavailable in this task.".into());
        }
        let mut args = call
            .arguments
            .as_object()
            .cloned()
            .ok_or("Expected an object of tool arguments.")?;
        if args.contains_key("tool") || call.arguments.to_string().len() > 4_096 {
            return Err("Invalid tool arguments.".into());
        }
        args.insert("tool".into(), json!(call.name));
        let action: Action = serde_json::from_value(Value::Object(args))
            .map_err(|_| "The tool arguments did not match its schema.")?;
        let valid_text = |value: &str, max: usize| {
            !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control)
        };
        let valid = match &action {
            Action::Plan { steps, reason } => {
                !steps.is_empty()
                    && steps.len() <= 12
                    && valid_text(reason, 320)
                    && steps.iter().all(|step| {
                        valid_text(&step.description, 240)
                            && valid_text(&step.expected_result, 240)
                            && step.after.len() <= 12
                            && step.after.iter().all(|name| valid_text(name, 240))
                    })
            }
            Action::Finish { summary, .. } => !summary.trim().is_empty() && summary.len() <= 2_000,
            Action::SearchYoutube { query } => valid_text(query, 240),
            Action::PlayYoutube { video_id } => {
                video_id.len() == 11
                    && video_id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            }
            Action::FindWindows { query } => valid_text(query, 120),
            Action::InspectWindow { window } => valid_text(window, 120),
            Action::ClickWindow { window, control } => {
                valid_text(window, 120) && valid_text(control, 100)
            }
            Action::LaunchApp { app } => {
                valid_text(app, 80)
                    && app
                        .chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
            }
            Action::MediaStatus { target } => target.is_empty() || valid_text(target, 120),
            Action::MediaControl { target, operation } => {
                valid_text(target, 120)
                    && matches!(operation.as_str(), "pause" | "resume" | "next" | "previous")
            }
            Action::FocusTab { title } => valid_text(title, 120),
            Action::CompleteStep { .. } => true,
        };
        valid
            .then_some(action)
            .ok_or_else(|| "The tool arguments were outside supported limits.".into())
    }
}

#[derive(Clone, Debug)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub arguments: Value,
    // Preserve the provider's completed function-call item, including opaque metadata.
    pub wire: Value,
}

pub enum ModelStep {
    Call(Call),
    Final(String),
}

pub struct Exchange {
    pub call: Call,
    pub result: Observation,
    pub record_id: Option<u32>,
}

fn revise_plan(run: &mut Run, steps: Vec<PlanItem>, reason: String) -> Observation {
    let mut known = HashMap::new();
    let mut next_id = run
        .plan
        .iter()
        .map(|step| step.id)
        .max()
        .unwrap_or_default()
        + 1;
    let mut plan = Vec::new();
    for step in run
        .plan
        .iter()
        .filter(|step| step.state == StepStatus::Completed)
    {
        known.insert(step.description.clone(), step.id);
        plan.push(step.clone());
    }
    let mut names = HashSet::new();
    for item in steps {
        if !names.insert(item.description.clone()) {
            return Observation::failed("Plan step descriptions must be unique.");
        }
        if known.contains_key(&item.description) {
            continue;
        }
        let Some(dependencies) = item
            .after
            .iter()
            .map(|name| known.get(name).copied())
            .collect::<Option<Vec<_>>>()
        else {
            return Observation::failed(
                "Order each plan dependency before the step that needs it.",
            );
        };
        let id = run
            .plan
            .iter()
            .find(|step| step.description == item.description)
            .map(|step| step.id)
            .unwrap_or_else(|| {
                let id = next_id;
                next_id += 1;
                id
            });
        known.insert(item.description.clone(), id);
        plan.push(Step {
            id,
            description: item.description,
            expected_result: item.expected_result,
            dependencies,
            state: StepStatus::Pending,
            evidence: None,
        });
    }
    run.plan = plan;
    run.plan_changes.push(reason);
    Observation {
        effect: Effect::Verified,
        summary: "Plan updated.".into(),
        data: json!(run.plan),
    }
}

pub fn execute(
    run: &mut Run,
    registry: &Registry,
    allowed: impl Fn() -> bool,
    mut model: impl FnMut(&Run, Option<Exchange>) -> Result<ModelStep, String>,
    mut handler: impl FnMut(
        &Action,
        &mut Run,
        &mut dyn FnMut(&Run) -> Result<(), String>,
    ) -> Observation,
    mut save: impl FnMut(&Run) -> Result<(), String>,
) -> Result<(), String> {
    let start = Instant::now();
    let initial_approval_wait = run.approval_wait_ms;
    let mut previous = None;
    let mut seen_ids = HashSet::new();
    let mut failures = HashMap::<String, usize>::new();
    // Recover reservations that never reached dispatch without repeating an effect.
    for record in &mut run.records {
        if record.observation.is_none() && !record.dispatched {
            record.observation = Some(Observation::denied(
                "The task ended before this action was dispatched.",
            ));
        }
    }
    // Any persisted in-flight action must be reconciled before another effect can start.
    if run
        .records
        .iter()
        .any(|record| record.observation.is_none())
    {
        run.terminal(Status::Interrupted, "A previous action may have reached its target. Check its current state before continuing.");
        return save(run);
    }
    run.status = Status::Running;
    save(run)?;
    loop {
        if !allowed() {
            run.terminal(Status::Cancelled, "This task was stopped.");
            break;
        }
        if run.model_calls >= run.model_budget
            || run.tool_calls >= run.tool_budget
            || start.elapsed().saturating_sub(Duration::from_millis(
                run.approval_wait_ms.saturating_sub(initial_approval_wait),
            )) >= MAX_ACTIVE_TIME
        {
            run.terminal(Status::Paused, "Lynn reached this task’s execution limit. Review the recorded results before continuing.");
            break;
        }
        run.model_calls += 1;
        save(run)?;
        let step = match model(run, previous.take()) {
            Ok(step) => step,
            Err(error) => {
                run.terminal(
                    if allowed() {
                        Status::Paused
                    } else {
                        Status::Cancelled
                    },
                    error,
                );
                break;
            }
        };
        if !allowed() {
            run.terminal(Status::Cancelled, "This task was stopped.");
            break;
        }
        let call = match step {
            ModelStep::Final(text) => {
                run.terminal(Status::WaitingForInput, text);
                break;
            }
            ModelStep::Call(call) => call,
        };
        if call.id.is_empty() || call.id.len() > 256 || !seen_ids.insert(call.id.clone()) {
            run.terminal(
                Status::Failed,
                "The provider returned a duplicate or incomplete tool-call identifier.",
            );
            break;
        }
        run.tool_calls += 1;
        let fingerprint = format!("{}:{}", call.name, call.arguments);
        if failures.get(&fingerprint).copied().unwrap_or_default() >= 2 {
            run.terminal(
                Status::Paused,
                "The same tool request failed twice. Lynn paused to avoid repeating it.",
            );
            break;
        }
        let mut record_id = None;
        let result = match registry.resolve(&call) {
            Err(error) => Observation::failed(error),
            Ok(Action::Plan { steps, reason }) => revise_plan(run, steps, reason),
            Ok(Action::CompleteStep { step, evidence }) => {
                let verified = run.records.iter().any(|record| {
                    record.id == evidence
                        && record
                            .observation
                            .as_ref()
                            .is_some_and(|result| result.effect == Effect::Verified)
                });
                let dependencies_done =
                    run.plan
                        .iter()
                        .find(|item| item.id == step)
                        .is_some_and(|item| {
                            item.dependencies.iter().all(|id| {
                                run.plan.iter().any(|dependency| {
                                    dependency.id == *id && dependency.evidence.is_some()
                                })
                            })
                        });
                match run.plan.iter_mut().find(|item| item.id == step) {
                    Some(item) if verified && dependencies_done => {
                        item.evidence = Some(evidence);
                        item.state = StepStatus::Completed;
                        Observation::verified("Plan step marked complete.")
                    }
                    _ => Observation::failed(
                        "Choose an existing step and the ID of a verified tool observation.",
                    ),
                }
            }
            Ok(Action::Finish { summary, status }) => {
                let verified = run.records.iter().any(|record| {
                    record
                        .observation
                        .as_ref()
                        .is_some_and(|result| result.effect == Effect::Verified)
                });
                let complete = run.plan.iter().all(|step| step.evidence.is_some());
                let status = match status {
                    FinishStatus::Completed if verified && complete => Status::Succeeded,
                    FinishStatus::Completed | FinishStatus::Partial => Status::Partial,
                    FinishStatus::Blocked => Status::WaitingForInput,
                };
                run.terminal(status, summary);
                break;
            }
            Ok(action)
                if action.changes_state()
                    && run.records.iter().any(|record| {
                        record.fingerprint == fingerprint
                            && record.observation.as_ref().is_some_and(|result| {
                                matches!(result.effect, Effect::Verified | Effect::Unverified)
                            })
                    }) =>
            {
                let record = run
                    .records
                    .iter()
                    .rev()
                    .find(|record| {
                        record.fingerprint == fingerprint
                            && record.observation.as_ref().is_some_and(|result| {
                                matches!(result.effect, Effect::Verified | Effect::Unverified)
                            })
                    })
                    .unwrap();
                record_id = Some(record.id);
                record.observation.clone().unwrap()
            }
            Ok(action) => {
                let current_step = run
                    .plan
                    .iter()
                    .find(|step| {
                        step.state != StepStatus::Completed
                            && step.dependencies.iter().all(|id| {
                                run.plan.iter().any(|dependency| {
                                    dependency.id == *id && dependency.evidence.is_some()
                                })
                            })
                    })
                    .map(|step| step.id);
                if let Some(step) = run
                    .plan
                    .iter_mut()
                    .find(|step| Some(step.id) == current_step)
                {
                    step.state = StepStatus::Running;
                }
                let id = run.records.last().map_or(1, |record| record.id + 1);
                record_id = Some(id);
                run.records.push(Record {
                    id,
                    tool: call.name.clone(),
                    label: action.label(),
                    fingerprint: fingerprint.clone(),
                    dispatched: false,
                    observation: None,
                });
                save(run)?; // Claim before any connector or OS effect.
                let result = if allowed() {
                    handler(&action, run, &mut save).bounded()
                } else {
                    Observation::denied("The task was cancelled before dispatch.")
                };
                run.records.last_mut().expect("claimed record").observation = Some(result.clone());
                if result.effect != Effect::Verified {
                    if let Some(step) = run
                        .plan
                        .iter_mut()
                        .find(|step| Some(step.id) == current_step)
                    {
                        step.state = StepStatus::Blocked;
                    }
                }
                result
            }
        };
        if result.effect == Effect::Denied {
            failures.insert(fingerprint, 2);
        } else if result.effect != Effect::Verified {
            *failures.entry(fingerprint).or_default() += 1;
        }
        save(run)?;
        previous = Some(Exchange {
            call,
            result,
            record_id,
        });
    }
    save(run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resumed_task_reuses_effects_and_preserves_plan_evidence_in_context() {
        let mut run = Run::new(1, "Open Blender once".into());
        let registry = Registry::new([Tool::LaunchApp]);
        let args = json!({"app":"Blender"});
        let mut effects = 0;
        let mut n = 0;
        execute(
            &mut run,
            &registry,
            || true,
            |_, _| {
                n += 1;
                Ok(if n == 1 {
                    call(n, "launch_app", args.clone())
                } else {
                    call(n, "finish", json!({"summary":"Opened","status":"partial"}))
                })
            },
            |_, _, _| {
                effects += 1;
                Observation::verified("Blender is open")
            },
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(effects, 1);
        let mut n = 0;
        execute(
            &mut run,
            &registry,
            || true,
            |_, previous| {
                n += 1;
                if n == 2 {
                    assert_eq!(previous.unwrap().record_id, Some(1));
                }
                Ok(if n == 1 {
                    call(n, "launch_app", args.clone())
                } else {
                    call(
                        n,
                        "finish",
                        json!({"summary":"Opened","status":"completed"}),
                    )
                })
            },
            |_, _, _| panic!("must reuse recorded action"),
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(run.status, Status::Succeeded);
        assert_eq!(run.records.len(), 1);
        assert!(run.context().contains("Blender is open"));
        assert!(run.context().contains("evidence_id"));
    }

    use std::cell::RefCell;

    fn call(id: usize, name: &str, arguments: Value) -> ModelStep {
        ModelStep::Call(Call {
            id: id.to_string(),
            name: name.into(),
            arguments,
            wire: json!({"id":id}),
        })
    }

    #[test]
    fn loops_on_observations_after_unexpected_result_and_requires_evidence() {
        let registry = Registry::new([Tool::SearchYoutube, Tool::PlayYoutube, Tool::FindWindows]);
        let mut run = Run::new(1, "Find a video and an application".into());
        let journal = RefCell::new(Vec::new());
        let mut n = 0;
        execute(
            &mut run,
            &registry,
            || true,
            |_, previous| {
                n += 1;
                Ok(match n {
                    1 => call(
                        n,
                        "plan",
                        json!({"reason":"Two independent outcomes","steps":[{"description":"Find a video","expected_result":"Playback verified","after":[]},{"description":"Find application","expected_result":"Window observed","after":[]}]}),
                    ),
                    2 => call(n, "search_youtube", json!({"query":"tutorial"})),
                    3 => {
                        assert_eq!(previous.unwrap().result.effect, Effect::Failed);
                        call(n, "search_youtube", json!({"query":"beginner tutorial"}))
                    }
                    4 => {
                        assert_eq!(previous.unwrap().result.data["video_id"], "abcdefghijk");
                        call(n, "play_youtube", json!({"video_id":"abcdefghijk"}))
                    }
                    5 => call(n, "complete_step", json!({"step":1,"evidence":3})),
                    6 => call(n, "find_windows", json!({"query":"Blender"})),
                    7 => call(n, "complete_step", json!({"step":2,"evidence":4})),
                    _ => call(
                        n,
                        "finish",
                        json!({"summary":"Found and verified both.","status":"completed"}),
                    ),
                })
            },
            |action, _, _| match action {
                Action::SearchYoutube { query } if query == "tutorial" => {
                    Observation::failed("No matching result")
                }
                Action::SearchYoutube { .. } => Observation {
                    effect: Effect::Verified,
                    summary: "Found candidate".into(),
                    data: json!({"video_id":"abcdefghijk"}),
                },
                _ => Observation::verified("Observed outcome"),
            },
            |run| {
                journal.borrow_mut().push(run.clone());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(run.status, Status::Succeeded);
        assert_eq!(run.records.len(), 4);
        assert!(journal.borrow().iter().any(|run| run
            .records
            .last()
            .is_some_and(|record| record.observation.is_none())));
    }

    #[test]
    fn unknown_and_duplicate_calls_cannot_execute_and_cancel_stops_next_effect() {
        let mut run = Run::new(1, "Test".into());
        let mut count = 0;
        execute(
            &mut run,
            &Registry::new([Tool::LaunchApp]),
            || true,
            |_, _| {
                count += 1;
                Ok(call(
                    1,
                    if count == 1 { "unknown" } else { "launch_app" },
                    json!({"app":"Blender"}),
                ))
            },
            |_, _, _| panic!("unexpected effect"),
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(run.status, Status::Failed);
        assert!(run.records.is_empty());

        let mut run = Run::new(2, "Test".into());
        let allowed = std::cell::Cell::new(true);
        execute(
            &mut run,
            &Registry::new([Tool::LaunchApp]),
            || allowed.get(),
            |_, _| {
                allowed.set(false);
                Ok(call(1, "launch_app", json!({"app":"Blender"})))
            },
            |_, _, _| panic!("unexpected effect"),
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(run.status, Status::Cancelled);
    }

    #[test]
    fn refuses_to_replay_uncertain_effect_and_caps_repeated_failures() {
        let mut run = Run::new(1, "Test".into());
        run.records.push(Record {
            id: 1,
            tool: "launch_app".into(),
            label: "Open app".into(),
            fingerprint: String::new(),
            dispatched: true,
            observation: None,
        });
        execute(
            &mut run,
            &Registry::new([]),
            || true,
            |_, _| panic!("model must not run"),
            |_, _, _| panic!("effect"),
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(run.status, Status::Interrupted);

        let mut run = Run::new(2, "Test".into());
        let mut n = 0;
        execute(
            &mut run,
            &Registry::new([Tool::LaunchApp]),
            || true,
            |_, _| {
                n += 1;
                Ok(call(n, "launch_app", json!({"app":"Missing"})))
            },
            |_, _, _| Observation::failed("Not installed"),
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(run.status, Status::Paused);
        assert_eq!(run.records.len(), 2);
    }
}
