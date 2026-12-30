//! Runs the real program against a pretend provider and a pretend container.
//!
//! The container really runs commands that contain `#REAL`, and those that stop jobs.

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

type Answers = Vec<(u16, Value)>;

/// Answers each request with the next of `answers`: a status and a body. Subagents have their own.
#[allow(clippy::type_complexity)]
fn serve(answers: Answers, subagents: Vec<(&'static str, Answers)>) -> (String, Arc<Mutex<Vec<(String, Value)>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(vec![]));
    let log = seen.clone();
    thread::spawn(move || {
        let mut answers = answers.into_iter();
        let mut subagents: Vec<_> = subagents.into_iter().map(|(name, a)| (name, a.into_iter())).collect();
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
            let (status, answer) = if head.starts_with("GET /models/lab/model/endpoints") {
                (200, json!({"data": {"endpoints": [{"tag": "host/fp8", "quantization": "fp8"}, {"tag": "hostile", "quantization": "fp4"}]}}))
            } else if head.starts_with("GET /foundation-models/lab.model-1 ") {
                (200, json!({"modelDetails": {"modelName": "Model 1", "providerName": "Lab"}}))
            } else if head.starts_with("GET /foundation-models/") {
                (404, json!({"message": "no such model"}))
            } else if head.starts_with("POST /prices") {
                (200, prices(&serde_json::from_slice(&body).unwrap()))
            } else if head.starts_with("GET /models") {
                (200, json!({"data": [{"id": "lab/model", "context_length": 100_000, "supported_parameters": ["tools"],
                    "architecture": {"input_modalities": ["text", "image"]}, "top_provider": {"max_completion_tokens": 9000}}]}))
            } else {
                let request: Value = serde_json::from_slice(&body).unwrap();
                let own = subagents.iter_mut().find(|(name, _)| is_from(&request, name));
                let answer = own.map_or(&mut answers, |(_, a)| a).next();
                log.lock().unwrap().push((head, request));
                answer.expect("more requests than answers")
            };
            let answer = answer.to_string();
            write!(stream.get_mut(), "HTTP/1.1 {status} X\r\nconnection: close\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{answer}", answer.len()).unwrap();
        }
    });
    (url, seen)
}

/// AWS's price list, of which one service has two pages.
fn prices(request: &Value) -> Value {
    assert_eq!(request["Filters"][0]["Value"], "us-east-1");
    let entry = |kind: &str, price: &str| json!({
        "product": {"attributes": {"model": "Lab Model 1", "usagetype": format!("USE1-lab.model-1-mantle-{kind}-tokens-global-standard")}},
        "terms": {"OnDemand": {"x": {"priceDimensions": {"y": {"unit": "1K tokens", "pricePerUnit": {"USD": price}}}}}}}).to_string();
    match (request["ServiceCode"].as_str().unwrap(), request["NextToken"].as_str()) {
        ("AmazonBedrock", None) => json!({"PriceList": [entry("input", "0.001"), entry("cache-read", "0.0001")], "NextToken": "more"}),
        ("AmazonBedrock", Some("more")) => json!({"PriceList": [entry("output", "0.002")]}),
        _ => json!({"PriceList": []}),
    }
}

fn is_from(request: &Value, subagent: &str) -> bool {
    request["messages"][0]["content"].as_str().is_some_and(|s| s.contains(&format!("subagent {subagent:?}")))
}

impl Run {
    /// The text of all messages in one request of the main agent, or of a subagent.
    fn seen(&self, agent: &str, request: usize) -> String {
        let own = |r: &&Value| if agent == "main" {
            !r["messages"][0]["content"].to_string().contains("You are the subagent")
        } else {
            is_from(r, agent)
        };
        let request = self.requests.iter().filter(own).nth(request).unwrap_or_else(|| panic!("no request {request} of {agent}"));
        request["messages"].as_array().unwrap().iter()
            .map(|m| format!("{}: {}\n", m["role"].as_str().unwrap(), m["content"].as_str().unwrap_or(""))).collect()
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let state = std::fs::read(self.folder.join("state")).ok().and_then(|s| serde_json::from_slice::<Value>(&s).ok());
        if let Some(session) = state.as_ref().and_then(|s| s["session"].as_str()).filter(|s| s.starts_with("ace-")) {
            let _ = std::fs::remove_dir_all(format!("/tmp/{session}")); // The jobs' process IDs.
        }
    }
}

/// `grades` are the results of `acekit grade`, one for each `submit`.
fn run(name: &str, options: Value, answers: Answers, grades: Vec<Value>) -> Run {
    run_all(name, options, answers, vec![], grades)
}

fn run_all(name: &str, options: Value, answers: Answers, subagents: Vec<(&'static str, Answers)>, grades: Vec<Value>) -> Run {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    run_in(folder, options, answers, subagents, grades)
}

fn run_in(folder: PathBuf, options: Value, answers: Answers, subagents: Vec<(&'static str, Answers)>, grades: Vec<Value>) -> Run {
    let (url, seen) = serve(answers, subagents);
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
    let input = Arc::new(Mutex::new(child.stdin.take().unwrap()));
    writeln!(input.lock().unwrap(), "{start}").unwrap();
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
            let copies = command.contains("cp -a") && folder.join("submission").exists();
            if command.contains("#REAL") || command.contains("printf %s") || command.contains("tail -c 2000") || command.contains("kill -- -") || copies {
                let (input, command, id, home) = (input.clone(), command.to_string(), message["id"].clone(), folder.clone());
                thread::spawn(move || {
                    let o = Command::new("bash").args(["-c", &command]).current_dir(home).output().unwrap();
                    let answer = json!({"id": id, "stdout": String::from_utf8_lossy(&o.stdout), "stderr": "", "code": o.status.code()});
                    let _ = writeln!(input.lock().unwrap(), "{answer}"); // The program may have ended.
                });
                continue;
            }
            if command.contains("cp -a") {
                // Copies the submission, or puts it back. Nothing to do if the test has none.
            } else if command.contains("tail -c 5000") {
                answer["stdout"] = "GRADER LOG".into();
            } else if command.contains("acekit grade") {
                answer["stdout"] = grades.next().expect("more gradings than results").to_string().into();
                if folder.join("submission").exists() {
                    let (input, id) = (input.clone(), message["id"].clone());
                    answer["id"] = id;
                    thread::spawn(move || {
                        thread::sleep(std::time::Duration::from_secs(2));
                        let _ = writeln!(input.lock().unwrap(), "{answer}");
                    });
                    continue;
                }
            } else {
                answer = json!({"stdout": "x".repeat(40_000), "stderr": "oops", "code": 3});
            }
        } else if message["read"].as_str().is_some_and(|p| p.ends_with("/good.png")) {
            answer = json!({"base64": "iVBORw0KGgo="});
        } else {
            answer = json!({"error": "no such file"});
        }
        answer["id"] = message["id"].clone();
        writeln!(input.lock().unwrap(), "{answer}").unwrap();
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

/// The model says that it is done.
fn done() -> (u16, Value) {
    chat(json!({"role": "assistant", "content": "", "tool_calls": [call("done", "submit", "{}")]}), "tool_calls")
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
    let r = run("tools", json!({"effort": "high"}), vec![chat(first.clone(), "tool_calls"), done()], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    assert_eq!(r.report["ended"], "solved");
    assert_eq!(r.report["usage"], json!({"input": 200, "cache_read": 120, "cache_write": 0, "output": 20, "cost_usd": 1.0}));
    assert_eq!(r.report["submits"][0]["payload_seconds"], 12.5);
    assert_eq!(r.report["settings"]["hosts"], json!([{"host": "host/fp8", "precision": "fp8"}]));
    assert_eq!(r.report["models"], json!(["lab/model-1 by Host"]));
    assert!(r.headers[0].to_lowercase().contains("authorization: bearer secret"));
    assert!(r.commands[0].contains(r"_ timeout -k 5 3720 bash -c 'echo '\''hi'\''' > /tmp/ace-"), "{}", r.commands[0]);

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
    assert!(messages[5]["content"].as_str().unwrap().starts_with(r#"no such file Is there a file "/bad.png"?"#));
    assert!(messages[6]["content"].as_str().unwrap().contains("not valid JSON"));
    assert!(messages[7]["content"].as_str().unwrap().contains("no tool"));
    assert_eq!(messages[8]["content"][0]["image_url"]["url"], "data:image/png;base64,iVBORw0KGgo=");
}

#[test]
fn goes_on_until_idle_and_continues_in_the_next_stage() {
    let r = run("idle", json!({}), vec![text("I give up."), text("No."), text("No!")], vec![]);
    assert!(r.ok, "{}", r.errors);
    assert!(r.seen("main", 1).contains("left. Keep working on the task. Nobody will answer questions, so decide yourself. Use `submit`"));
    assert_eq!(r.report["ended"], "stopped");
    let last = r.requests[1]["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap().to_string();
    assert!(last.starts_with("You have 1 h 59 min left. Keep working on the task."), "{last}");

    let options = json!({"instruction": "STAGE TWO", "until_solved": false});
    let r = run_in(r.folder.clone(), options, vec![text("a"), text("b"), text("c")], vec![], vec![]);
    assert!(r.ok, "{}", r.errors);
    let first = r.requests[0].to_string();
    assert!(first.contains("THE TASK") && first.contains("No!") && first.contains("STAGE TWO"));
}

#[test]
fn retries_and_stops_for_good_on_other_errors() {
    let error = |code: u16| (code, json!({"error": {"code": code, "message": "sorry"}}));
    let late = (200, json!({"error": {"code": 502, "message": "died"}, "usage": {"cost": 0.25}}));
    let r = run("retry", json!({}), vec![error(429), error(503), late, done()], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    assert_eq!((&r.report["retries"], &r.report["usage"]["cost_usd"]), (&json!(3), &json!(0.75)));
    assert_eq!(r.requests[0], r.requests[3]);

    let r = run("fatal", json!({}), vec![error(402)], vec![]);
    assert!(!r.ok && r.errors.contains("402: sorry"), "{}", r.errors);
    // An outage may take more tries than broken answers.
    let r = run("back", json!({}), [vec![error(500); 6], vec![error(429); 3], vec![done()]].concat(), vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    let waited = r.report["waited_seconds"].as_f64().unwrap();
    assert!((waited - 0.01 * 511.0).abs() < 1e-6, "{waited}");
    let r = run("down", json!({"outage_seconds": 0.5}), vec![error(500); 20], vec![]);
    assert!(!r.ok && r.errors.contains("failures in a row, for 0 s, the last one: 500: sorry"), "{}", r.errors);
    assert!((6..=8).contains(&r.requests.len()), "{}", r.requests.len());
    let r = run("broken", json!({}), vec![(200, json!({})); 8], vec![]);
    assert!(!r.ok && r.errors.contains("8 failures in a row"), "{}", r.errors);
}

#[test]
fn records_refusals() {
    let refused = json!({"error": {"code": 403, "message": "no", "metadata": {"error_type": "refusal"}}});
    let message = json!({"role": "assistant", "content": null, "refusal": "I can't."});
    for (name, answer) in [("refused-1", (403, refused)), ("refused-2", chat(message, "content_filter"))] {
        // A second try can work, also more than once in a run.
        let r = run(name, json!({}), vec![answer.clone(), text("a"), answer.clone(), done()], vec![solved()]);
        assert!(r.ok, "{}", r.errors);
        assert_eq!((&r.report["ended"], &r.report["refusal"]), (&json!("solved"), &Value::Null));
        assert_eq!((&r.requests[0], &r.requests[2]), (&r.requests[1], &r.requests[3]));
        let all = r.report["refusals"].as_array().unwrap();
        assert!(all.len() == 2 && all.iter().all(|f| f["recovered"] == true && f["agent"] == "main"), "{all:?}");

        let r = run(name, json!({}), vec![answer.clone(), answer], vec![]);
        assert!(r.ok, "{}", r.errors);
        assert_eq!(r.report["ended"], "refused");
        assert!(r.report["refusal"].is_string());
        let all = r.report["refusals"].as_array().unwrap();
        assert!(all.len() == 2 && all.iter().all(|f| f["recovered"] == false), "{all:?}");
    }
}

#[test]
fn tells_moderation_from_other_forbidden_requests() {
    let forbidden = |metadata: Value| (403, json!({"error": {"code": 403, "message": "no", "metadata": metadata}}));
    for (name, metadata) in [
        ("moderated", json!({"reasons": ["violence"], "flagged_input": "a...b", "provider_name": "Host", "model_slug": "lab/model"})),
        ("guardrail", json!({"patterns": ["x"]})),
    ] {
        let r = run(name, json!({}), vec![forbidden(metadata); 2], vec![]);
        assert!(r.ok, "{}", r.errors);
        assert_eq!(r.report["ended"], "refused");
        assert!(r.report["refusal"].as_str().unwrap().starts_with("moderation: no ["), "{}", r.report["refusal"]);
    }
    for (name, metadata) in [("no-permission", json!({"error_type": "permission_denied"})),
        ("key-budget", json!({"limit_source": "openrouter_guardrail_budget", "reasons": []}))] {
        let r = run(name, json!({}), vec![forbidden(metadata)], vec![]);
        assert!(!r.ok && r.errors.contains("403: no"), "{}", r.errors);
    }
}

#[test]
fn stops_at_the_budget_also_in_the_next_stage() {
    let r = run("budget", json!({"budget_usd": 0.9}), vec![text("a"), text("b")], vec![]);
    assert_eq!(r.report["ended"], "budget spent");
    let r = run_in(r.folder.clone(), json!({"budget_usd": 0.9}), vec![], vec![], vec![]);
    assert_eq!((r.ok, &r.report["ended"], r.requests.len()), (true, &json!("budget spent"), 0));
}

#[test]
fn does_not_run_calls_that_were_cut_off() {
    let cut = chat(json!({"role": "assistant", "content": "", "tool_calls": [call("1", "bash", r#"{"command":"rm"}"#)]}), "length");
    let r = run("cut", json!({}), vec![cut, chat(json!({"role": "assistant", "content": "I was"}), "length"), done()], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    assert!(!r.commands.iter().any(|c| c.contains("rm")));
    assert!(r.requests[1].to_string().contains("Not run") && r.requests[2].to_string().contains("Go on."));
}

#[test]
fn shortens_long_conversations() {
    let work = |id| chat(json!({"role": "assistant", "content": "", "tool_calls": [call(id, "bash", r#"{"command":"ls"}"#)]}), "tool_calls");
    let mut long = work("1");
    long.1["usage"]["prompt_tokens"] = 90_000.into();
    let r = run("compact", json!({}), vec![long, text("MY NOTES"), done()], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    assert!(r.requests[1].to_string().contains("will be shortened"));
    // The notes get what is left of the context.
    let notes = r.requests[1]["max_tokens"].as_u64().unwrap();
    assert!((5000..9000).contains(&notes), "{notes}");
    let messages = r.requests[2]["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    let text_ = messages[1]["content"].as_str().unwrap();
    assert!(text_.starts_with("THE TASK") && text_.contains("MY NOTES"));

    // Outputs that the model hasn't seen yet count too. They are only cut if the request for notes wouldn't fit.
    for (name, count, whole) in [("fits", 6, true), ("unseen", 8, true), ("unseen-long", 12, false)] {
        let many = calls(&vec![("bash", json!({"command": "ls"})); count]);
        let answers = if count == 6 { vec![many, done()] } else { vec![many, text("MY NOTES"), done()] };
        let r = run(name, json!({}), answers, vec![solved()]);
        assert!(r.ok, "{}", r.errors);
        assert_eq!(r.report["compactions"], u64::from(count != 6));
        let request = r.requests[1].to_string();
        assert_eq!(request.contains("will be shortened"), count != 6);
        assert_eq!(request.len() > count * 25_000, whole, "{}", request.len());
        assert_eq!(r.requests[1]["max_tokens"], 9000);
    }

    // The provider says that it is too long already.
    let full = (400, json!({"error": {"code": 400, "message": "maximum context length is 100000 tokens"}}));
    let r = run("full", json!({}), vec![work("1"), work("2"), full.clone(), full, text("MY NOTES"), done()], vec![solved()]);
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
    let options = json!({"model": "bedrock/us.anthropic.claude-x-v1:0", "effort": "high", "prices": [4, 0.2, 5, 20], "budget_usd": 5, "context": 200_000,
        "extra": {"inferenceConfig": {"stopSequences": ["x"]}}});
    let r = run("bedrock", options.clone(), vec![
        (429, json!({"message": "Too many tokens, please wait"})), answer(content, "tool_use"), answer(json!([use_("c", "submit", json!({}))]), "tool_use")], vec![solved()]);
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

    let r = run("bedrock-refused", options, vec![answer(json!([]), "content_filtered"); 2], vec![]);
    assert_eq!(r.report["ended"], "refused");
    let r = run("bedrock-prices", json!({"model": "bedrock/x", "budget_usd": 5, "context": 200_000}), vec![], vec![]);
    assert!(!r.ok && r.errors.contains("needs `prices`"));
    assert!(!r.log.contains("AKID"));
    let done = || answer(json!([use_("c", "submit", json!({}))]), "tool_use");
    let r = run("bedrock-finds-prices", json!({"model": "bedrock/global.lab.model-1", "budget_usd": 5, "context": 200_000}), vec![done()], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    assert_eq!((&r.report["settings"]["prices"], &r.report["settings"]["region"]), (&json!([1.0, 0.1, 1.0, 2.0]), &json!("us-east-1")));
    let cost = r.report["usage"]["cost_usd"].as_f64().unwrap();
    assert!((cost - (0.001 + 0.0005 + 0.002 + 0.0002)).abs() < 1e-9, "{cost}");
    // Without a budget, the run doesn't need them.
    let r = run("bedrock-without-prices", json!({"model": "bedrock/x", "context": 200_000}), vec![done()], vec![solved()]);
    assert!(r.ok && r.report["settings"]["prices"].as_str().unwrap().starts_with("unknown: "), "{}", r.errors);
    let r = run("bedrock-context", json!({"model": "bedrock/x"}), vec![], vec![]);
    assert!(!r.ok && r.errors.contains("needs `context`"), "{}", r.errors);
}

/// An answer that only calls tools.
fn calls(list: &[(&str, Value)]) -> (u16, Value) {
    let calls: Vec<Value> = list.iter().enumerate().map(|(i, (name, input))| call(&i.to_string(), name, &input.to_string())).collect();
    chat(json!({"role": "assistant", "content": "", "tool_calls": calls}), "tool_calls")
}

fn bash(command: &str) -> (&'static str, Value) {
    ("bash", json!({"command": format!("{command} #REAL")}))
}

fn spawn(name: &str) -> (&'static str, Value) {
    ("spawn_agent", json!({"name": name, "instructions": "DIG HERE"}))
}

#[test]
fn mail_interrupts_a_command() {
    let main = vec![
        calls(&[spawn("digger"), bash("sleep 4; echo LATE")]),
        calls(&[("wait", json!({"timeout_seconds": 60}))]),
        done(),
    ];
    let r = run_all("interrupt", json!({}), main, vec![("digger", vec![text("FOUND")])], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    let brief = r.seen("digger", 0);
    assert!(brief.contains("THE TASK") && brief.contains("DIG HERE") && brief.contains("1 h 59 min"), "{brief}");
    let seen = r.seen("main", 1);
    assert!(seen.contains("tool: digger is running.\ntool: Mail came, so this now runs in the background, as job 1."), "{seen}");
    assert!(seen.ends_with("user: [Agent digger is done, $0.50 spent]\nFOUND\n") && !seen.contains("LATE\n"), "{seen}");
    let seen = r.seen("main", 2);
    assert!(seen.contains("tool: Mail came.\nuser: [Job 1 ended after ") && seen.ends_with("LATE\n\n"), "{seen}");
    assert_eq!((&r.report["turns"], &r.report["usage"]["cost_usd"]), (&json!(4), &json!(2.0)));
    let own = &r.report["subagents"]["digger"];
    assert_eq!((&own["turns"], &own["ends"], &own["usage"]["cost_usd"]), (&json!(1), &json!(1), &json!(0.5)));
}

#[test]
fn messages_reach_busy_and_finished_agents_also_in_the_next_stage() {
    let message = |text: &str| ("send_message", json!({"to": "digger", "text": text}));
    let main = vec![
        calls(&[bash("sleep 1.5"), spawn("digger")]), // So that the digger's first job is number 2.
        calls(&[message("HURRY"), ("send_message", json!({"to": "nobody", "text": "x"}))]),
        calls(&[("wait", json!({}))]),
        calls(&[message("MORE"), ("wait", json!({}))]),
        done(),
    ];
    let digger = vec![
        calls(&[bash("echo BEFORE; sleep 300")]), calls(&[("stop", json!({"target": "2"}))]), text("FIRST"),
        text("SECOND"),
    ];
    let r = run_all("messages", json!({}), main, vec![("digger", digger)], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    let seen = r.seen("digger", 1);
    assert!(seen.contains("as job 2.") && seen.ends_with("[Message from main]\nHURRY\n"), "{seen}");
    assert!(r.seen("digger", 2).contains("tool: Stopped. Its output:\nBEFORE\n"), "{}", r.seen("digger", 2));
    let seen = r.seen("digger", 3);
    assert!(seen.contains("BEFORE") && seen.ends_with("assistant: FIRST\nuser: [Message from main]\nMORE\n"), "{seen}");
    assert!(r.seen("main", 2).contains("There is no agent \"nobody\". There are: digger."));
    assert!(r.seen("main", 4).ends_with("tool: Sent.\ntool: Mail came.\nuser: [Agent digger is done, $2.00 spent]\nSECOND\n"));

    let main = vec![calls(&[message("AGAIN"), ("wait", json!({}))]), text("a"), text("b"), text("c"), text("d")];
    let options = json!({"instruction": "STAGE TWO", "until_solved": false});
    let r = run_in(r.folder.clone(), options, main, vec![("digger", vec![text("THIRD")])], vec![]);
    assert!(r.ok, "{}", r.errors);
    assert!(r.seen("main", 0).ends_with("You can continue the subagents with send_message: digger.\n"));
    assert!(r.seen("digger", 0).contains("SECOND") && r.seen("main", 1).ends_with("THIRD\n"));
}

#[test]
fn stops_agents_with_their_jobs() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let (one, two) = (folder.join("still-running-1"), folder.join("still-running-2"));
    let _ = (std::fs::remove_file(&one), std::fs::remove_file(&two));
    let main = vec![
        calls(&[spawn("digger"), spawn("other"), spawn("Bad name"), bash("sleep 1.5")]),
        calls(&[("stop", json!({"target": "digger"})), ("stop", json!({"target": 99}))]),
        calls(&[("wait", json!({}))]),
        calls(&[("bash", json!({"command": format!("(sleep 4; touch {}) #REAL", two.display()), "background": true})), bash("sleep 1")]),
        done(),
    ];
    let digger = vec![calls(&[bash(&format!("(sleep 4; touch {})", one.display()))])];
    let start = std::time::Instant::now();
    let r = run_all("stop", json!({"subagents": 1}), main, vec![("digger", digger)], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    let seen = r.seen("main", 1);
    assert!(seen.contains("1 subagents are running, which is the limit") && seen.contains("`name` has to be"), "{seen}");
    assert!(r.seen("main", 2).contains("digger and its jobs are stopped") && r.seen("main", 2).contains("no running job 99"));
    assert!(r.seen("main", 3).ends_with("tool: Nothing is running, so no mail can come.\n"));
    assert!(r.seen("main", 4).contains("tool: Running in the background as job 3."), "{}", r.seen("main", 4));
    assert!(start.elapsed().as_secs() < 20);
    thread::sleep(std::time::Duration::from_secs(5));
    assert!(!one.exists() && !two.exists());
}

#[test]
fn ending_a_turn_waits_for_background_jobs() {
    let job = ("bash", json!({"command": "sleep 1; echo OUTPUT #REAL", "background": true}));
    let r = run("background", json!({"subagents": 0}), vec![calls(&[job]), text("I wait."), done()], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    assert!(r.seen("main", 2).contains("assistant: I wait.\nuser: [Job 1 ended after 1 s: sleep 1; echo OUTPUT #REAL]\nOUTPUT\n"), "{}", r.seen("main", 2));
    assert_eq!((r.report["stops"].as_array().unwrap().len(), r.report["submits"].as_array().unwrap().len()), (0, 1));
    let names: Vec<_> = r.requests[0]["tools"].as_array().unwrap().iter().map(|t| t["function"]["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["bash", "view_image", "wait", "stop", "submit"]);
}

#[test]
fn a_failing_subagent_does_not_end_the_run() {
    let refused = chat(json!({"role": "assistant", "content": null, "refusal": "I can't."}), "content_filter");
    let broken = (402, json!({"error": {"code": 402, "message": "sorry"}}));
    let wait = || calls(&[("wait", json!({}))]);
    let r = run_all("subagent-fails", json!({}), vec![calls(&[spawn("one")]), wait(), calls(&[spawn("two")]), wait(), done()],
        vec![("one", vec![refused; 2]), ("two", vec![broken])], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    assert_eq!((&r.report["ended"], &r.report["refusal"]), (&json!("solved"), &Value::Null));
    assert_eq!(r.report["subagents"]["one"]["refusal"], "I can't.");
    let seen = r.seen("main", 4);
    assert!(seen.contains("[System: agent one could not finish, $1.00 spent.") && seen.contains("The reason given: I can't."), "{seen}");
    assert!(seen.contains("[Agent two failed]") && seen.contains("402: sorry"), "{seen}");
}

#[test]
fn slow_commands_go_on_in_the_background() {
    let slow = ("bash", json!({"command": "echo PART; sleep 3; echo REST; exit 4 #REAL", "timeout_seconds": 1}));
    let r = run("slow", json!({}), vec![calls(&[slow, bash("echo QUICK")]), calls(&[("wait", json!({}))]), done()], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    let seen = r.seen("main", 1);
    assert!(seen.contains("tool: This isn't done after 1 s, so this now runs in the background, as job 1. Its output will come \
        as mail. Its output so far is in /tmp/ace-") && seen.contains("/1.txt. The end of it:\nPART\ntool: QUICK\n"), "{seen}");
    let seen = r.seen("main", 2);
    assert!(seen.contains("[Job 1 ended after 3 s: ") && seen.contains("PART\nREST\n\n[exit code 4]"), "{seen}");
    // The file is still there.
    let file = r.seen("main", 1).split_once("so far is in ").unwrap().1.split_once(". The end").unwrap().0.to_string();
    assert_eq!(std::fs::read_to_string(file).unwrap(), "PART\nREST\n");
}

#[test]
fn tells_what_happened_to_a_command() {
    let slow = ("bash", json!({"command": "echo PART; sleep 9 #REAL", "timeout_seconds": 1, "background": true}));
    let job = |command: &str| ("bash", json!({"command": format!("{command} #REAL"), "background": true}));
    let main = vec![
        calls(&[bash("echo a; echo b >&2; echo c; echo d >&2"), bash("timeout 1 sleep 5"), bash("seq 20000")]),
        calls(&[slow]),
        calls(&[("wait", json!({}))]),
        // It ends with what it started, and keeps its exit code.
        calls(&[job("(sleep 1 &); bash -c '(sleep 2; echo LATE) &'; echo EARLY; exit 5")]),
        calls(&[("wait", json!({}))]),
        // Its time limit and `stop` also reach what is left when the command itself has ended.
        calls(&[("bash", json!({"command": "(sleep 77.5 &) #REAL", "timeout_seconds": 1, "background": true})), job("(sleep 78.5 &)")]),
        calls(&[("wait", json!({}))]),
        calls(&[("stop", json!({"target": "7"}))]),
        done(),
    ];
    let r = run("outcomes", json!({}), main, vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    let seen = r.seen("main", 1);
    assert!(seen.contains("tool: a\nb\nc\nd\n") && seen.contains("[exit code 124]"), "{seen}");
    let (_, rest) = seen.split_once(" bytes left out. All of it is in ").unwrap();
    let whole = std::fs::read_to_string(rest.split(' ').next().unwrap()).unwrap();
    assert!(whole.starts_with("1\n2\n") && whole.ends_with("\n19999\n20000\n") && whole.lines().count() == 20000);
    assert!(seen.len() < 32_000);
    let seen = r.seen("main", 3);
    assert!(seen.contains("can be up to 43200.]"), "{seen}");
    let seen = r.seen("main", 5);
    assert!(seen.contains("ended after 2 s") && seen.contains("EARLY\nLATE\n\n[exit code 5]"), "{seen}");
    assert!(r.seen("main", 7).contains("[Timed out after 1 s"), "{}", r.seen("main", 7));
    assert!(r.seen("main", 8).contains("tool: Stopped."), "{}", r.seen("main", 8));
    let left = Command::new("pgrep").args(["-f", "^sleep 7[78].5"]).output().map(|o| o.stdout).unwrap_or_default();
    assert!(left.is_empty(), "{}", String::from_utf8_lossy(&left));
}

#[test]
fn finds_images_and_goes_on_without_them() {
    let look = |path: &str| ("view_image", json!({"path": path}));
    let rejected = (400, json!({"error": {"code": 400, "message": "This model doesn't support the image content block that you provided."}}));
    let main = vec![calls(&[look("~/good.png"), look("a b/good.png")]), rejected.clone(), calls(&[look("/good.png")]), done()];
    let r = run("no-images", json!({}), main, vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    let before = r.requests[1]["messages"].as_array().unwrap();
    assert_eq!(before[5]["content"].as_array().unwrap().len(), 2, "{before:?}");
    assert!(!r.requests[2].to_string().contains("image_url") && r.requests[2].to_string().contains("You can't see images"));
    assert!(r.requests[1]["tools"].to_string().contains("view_image") && !r.requests[2]["tools"].to_string().contains("view_image"));
    assert!(r.seen("main", 3).ends_with("tool: There is no tool \"view_image\".\n"));
    assert_eq!((&r.report["images_rejected"], &r.report["retries"]), (&json!(true), &json!(0)));
    // Without images, there is nothing to take out.
    let r = run("no-images-anyway", json!({}), vec![rejected], vec![]);
    assert!(!r.ok && r.errors.contains("can't be used"), "{}", r.errors);
}

#[test]
fn says_when_an_argument_does_not_exist() {
    let main = vec![calls(&[("bash", json!({"command": "touch x #REAL", "timeout": 5, "run_in_background": true})),
        ("status", json!({"a": 1}))]), done()];
    let r = run("arguments", json!({}), main, vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    let seen = r.seen("main", 1);
    assert!(seen.contains("`bash` doesn't have `timeout`, `run_in_background`. It has: `command`, `timeout_seconds`, `background`."), "{seen}");
    assert!(seen.contains("`status` doesn't have `a`. It has: no arguments.") && !r.folder.join("x").exists(), "{seen}");
}

#[test]
fn some_messages_wait_for_commands() {
    let later = ("send_message", json!({"to": "main", "text": "NEWS", "interrupt": false}));
    let main = vec![calls(&[spawn("digger"), bash("sleep 3; echo WHOLE")]), done()];
    let digger = vec![calls(&[later, bash("sleep 300")])];
    let r = run_all("later", json!({}), main, vec![("digger", digger)], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    let seen = r.seen("main", 1);
    assert!(seen.contains("tool: WHOLE\n") && seen.ends_with("user: [Message from digger]\nNEWS\n"), "{seen}");
}

#[test]
fn subagents_have_their_own_folder_and_cost_limit() {
    let to_digger = |more: Value| ("send_message", json!({"to": "digger", "text": "GO ON", "add_cost_usd": more}));
    let wait = ("wait", json!({}));
    let main = vec![
        calls(&[("spawn_agent", json!({"name": "digger", "instructions": "DIG", "max_cost_usd": 0.9})), wait.clone()]),
        calls(&[to_digger(Value::Null), ("status", json!({}))]),
        calls(&[to_digger(json!(5)), wait]),
        done(),
    ];
    // Each answer costs $0.50, so the third request is the last one.
    let digger = vec![calls(&[bash("pwd")]), calls(&[bash("true")]), text("SO FAR"), text("ALL")];
    let r = run_all("limit", json!({"budget_usd": 50}), main, vec![("digger", digger)], vec![solved()]);
    assert!(r.ok, "{}", r.errors);
    assert!(r.commands[0].contains(" research/digger; cd research/digger; "), "{}", r.commands[0]);
    assert!(r.seen("digger", 1).contains("/research/digger\n"));
    assert!(r.seen("digger", 2).contains("This is your last message"));
    let seen = r.seen("main", 1);
    assert!(seen.contains("[Agent digger reached its cost limit, $1.50 of its $0.90 spent.") && seen.ends_with("SO FAR\n"), "{seen}");
    let seen = r.seen("main", 2);
    assert!(seen.contains("digger has spent its money") && seen.contains("$2.50 of $50.00 spent by all agents"), "{seen}");
    assert!(seen.ends_with("- agent digger: done, send_message continues it, $1.50 of its $0.90 spent\n"), "{seen}");
    assert!(r.seen("main", 3).ends_with("[Agent digger is done, $2.00 of its $5.90 spent]\nALL\n"), "{}", r.seen("main", 3));
}

#[test]
fn a_passing_submission_ends_the_stage() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("submit");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("submission")).unwrap();
    std::fs::write(folder.join("submission/solve"), "submitted\n").unwrap();
    let background = ("submit", json!({"background": true}));
    let main = vec![done(), calls(&[background.clone(), background, bash("sleep 0.5; echo changed > submission/solve; sleep 300")])];
    let start = std::time::Instant::now();
    let r = run_in(folder.clone(), json!({}), main, vec![], vec![unsolved(), solved()]);
    assert!(r.ok && start.elapsed().as_secs() < 30, "{}", r.errors);
    assert!(r.seen("main", 1).contains("tool: Your submission doesn't pass. The report:\n{\"solved\":false"), "{}", r.seen("main", 1));
    assert!(r.seen("main", 1).ends_with("\nGRADER LOG\n"));
    assert!(r.log.contains("is still grading your last submission"));
    assert_eq!((&r.report["ended"], &r.report["submits"][0]["payload_seconds"], &r.report["submits"][1]["payload_seconds"]),
        (&json!("solved"), &Value::Null, &json!(12.5)));
    assert_eq!(std::fs::read_to_string(folder.join("submission/solve")).unwrap(), "submitted\n");
    let kept = std::fs::read_dir(folder.join("research")).unwrap().next().unwrap().unwrap().path();
    assert_eq!(std::fs::read_to_string(kept.join("solve")).unwrap(), "changed\n");
}
