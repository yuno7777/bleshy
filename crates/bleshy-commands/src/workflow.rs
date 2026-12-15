//! Declarative, versioned DAG workflow engine supporting typed nodes, dependencies,
//! bounded loops, conditionals, retries, timeouts, checkpoints, and cancellation.

use crate::dsl::execute_dsl;
use crate::{Command, CommandEngine};
use bleshy_core::{BleshyError, BleshyResult, CancellationToken, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::time::Instant;

/// Versioned declarative DAG workflow specification.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowSpec {
    pub id: String,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_max_duration")]
    pub max_duration_ms: u64,
    #[serde(default)]
    pub rollback_on_failure: bool,
    pub nodes: Vec<WorkflowNode>,
}

fn default_version() -> String {
    "1.0.0".into()
}
fn default_max_duration() -> u64 {
    60_000
}

/// One node in a declarative workflow DAG.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowNode {
    pub id: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub max_retries: u32,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    pub action: WorkflowAction,
}

/// Action executed by a workflow node.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorkflowAction {
    Command {
        command: Command,
    },
    Dsl {
        source: String,
    },
    Checkpoint {
        label: String,
    },
    Conditional {
        /// Check if a prior node succeeded (`"ok"`) or failed (`"err"`), or compare a string output.
        check_node: String,
        expect_ok: bool,
        then_dsl: String,
        #[serde(default)]
        else_dsl: Option<String>,
    },
    BoundedLoop {
        max_iterations: u32,
        dsl_template: String,
    },
}

/// Execution record for a single workflow node.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowNodeResult {
    pub id: String,
    pub ok: bool,
    pub attempts: u32,
    pub duration_ms: f64,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// Structured report produced by `execute_workflow`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowReport {
    pub workflow_id: String,
    pub version: String,
    pub ok: bool,
    pub rolled_back: bool,
    pub total_duration_ms: f64,
    pub node_results: Vec<WorkflowNodeResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<BleshyError>,
}

/// Validate DAG acyclicity and dependency references, returning topological execution order.
pub fn topological_order(spec: &WorkflowSpec) -> BleshyResult<Vec<usize>> {
    let mut id_to_idx: HashMap<&str, usize> = HashMap::with_capacity(spec.nodes.len());
    for (i, n) in spec.nodes.iter().enumerate() {
        if id_to_idx.insert(n.id.as_str(), i).is_some() {
            return Err(BleshyError::invalid_param(
                "nodes",
                format!("duplicate workflow node id '{}'", n.id),
            ));
        }
    }

    let mut in_deg = vec![0usize; spec.nodes.len()];
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); spec.nodes.len()];
    for (i, n) in spec.nodes.iter().enumerate() {
        for dep in &n.depends_on {
            let Some(&d_idx) = id_to_idx.get(dep.as_str()) else {
                return Err(BleshyError::not_found("workflow dependency", dep));
            };
            adj[d_idx].push(i);
            in_deg[i] += 1;
        }
    }

    let mut q: VecDeque<usize> = in_deg
        .iter()
        .enumerate()
        .filter_map(|(i, &d)| (d == 0).then_some(i))
        .collect();
    let mut order = Vec::with_capacity(spec.nodes.len());
    let mut visited = HashSet::new();

    while let Some(u) = q.pop_front() {
        order.push(u);
        visited.insert(u);
        for &v in &adj[u] {
            in_deg[v] -= 1;
            if in_deg[v] == 0 {
                q.push_back(v);
            }
        }
    }

    if order.len() != spec.nodes.len() {
        return Err(BleshyError::new(
            ErrorCode::InvalidParameter,
            "workflow DAG contains a dependency cycle",
        )
        .with_remediation("remove circular depends_on references between workflow nodes"));
    }
    Ok(order)
}

/// Execute a validated declarative DAG workflow against `engine`.
pub fn execute_workflow(
    engine: &mut CommandEngine,
    spec: &WorkflowSpec,
    cancel: &CancellationToken,
) -> BleshyResult<WorkflowReport> {
    let t_start = Instant::now();
    let order = topological_order(spec)?;

    let checkpoint_id = if spec.rollback_on_failure {
        Some(
            engine
                .history
                .create_checkpoint(format!("workflow_pre_{}", spec.id), &engine.scene),
        )
    } else {
        None
    };

    let mut node_results = Vec::with_capacity(order.len());
    let mut status_map: BTreeMap<String, bool> = BTreeMap::new();
    let mut fatal_err: Option<BleshyError> = None;

    for idx in order {
        if cancel.is_cancelled() {
            fatal_err = Some(BleshyError::new(
                ErrorCode::Cancelled,
                "workflow cancelled before node execution",
            ));
            break;
        }
        if t_start.elapsed().as_millis() as u64 > spec.max_duration_ms {
            fatal_err = Some(BleshyError::new(
                ErrorCode::BudgetExceeded,
                format!(
                    "workflow '{}' exceeded max_duration_ms ({})",
                    spec.id, spec.max_duration_ms
                ),
            ));
            break;
        }

        let node = &spec.nodes[idx];
        let mut attempts = 0u32;
        let max_attempts = node.max_retries.saturating_add(1).min(5);
        let t_node = Instant::now();
        let mut last_res: BleshyResult<(String, Value)> = Err(BleshyError::new(
            ErrorCode::InternalError,
            "node did not execute",
        ));

        while attempts < max_attempts {
            attempts += 1;
            last_res = run_node_action(engine, &node.action, &status_map, cancel);
            if last_res.is_ok() {
                break;
            }
            if let Some(lim) = node.timeout_ms
                && t_node.elapsed().as_millis() as u64 > lim
            {
                break;
            }
        }

        let dur_ms = t_node.elapsed().as_secs_f64() * 1000.0;
        match last_res {
            Ok((summary, data)) => {
                status_map.insert(node.id.clone(), true);
                node_results.push(WorkflowNodeResult {
                    id: node.id.clone(),
                    ok: true,
                    attempts,
                    duration_ms: dur_ms,
                    summary,
                    data: Some(data),
                });
            }
            Err(err) => {
                status_map.insert(node.id.clone(), false);
                node_results.push(WorkflowNodeResult {
                    id: node.id.clone(),
                    ok: false,
                    attempts,
                    duration_ms: dur_ms,
                    summary: format!("Failed: {}", err.message),
                    data: None,
                });
                fatal_err = Some(err);
                break;
            }
        }
    }

    let mut rolled_back = false;
    if fatal_err.is_some()
        && let Some(cid) = checkpoint_id
    {
        let _ = engine.history.restore_checkpoint(cid, &mut engine.scene);
        rolled_back = true;
    }

    Ok(WorkflowReport {
        workflow_id: spec.id.clone(),
        version: spec.version.clone(),
        ok: fatal_err.is_none(),
        rolled_back,
        total_duration_ms: t_start.elapsed().as_secs_f64() * 1000.0,
        node_results,
        error: fatal_err,
    })
}

fn run_node_action(
    engine: &mut CommandEngine,
    action: &WorkflowAction,
    status_map: &BTreeMap<String, bool>,
    cancel: &CancellationToken,
) -> BleshyResult<(String, Value)> {
    match action {
        WorkflowAction::Command { command } => {
            let resp = engine.execute(command.clone());
            if resp.ok {
                Ok((resp.summary, resp.data.unwrap_or(Value::Null)))
            } else {
                Err(resp.error.unwrap_or_else(|| {
                    BleshyError::new(ErrorCode::InternalError, "command failed")
                }))
            }
        }
        WorkflowAction::Dsl { source } => {
            let (resps, bindings) = execute_dsl(engine, source)?;
            Ok((
                format!("Executed {} DSL commands", resps.len()),
                json!({ "executed": resps.len(), "bindings": bindings }),
            ))
        }
        WorkflowAction::Checkpoint { label } => {
            let cid = engine.history.create_checkpoint(label, &engine.scene);
            Ok((
                format!("Created workflow checkpoint '{label}'"),
                json!({ "checkpoint_id": cid }),
            ))
        }
        WorkflowAction::Conditional {
            check_node,
            expect_ok,
            then_dsl,
            else_dsl,
        } => {
            let observed = status_map.get(check_node).copied().unwrap_or(false);
            let branch_taken = observed == *expect_ok;
            let script = if branch_taken {
                Some(then_dsl.as_str())
            } else {
                else_dsl.as_deref()
            };
            if let Some(src) = script {
                let (resps, bindings) = execute_dsl(engine, src)?;
                Ok((
                    format!(
                        "Conditional ({check_node}=={expect_ok}) -> {} ({} cmds)",
                        if branch_taken { "then" } else { "else" },
                        resps.len()
                    ),
                    json!({ "branch": if branch_taken { "then" } else { "else" }, "bindings": bindings }),
                ))
            } else {
                Ok((
                    format!("Conditional ({check_node}=={expect_ok}) skipped"),
                    json!({ "branch": "skipped" }),
                ))
            }
        }
        WorkflowAction::BoundedLoop {
            max_iterations,
            dsl_template,
        } => {
            let iters = (*max_iterations).clamp(1, 32);
            let mut total_cmds = 0usize;
            for i in 0..iters {
                cancel.check()?;
                let expanded = dsl_template.replace("{{i}}", &i.to_string());
                let (resps, _) = execute_dsl(engine, &expanded)?;
                total_cmds += resps.len();
            }
            Ok((
                format!("Completed {iters} loop iterations ({total_cmds} cmds)"),
                json!({ "iterations": iters, "commands": total_cmds }),
            ))
        }
    }
}
