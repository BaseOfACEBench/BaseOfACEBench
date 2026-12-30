//! The tools that every model gets. `Agent::act` runs them.

use std::time::Instant;

use serde_json::{Value, json};

use crate::{container::Container, hub::Outcome, model::Tool};

pub const MAX_OUTPUT: usize = 30_000;
/// For commands that an agent waits for, and for `wait`.
pub const MAX_SECONDS: u64 = 3600;
pub const MAX_BACKGROUND_SECONDS: u64 = 12 * 3600;

/// For the main agent or a subagent. `subagents` is whether there can be any.
pub fn list(images: bool, subagents: bool, main: bool) -> Vec<Tool> {
    let tool = |name, description: String, parameters| Tool { name, description, parameters };
    let mut tools = vec![tool(
        "bash",
        if main {
            "Run a shell command in the task's container and return its output. Each call is a new shell, starting in \
                the home directory.\n\n"
        } else {
            "Run a shell command in the task's container and return its output. Each call is a new shell, starting in \
                your own folder.\n\n"
        }.to_string() + "Calls made together run at the \
            same time. With `background`, the call returns at once and you can go on. The output then comes \
            as mail when the command and everything that it started with `&` have ended. To see it earlier, send it to \
            a file. Without `background`, what a command starts with `&` keeps running after the call, but isn't a \
            job, so you get no mail about it. Long output is cut in the middle, and says which file has all of it. If mail comes while you wait for a \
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
            "Look at a PNG or JPEG file in the task's container, such as a screenshot.".into(),
            json!({
                "type": "object",
                "properties": {"path": {"type": "string", "description": "Absolute, starting with `~/`, or relative \
                    to the folder where your commands start"}},
                "required": ["path"],
            }),
        ));
    }
    tools.push(tool(
        "wait",
        "Do nothing until mail comes: the output of a background job, or a message from another agent. \
            Mail also reaches you while you work, so only use this when you have nothing else to do.".into(),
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
        }.into(),
        json!({
            "type": "object",
            "properties": {"target": {"type": "string"}},
            "required": ["target"],
        }),
    ));
    if main {
        tools.push(tool(
            "submit",
            "Say that `~/submission` is ready. This runs `acekit grade` on a copy of it, as it is now, and returns the \
                report. In the solve stage, a pass ends the stage at once, with this copy as your result. Otherwise go on \
                working. With `background`, or if mail comes first, the report comes as mail. Ending your turn \
                doesn't submit anything.".into(),
            json!({"type": "object", "properties": {"background": {"type": "boolean"}}}),
        ));
    }
    if subagents && main {
        tools.push(tool(
            "spawn_agent",
            "Start a subagent, which works at the same time as you. It has the same model, tools and container, \
                but can't start agents. It sees the task you were given and your instructions, and nothing else of \
                this conversation. Its commands start in its own folder, `~/research/<name>`. You can read each \
                other's files. What it writes at its end comes to you as mail. After that, it still \
                knows what it did, and a message continues it.".into(),
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Lowercase letters, digits and hyphens"},
                    "instructions": {"type": "string"},
                    "max_cost_usd": {"type": "number", "description": "When it has spent this much, it writes down \
                        what it found and ends. No limit of its own if left out"},
                },
                "required": ["name", "instructions"],
            }),
        ));
    }
    if subagents && main {
        tools.push(tool(
            "status",
            "List your subagents and background jobs, with what each subagent spent and what everything cost so far.".into(),
            json!({"type": "object", "properties": {}}),
        ));
    }
    if subagents {
        let mut properties = json!({
            "to": {"type": "string"},
            "text": {"type": "string"},
            "interrupt": {"type": "boolean", "description": "True if left out. With false, the agent gets the message \
                when it is done with the commands that it waits for. Use that for news that can wait"},
        });
        if main {
            properties["add_cost_usd"] = json!({"type": "number", "description": "Raise the subagent's cost limit by this"});
        }
        tools.push(tool(
            "send_message",
            "Send a message to another agent by its name. The main agent is `main`. It gets the message soon, also while \
                it waits for a command. This doesn't wait for an answer, which comes as mail.".into(),
            json!({
                "type": "object",
                "properties": properties,
                "required": ["to", "text"],
            }),
        ));
    }
    tools
}

/// Models may use the names that other programs have for something, and should hear that they do nothing here.
pub fn unknown_arguments(tool: &Tool, input: &Value) -> Option<String> {
    let known = tool.parameters["properties"].as_object()?;
    let unknown: Vec<_> = input.as_object()?.keys().filter(|k| !known.contains_key(*k)).map(|k| format!("`{k}`")).collect();
    let known: Vec<_> = known.keys().map(|k| format!("`{k}`")).collect();
    (!unknown.is_empty()).then(|| format!("Nothing was done, because `{}` doesn't have {}. It has: {}.",
        tool.name, unknown.join(", "), if known.is_empty() { "no arguments".into() } else { known.join(", ") }))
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

/// An amount of money, if there is one.
pub fn dollars(input: &Value, name: &str) -> Result<Option<f64>, String> {
    match &input[name] {
        Value::Null => Ok(None),
        value => value.as_f64().filter(|v| *v > 0.0).map(Some).ok_or_else(|| format!("`{name}` has to be a number over 0.")),
    }
}

pub fn flag(input: &Value, name: &str, default: bool) -> Result<bool, String> {
    match &input[name] {
        Value::Null => Ok(default),
        value => value.as_bool().ok_or_else(|| format!("`{name}` has to be true or false.")),
    }
}

pub async fn bash(
    container: &Container, job: u64, start_in: &str, command: &str, seconds: u64, background: bool,
) -> Outcome {
    // A background job goes on until what it started with `&` has ended too.
    let command = if background { format!("trap wait EXIT; {command}") } else { command.into() };
    let started = Instant::now();
    let output = container.exec_saved(job, start_in, &command, seconds, MAX_OUTPUT).await.map_err(|e| format!("{e:#}"))?;
    // `timeout` ends like this, but the command can use it too.
    let timed_out = matches!(output.code, 124 | 137) && started.elapsed().as_secs() >= seconds;
    let parts: Vec<&str> = [&output.stdout, &output.stderr].into_iter().map(|t| t.as_str()).filter(|t| !t.is_empty()).collect();
    let mut text = shorten(&parts.join("\n"), MAX_OUTPUT + 200); // With the notice.
    if timed_out {
        text += &format!("\n[Timed out after {seconds} s, so it was stopped. {}]", if background {
            format!("`timeout_seconds` can be up to {MAX_BACKGROUND_SECONDS} in the background.")
        } else {
            format!("Set `timeout_seconds`, up to {MAX_SECONDS}, or run it in the `background`.")
        });
    } else if output.code != 0 {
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
