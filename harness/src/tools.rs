//! The two tools that every model gets.

use serde_json::{Value, json};

use crate::{container::Container, model::{Tool, ToolCall, ToolResult}};

const MAX_OUTPUT: usize = 30_000;
const MAX_SECONDS: u64 = 3600;

pub fn list(images: bool) -> Vec<Tool> {
    let mut tools = vec![Tool {
        name: "bash",
        description: "Run a shell command in the task's container and return its output.\n\n\
            Each call is a new shell, starting in the home directory. Calls made together run at the \
            same time. For slow work, raise timeout_seconds (at most 3600), or start it in the \
            background with its output in a file: `nohup ... > log 2>&1 &`.",
        parameters: json!({
            "type": "object",
            "properties": {
                "command": {"type": "string"},
                "timeout_seconds": {"type": "integer", "description": "120 if left out"},
            },
            "required": ["command"],
        }),
    }];
    if images {
        tools.push(Tool {
            name: "view_image",
            description: "Look at a PNG or JPEG file in the task's container, such as a screenshot.",
            parameters: json!({
                "type": "object",
                "properties": {"path": {"type": "string"}},
                "required": ["path"],
            }),
        });
    }
    tools
}

pub async fn run(container: &Container, call: &ToolCall, images: bool) -> ToolResult {
    let mut image = None;
    let result = match (&call.input, call.name.as_str()) {
        (None, _) => Err("The arguments are not valid JSON, so nothing was run.".to_string()),
        (Some(input), "bash") => bash(container, input).await,
        (Some(input), "view_image") if images => match input["path"].as_str() {
            None => Err("`path` has to be a string.".into()),
            Some(path) => match container.image(path).await {
                Ok(data) => {
                    image = Some(data);
                    Ok(format!("[image: {path}]"))
                }
                Err(e) => Err(format!("{e:#}")),
            },
        },
        (_, name) => Err(format!("There is no tool {name:?}.")),
    };
    let error = result.is_err();
    let mut text = result.unwrap_or_else(|e| e);
    if text.trim().is_empty() {
        text = "(no output)".into(); // Some providers refuse blank texts.
    }
    ToolResult { id: call.id.clone(), text, error, image }
}

async fn bash(container: &Container, input: &Value) -> Result<String, String> {
    let Some(command) = input["command"].as_str() else {
        return Err("`command` has to be a string.".into());
    };
    let seconds = match &input["timeout_seconds"] {
        Value::Null => 120,
        value => value.as_f64().ok_or("`timeout_seconds` has to be a number.")? as u64,
    };
    let output = container.exec(command, seconds.clamp(1, MAX_SECONDS)).await.map_err(|e| format!("{e:#}"))?;
    let parts: Vec<&str> = [&output.stdout, &output.stderr].into_iter().map(|t| t.as_str()).filter(|t| !t.is_empty()).collect();
    let mut text = shorten(&parts.join("\n"), MAX_OUTPUT);
    if output.code != 0 {
        text += &format!("\n[exit code {}]", output.code);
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
