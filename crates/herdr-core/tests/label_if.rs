#![cfg(unix)] // Windows: tests/windows.rs

mod common;

use common::*;
use serde_json::{Value, json};

fn label_if(c: &mut Conn, id: u64, terminal: &str, labels: Value, expected: Value) -> Value {
    c.call(id, "terminal.label_if", json!({"terminal": terminal, "labels": labels, "expected": expected}))
}

#[test]
fn a_late_smaller_mark_is_refused_and_the_bigger_one_stays() {
    let s = Session::new();
    let t = run(&s, &["sleep", "100"]);
    let mut c = s.connect();
    // The higher mark lands first, joining a terminal that carries none.
    let ok = label_if(&mut c, 1, &t, json!({"herdr.seen": "8"}), json!({"herdr.seen": null}));
    assert_eq!(ok["result"]["labels"]["herdr.seen"], "8", "{ok}");
    // A slower writer still holding its stale read tries a smaller mark: refused.
    let bad = label_if(&mut c, 2, &t, json!({"herdr.seen": "7"}), json!({"herdr.seen": "6"}));
    assert_eq!(bad["error"]["data"]["kind"], "conflict", "{bad}");
    assert!(
        bad["error"]["message"].as_str().is_some_and(|m| m.contains("\"8\"")),
        "the conflict names the current value: {bad}"
    );
    assert_eq!(get(&s, &t)["labels"]["herdr.seen"], "8", "the mark did not go back down");
}

#[test]
fn a_first_mark_joins_a_terminal_that_carries_none() {
    let s = Session::new();
    let t = run(&s, &["sleep", "100"]);
    assert!(get(&s, &t)["labels"].get("herdr.seen").is_none(), "no mark yet");
    let mut c = s.connect();
    let ok = label_if(&mut c, 1, &t, json!({"herdr.seen": "3"}), json!({"herdr.seen": null}));
    assert_eq!(ok["result"]["labels"]["herdr.seen"], "3", "{ok}");
    // The same join now finds a mark and is refused instead of writing over it.
    let again = label_if(&mut c, 2, &t, json!({"herdr.seen": "4"}), json!({"herdr.seen": null}));
    assert_eq!(again["error"]["data"]["kind"], "conflict", "{again}");
    assert_eq!(get(&s, &t)["labels"]["herdr.seen"], "3");
}

#[test]
fn one_mismatched_key_leaves_every_label_untouched() {
    let s = Session::new();
    let t = run(&s, &["sleep", "100"]);
    s.json(&["label", &t, "a=1"]);
    s.json(&["label", &t, "b=2"]);
    let mut c = s.connect();
    // `a` still matches; `b` does not — nothing may be written.
    let bad = label_if(&mut c, 1, &t, json!({"a": "9", "b": "9"}), json!({"a": "1", "b": "3"}));
    assert_eq!(bad["error"]["data"]["kind"], "conflict", "{bad}");
    let labels = get(&s, &t)["labels"].clone();
    assert_eq!(labels["a"], "1");
    assert_eq!(labels["b"], "2");
}

#[test]
fn a_mark_on_another_machine_travels_there() {
    let rohan = Session::new();
    let mut s = Session::new();
    s.env.push(fake_ssh(&s, &[("rohan", &rohan)]));
    s.json(&["machine", "add", "rohan"]);
    wait_until("connected", || s.json(&["machine", "ls"])["machines"][0]["state"] == "connected");
    let rt = run(&rohan, &["sleep", "100"]);
    let mut c = s.connect();
    let ok = label_if(&mut c, 1, &format!("rohan/{rt}"), json!({"herdr.seen": "5"}), json!({"herdr.seen": null}));
    assert_eq!(ok["result"]["labels"]["herdr.seen"], "5", "{ok}");
    assert_eq!(rohan.json(&["get", &rt])["labels"]["herdr.seen"], "5", "the mark landed on its machine");
    // A stale smaller mark is refused there too, and the refusal travels back.
    let bad = label_if(&mut c, 2, &format!("rohan/{rt}"), json!({"herdr.seen": "4"}), json!({"herdr.seen": "1"}));
    assert_eq!(bad["error"]["data"]["kind"], "conflict", "{bad}");
    assert_eq!(rohan.json(&["get", &rt])["labels"]["herdr.seen"], "5");
}
