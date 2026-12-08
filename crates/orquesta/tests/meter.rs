//! The host measures the cost (review 11, step 11): a fake `result` in the log does not lower it.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests build the disk by hand"
)]

mod common;
use common::*;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

/// A fake provider: to each request it answers with an Opus 5.5 stream of one million input tokens and
/// one hundred thousand output tokens (4 + 2 USD), with a pause between events.
fn provider() -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut largo = 0;
            loop {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    largo = v.trim().parse().unwrap();
                }
                if line.trim().is_empty() {
                    break;
                }
            }
            let mut body = vec![0; largo];
            std::io::Read::read_exact(&mut r, &mut body).unwrap();
            write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            for e in [
                "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-opus-5-5\",\"usage\":{\"input_tokens\":1000000,\"output_tokens\":1}}}\n\n",
                "event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":100000}}\n\n",
                "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
            ] {
                if s.write_all(e.as_bytes()).is_err() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
    });
    url
}

fn with_meter(url: &str) -> Vec<(&'static str, String)> {
    vec![
        ("FAKE_CALL_PROVIDER", "1".into()),
        // The log's `result` says 0: that is what an agent faking it would leave behind.
        ("FAKE_COST", "0".into()),
        ("ORQUESTA_METER_ANTHROPIC", url.into()),
        ("ORQUESTA_CURL", "/usr/bin/curl".into()),
    ]
}

const TWO_STEPS: &str = "steps:\n  - {name: first, harness: claude, model: m, session: new, task: ONE, writes: [docs/]}\n  - {name: second, harness: claude, model: m, session: new, task: TWO, writes: [docs/]}\n";

/// Review 11, step 11 (red before the fix): a log with a fake cost-0 `result` does not lower the
/// counted cost. The first step spends 6 measured USD with a cap of 1: it is cut, the job halts on the
/// cap and the second step is not launched.
#[test]
fn a_false_zero_cost_result_does_not_dodge_the_cap() {
    let d = build();
    let p = d.path();
    let url = provider();
    let vars = with_meter(&url);
    let vars: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (*k, v.as_str())).collect();
    propose(p, "m1", TWO_STEPS);
    ok(&orquesta(p, &["approve", "m1"], false));
    let o = orquesta_vars(p, &["run", "m1", "--max-cost", "1"], &vars);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(3), "{err}");
    assert!(err.contains("reached its cost cap"), "{err}");
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(calls.lines().count(), 1, "{calls}");
}

/// Without a cap, what the host measured is recorded and it is what counts.
#[test]
fn measured_recorded_by_host() {
    let d = build();
    let p = d.path();
    let url = provider();
    let vars = with_meter(&url);
    let vars: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (*k, v.as_str())).collect();
    ok(&orquesta_vars(
        p,
        &[
            "new",
            "m2",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        &vars,
    ));
    let measured = job_dir(p, "m2").join("measured");
    let mut files: Vec<_> = fs::read_dir(&measured)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    let v: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&files[0]).unwrap()).unwrap();
    assert!((v["usd"].as_f64().unwrap() - 6.0).abs() < 1e-9, "{v}");
}
