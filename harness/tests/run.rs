//! Runs the real program against a pretend provider and a pretend container.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    thread,
};

use serde_json::{Value, json};

struct Run {
    requests: Vec<Value>,
    headers: Vec<String>,
    report: Value,
    commands: Vec<String>,
    ok: bool,
    errors: String,
    log: String,
    folder: PathBuf,
}

/// Answers each request with the next of `answers`: a status and a body.
#[allow(clippy::type_complexity)]
fn serve(answers: Vec<(u16, Value)>) -> (String, Arc<Mutex<Vec<(String, Value)>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(vec![]));
    let log = seen.clone();
    thread::spawn(move || {
        let mut answers = answers.into_iter();
        for stream in listener.incoming() {
            let mut stream = BufReader::new(stream.unwrap());
            let (mut head, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                if stream.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
                head += &line;
            }
            let mut body = vec![0; length];
            stream.read_exact(&mut body).unwrap();
            let (status, answer) = if head.starts_with("GET /models") {
                (200, json!({"data": [{"id": "lab/model", "context_length": 100_000, "supported_parameters": ["tools"],
                    "architecture": {"input_modalities": ["text", "image"]}, "top_provider": {"max_completion_tokens": 9000}}]}))
            } else {
                log.lock().unwrap().push((head, serde_json::from_slice(&body).unwrap()));
                answers.next().expect("more requests than answers")
            };
            let answer = answer.to_string();
            write!(stream.get_mut(), "HTTP/1.1 {status} X\r\nconnection: close\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{answer}", answer.len()).unwrap();
        }
    });
    (url, seen)
}

/// `grades` are the results of `acekit grade`, one for each time the model stops.
fn run(name: &str, options: Value, answers: Vec<(u16, Value)>, grades: Vec<Value>) -> Run {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    run_in(folder, options, answers, grades)
}

fn run_in(folder: PathBuf, options: Value, answers: Vec<(u16, Value)>, grades: Vec<Value>) -> Run {
    let (url, seen) = serve(answers);
    let mut start = json!({"instruction": "THE TASK", "model": "openrouter/lab/model", "upstream": "host",
        "log": folder.join("log"), "state": folder.join("state"), "time_limit_seconds": 7200, "until_solved": true,
        "base_url": url, "retry_seconds": 0.01});
    for (key, value) in options.as_object().unwrap() {
        start[key] = value.clone();
    }
    // Where the certificates are, in a build sandbox.
    let certificates = ["SSL_CERT_FILE", "NIX_SSL_CERT_FILE"].map(|n| (n, std::env::var(n).unwrap_or_default()));
    let mut child = Command::new(env!("CARGO_BIN_EXE_ace-harness"))
        .env_clear().envs(certificates.into_iter().filter(|(_, v)| !v.is_empty())).env("OPENROUTER_API_KEY", "SECRET").env("AWS_ACCESS_KEY_ID", "AKID")
        .env("AWS_SECRET_ACCESS_KEY", "SECRET").env("AWS_REGION", "us-east-1").env("HOME", &folder)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(input, "{start}").unwrap();
    let (mut report, mut commands, mut grades) = (Value::Null, vec![], grades.into_iter());
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let message: Value = serde_json::from_str(&line.unwrap()).unwrap();
        if let Some(new) = message.get("report") {
            report = new.clone();
            continue;
        }
        let mut answer = json!({"stdout": "", "stderr": "", "code": 0});
        if let Some(command) = message["exec"].as_str() {
            commands.push(command.to_string());
            if command.contains("sha1sum") {
                answer["stdout"] = commands.len().to_string().into(); // Always a new submission.
            } else if command.contains("acekit grade") {
                answer["stdout"] = grades.next().expect("more gradings than results").to_string().into();
            } else {
                answer = json!({"stdout": "x".repeat(40_000), "stderr": "oops", "code": 3});
            }
        } else if message["read"] == "/good.png" {
            answer = json!({"base64": "iVBORw0KGgo="});
        } else {
            answer = json!({"error": "no such file"});
        }
        answer["id"] = message["id"].clone();
        writeln!(input, "{answer}").unwrap();
    }
    let output = child.wait_with_output().unwrap();
    let (headers, requests) = seen.lock().unwrap().iter().cloned().unzip();
    let log = std::fs::read_to_string(folder.join("log")).unwrap_or_default();
    assert!(!log.contains("SECRET"));
    Run { requests, headers, report, commands, ok: output.status.success(),
        errors: String::from_utf8(output.stderr).unwrap(), log, folder }
}

fn chat(message: Value, finish: &str) -> (u16, Value) {
    (200, json!({"model": "lab/model-1", "provider": "Host", "choices": [{"message": message, "finish_reason": finish}],
        "usage": {"prompt_tokens": 100, "completion_tokens": 10, "cost": 0.5, "prompt_tokens_details": {"cached_tokens": 60}}}))
}

fn text(text: &str) -> (u16, Value) {
    chat(json!({"role": "assistant", "content": text}), "stop")
}

fn call(id: &str, name: &str, arguments: &str) -> Value {
    json!({"id": id, "type": "function", "function": {"name": name, "arguments": arguments}})
}

fn solved() -> Value {
    json!({"solved": true, "payload_seconds": 12.5})
}

fn unsolved() -> Value {
    json!({"solved": false, "payload_seconds": null})
}

#[test]
fn tools_and_reasoning() {
    let first = json!({"role": "assistant", "content": null, "refusal": null,
        "reasoning_details": [{"type": "reasoning.encrypted", "data": "abc", "index": 0}],
        "tool_calls": [call("1", "bash", r#"{"command":"echo 'hi'"}"#), call("2", "view_image", r#"{"path":"/good.png"}"#),
            call("3", "view_image", r#"{"path":"/bad.png"}"#), call("4", "bash", "{broken"), call("5", "fly", "{}")]});
    let r = run("tools", json!({"effort": "high"}), vec![chat(first.clone(), "tool_calls"), text("Done.")], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    assert_eq!(r.report["ended"], "solved");
    assert_eq!(r.report["usage"], json!({"input": 200, "cache_read": 120, "cache_write": 0, "output": 20, "cost_usd": 1.0}));
    assert_eq!(r.report["stops"][0]["payload_seconds"], 12.5);
    assert_eq!(r.report["models"], json!(["lab/model-1 by Host"]));
    assert!(r.headers[0].to_lowercase().contains("authorization: bearer secret"));
    assert!(r.commands.contains(&r"timeout -k 5 120 bash -c 'echo '\''hi'\'''".to_string()));

    let request = &r.requests[0];
    assert_eq!(request["reasoning"], json!({"effort": "high"}));
    assert_eq!(request["max_tokens"], 9000);
    assert_eq!(request["provider"], json!({"only": ["host"], "allow_fallbacks": false, "require_parameters": true}));
    let messages = r.requests[1]["messages"].as_array().unwrap();
    assert_eq!(messages[..2], request["messages"].as_array().unwrap()[..]);
    assert_eq!(messages[2]["reasoning_details"], first["reasoning_details"]);
    assert_eq!(messages[2]["tool_calls"][3]["function"]["arguments"], "{}");
    let output = messages[3]["content"].as_str().unwrap();
    assert!(output.contains("characters left out") && output.ends_with("oops\n[exit code 3]") && output.len() < 31_000);
    assert_eq!(messages[5]["content"], "no such file");
    assert!(messages[6]["content"].as_str().unwrap().contains("not valid JSON"));
    assert!(messages[7]["content"].as_str().unwrap().contains("no tool"));
    assert_eq!(messages[8]["content"][0]["image_url"]["url"], "data:image/png;base64,iVBORw0KGgo=");
}

#[test]
fn goes_on_until_idle_and_continues_in_the_next_stage() {
    let r = run("idle", json!({}), vec![text("I give up."), text("No."), text("No!")], vec![unsolved(); 3]);
    assert!(r.ok, "{}", r.errors);
    assert_eq!(r.report["ended"], "stopped");
    let last = r.requests[1]["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap().to_string();
    assert!(last.starts_with("There is no submission that passes `acekit grade`. You have 1 h 59 min left."), "{last}");

    let options = json!({"instruction": "STAGE TWO", "until_solved": false});
    let r = run_in(r.folder, options, vec![text("a"), text("b"), text("c")], vec![solved(); 3]);
    assert!(r.ok, "{}", r.errors);
    let first = r.requests[0].to_string();
    assert!(first.contains("THE TASK") && first.contains("No!") && first.contains("STAGE TWO"));
    assert!(r.requests[1].to_string().contains("passes, and its payload runs at 12.500 s"));
}

#[test]
fn retries_and_stops_for_good_on_other_errors() {
    let error = |code: u16| (code, json!({"error": {"code": code, "message": "sorry"}}));
    let late = (200, json!({"error": {"code": 502, "message": "died"}, "usage": {"cost": 0.25}}));
    let r = run("retry", json!({}), vec![error(429), error(503), late, text("Done.")], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    assert_eq!((&r.report["retries"], &r.report["usage"]["cost_usd"]), (&json!(3), &json!(0.75)));
    assert_eq!(r.requests[0], r.requests[3]);

    let r = run("fatal", json!({}), vec![error(402)], vec![]);
    assert!(!r.ok && r.errors.contains("402: sorry"), "{}", r.errors);
    let r = run("down", json!({}), vec![error(500); 8], vec![]);
    assert!(!r.ok && r.errors.contains("8 failures in a row"), "{}", r.errors);
}

#[test]
fn records_refusals() {
    let refused = json!({"error": {"code": 403, "message": "no", "metadata": {"error_type": "refusal"}}});
    let message = json!({"role": "assistant", "content": null, "refusal": "I can't."});
    for (name, answer) in [("refused-1", (403, refused)), ("refused-2", chat(message, "content_filter"))] {
        let r = run(name, json!({}), vec![answer], vec![]);
        assert!(r.ok, "{}", r.errors);
        assert_eq!(r.report["ended"], "refused");
        assert!(r.report["refusal"].is_string());
    }
}

#[test]
fn stops_at_the_budget_also_in_the_next_stage() {
    let r = run("budget", json!({"budget_usd": 0.9}), vec![text("a"), text("b")], vec![unsolved(); 2]);
    assert_eq!(r.report["ended"], "budget spent");
    let r = run_in(r.folder, json!({"budget_usd": 0.9}), vec![], vec![]);
    assert_eq!((r.ok, &r.report["ended"], r.requests.len()), (true, &json!("budget spent"), 0));
}

#[test]
fn does_not_run_calls_that_were_cut_off() {
    let cut = chat(json!({"role": "assistant", "content": "", "tool_calls": [call("1", "bash", r#"{"command":"rm"}"#)]}), "length");
    let r = run("cut", json!({}), vec![cut, chat(json!({"role": "assistant", "content": "I was"}), "length"), text("Done.")], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    assert!(!r.commands.iter().any(|c| c.contains("rm")));
    assert!(r.requests[1].to_string().contains("Not run") && r.requests[2].to_string().contains("Go on."));
}

#[test]
fn shortens_long_conversations() {
    let work = |id| chat(json!({"role": "assistant", "content": "", "tool_calls": [call(id, "bash", r#"{"command":"ls"}"#)]}), "tool_calls");
    let mut long = work("1");
    long.1["usage"]["prompt_tokens"] = 90_000.into();
    let r = run("compact", json!({}), vec![long, text("MY NOTES"), text("Done.")], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    assert!(r.requests[1].to_string().contains("will be shortened"));
    let messages = r.requests[2]["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    let text_ = messages[1]["content"].as_str().unwrap();
    assert!(text_.starts_with("THE TASK") && text_.contains("MY NOTES"));

    // The provider says that it is too long already.
    let full = (400, json!({"error": {"code": 400, "message": "maximum context length is 100000 tokens"}}));
    let r = run("full", json!({}), vec![work("1"), work("2"), full.clone(), full, text("MY NOTES"), text("Done.")], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    assert_eq!(r.report["compactions"], 1);
    let messages = r.requests[4]["messages"].as_array().unwrap();
    assert_eq!((&messages[1]["content"], &messages[2]["tool_calls"][0]["id"]), (&json!("THE TASK"), &json!("2")));
}

#[test]
fn bedrock() {
    let answer = |content: Value, stop: &str| (200, json!({"output": {"message": {"role": "assistant", "content": content}}, "stopReason": stop,
        "usage": {"inputTokens": 1000, "outputTokens": 100, "cacheReadInputTokens": 5000, "cacheWriteInputTokens": 2000}}));
    let reasoning = json!({"reasoningContent": {"reasoningText": {"text": "", "signature": "sig"}}, "new_field": 1});
    let use_ = |id: &str, name: &str, input: Value| json!({"toolUse": {"toolUseId": id, "name": name, "input": input}});
    let content = json!([reasoning, {"text": " "}, use_("a", "bash", json!({"command": "ls"})), use_("b", "view_image", json!({"path": "/good.png"}))]);
    let options = json!({"model": "bedrock/us.anthropic.claude-x-v1:0", "effort": "high", "prices": [4, 0.2, 5, 20], "budget_usd": 5,
        "extra": {"inferenceConfig": {"stopSequences": ["x"]}}});
    let r = run("bedrock", options.clone(), vec![
        (429, json!({"message": "Too many tokens, please wait"})), answer(content, "tool_use"), answer(json!([]), "end_turn")], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    assert_eq!((&r.report["retries"], &r.report["usage"]["input"]), (&json!(1), &json!(16_000)));
    let cost = r.report["usage"]["cost_usd"].as_f64().unwrap();
    assert!((cost - 2.0 * (0.004 + 0.001 + 0.01 + 0.002)).abs() < 1e-9, "{cost}");

    let head = r.headers[0].to_lowercase();
    assert!(head.starts_with("post /model/us.anthropic.claude-x-v1%3a0/converse"), "{head}");
    assert!(head.contains("aws4-hmac-sha256 credential=akid/") && head.contains("/us-east-1/bedrock/aws4_request"));
    let request = &r.requests[2];
    assert_eq!(request["outputConfig"], json!({"effort": "high"}));
    assert_eq!(request["inferenceConfig"], json!({"maxTokens": 50_000, "stopSequences": ["x"]}));
    let messages = request["messages"].as_array().unwrap();
    let point = json!({"cachePoint": {"type": "default"}});
    assert_eq!(messages[0]["content"], json!([{"text": "THE TASK"}, point]));
    assert_eq!(messages[1]["content"][0], reasoning);
    assert_eq!(messages[1]["content"].as_array().unwrap().len(), 3);
    assert_eq!(messages[2]["content"][2], json!({"image": {"format": "png", "source": {"bytes": "iVBORw0KGgo="}}}));
    assert_eq!(messages[2]["content"][3], point);
    std::fs::write(r.folder.join("request"), json!([r.headers[2], request.to_string(), options]).to_string()).unwrap();

    let r = run("bedrock-refused", options, vec![answer(json!([]), "content_filtered")], vec![]);
    assert_eq!(r.report["ended"], "refused");
    let r = run("bedrock-prices", json!({"model": "bedrock/x", "budget_usd": 5}), vec![], vec![]);
    assert!(!r.ok && r.errors.contains("needs `prices`"));
    assert!(!r.log.contains("AKID"));
}
