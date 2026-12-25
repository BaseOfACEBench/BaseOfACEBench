//! The tools that every model gets. `Agent::act` runs them.

use serde_json::{Value, json};

use crate::{container::Container, hub::Outcome, model::Tool};

pub const MAX_OUTPUT: usize = 30_000;
/// For commands that an agent waits for, and for `wait`.
pub const MAX_SECONDS: u64 = 3600;
pub const MAX_BACKGROUND_SECONDS: u64 = 12 * 3600;

/// For the main agent or a subagent. `subagents` is whether there can be any.
pub fn list(images: bool, subagents: bool, main: bool) -> Vec<Tool> {
    let tool = |name, description, parameters| Tool { name, description, parameters };
    let mut tools = vec![tool(
        "bash",
        "Run a shell command in the task's container and return its output.\n\n\
            Each call is a new shell, starting in the home directory. Calls made together run at the \
            same time. With `background`, the call returns at once and you can go on. The output then comes \
            as mail when the command ends. To see it earlier, send it to a file. If mail comes while you wait for a \
            command, the command goes on in the background, so that you can read the mail.",
        json!({
            "type": "object",
            "properties": {
                "command": {"type": "string"},
                "timeout_seconds": {"type": "integer", "description": "When to end the command. 120 if left out, \
                    at most 3600. In the background, 3600 if left out and at most 43200"},
                "background": {"type": "boolean"},
            },
            "required": ["command"],
        }),
    )];
    if images {
        tools.push(tool(
            "view_image",
            "Look at a PNG or JPEG file in the task's container, such as a screenshot.",
            json!({
                "type": "object",
                "properties": {"path": {"type": "string"}},
                "required": ["path"],
            }),
        ));
    }
    tools.push(tool(
        "wait",
        "Do nothing until mail comes: the output of a background job, or a message from another agent. \
            Mail also reaches you while you work, so only use this when you have nothing else to do.",
        json!({
            "type": "object",
            "properties": {"timeout_seconds": {"type": "integer", "description": "600 if left out, at most 3600"}},
        }),
    ));
    tools.push(tool(
        "stop",
        if main && subagents {
            "Stop a background job by its number, or a subagent and its jobs by its name."
        } else {
            "Stop a background job by its number."
        },
        json!({
            "type": "object",
            "properties": {"target": {"type": "string"}},
            "required": ["target"],
        }),
    ));
    if subagents && main {
        tools.push(tool(
            "spawn_agent",
            "Start a subagent, which works at the same time as you. It has the same model, tools and container, \
                but can't start agents. It sees the task you were given and your instructions, and nothing else of \
                this conversation. What it writes at its end comes to you as mail. After that, it still \
                knows what it did, and a message continues it.",
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Lowercase letters, digits and hyphens"},
                    "instructions": {"type": "string"},
                },
                "required": ["name", "instructions"],
            }),
        ));
    }
    if subagents {
        tools.push(tool(
            "send_message",
            "Send a message to another agent by its name. The main agent is `main`. It gets the message soon, also while \
                it waits for a command. This doesn't wait for an answer, which comes as mail.",
            json!({
                "type": "object",
                "properties": {"to": {"type": "string"}, "text": {"type": "string"}},
                "required": ["to", "text"],
            }),
        ));
    }
    tools
}

pub fn string<'a>(input: &'a Value, name: &str) -> Result<&'a str, String> {
    input[name].as_str().ok_or_else(|| format!("`{name}` has to be a string."))
}

pub fn seconds(input: &Value, default: u64, max: u64) -> Result<u64, String> {
    let seconds = match &input["timeout_seconds"] {
        Value::Null => default,
        value => value.as_f64().ok_or("`timeout_seconds` has to be a number.")? as u64,
    };
    Ok(seconds.clamp(1, max))
}

pub async fn bash(container: &Container, job: u64, command: &str, seconds: u64) -> Outcome {
    let output = container.exec_job(job, command, seconds).await.map_err(|e| format!("{e:#}"))?;
    let parts: Vec<&str> = [&output.stdout, &output.stderr].into_iter().map(|t| t.as_str()).filter(|t| !t.is_empty()).collect();
    let mut text = shorten(&parts.join("\n"), MAX_OUTPUT);
    if output.code != 0 {
        text += &format!("\n[exit code {}]", output.code);
    }
    if text.trim().is_empty() {
        text = "(no output)".into(); // Some providers refuse blank texts.
    }
    Ok(text)
}

/// Keep the start and end of a long text.
pub fn shorten(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.into();
    }
    let half = max / 2;
    let start: String = text.chars().take(half).collect();
    let end: String = text.chars().skip(count - half).collect();
    format!("{start}\n[... {} characters left out ...]\n{end}", count - 2 * half)
}
