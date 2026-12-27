//! The rules of a place, what is a read, and amounts that cannot be faked.

use checks::Mode;
use pilot_door::rules::{Amount, Rules, in_cents};
use prost_types::{ListValue, Struct, Value, value::Kind};

fn value(json: &serde_json::Value) -> Value {
    let kind = match json {
        serde_json::Value::String(text) => Kind::StringValue(text.clone()),
        serde_json::Value::Number(number) => Kind::NumberValue(number.as_f64().unwrap()),
        serde_json::Value::Array(all) => Kind::ListValue(ListValue {
            values: all.iter().map(value).collect(),
        }),
        other => panic!("{other} is not needed here"),
    };
    Value { kind: Some(kind) }
}

fn parse(json: serde_json::Value) -> Result<Rules, String> {
    let fields = json.as_object().unwrap().iter();
    let fields = fields.map(|(name, v)| (name.clone(), value(v))).collect();
    Rules::parse(Some(&Struct { fields }))
}

#[test]
fn a_config_says_what_it_means_or_is_refused() {
    let rules = parse(serde_json::json!({"place": "bank"})).unwrap();
    assert_eq!((rules.read, rules.send), (Mode::Free, Mode::Hold));
    let rules = parse(serde_json::json!({
        "place": "bank", "read": "hold", "send": "free", "reads": ["/search"],
        "amount": "payment.amount", "amount_in": "cents", "day_limit": "20.00",
    }))
    .unwrap();
    assert_eq!((rules.read, rules.send), (Mode::Hold, Mode::Free));
    assert_eq!(rules.day_limit, Some(2000));
    let field = vec!["payment".to_string(), "amount".to_string()];
    assert_eq!(rules.amount, Some(Amount { field, cents: true }));
    for (config, word) in [
        (serde_json::json!({}), "place"),
        (serde_json::json!({"place": "The Bank"}), "place"),
        (
            serde_json::json!({"place": "bank", "sends": "free"}),
            "sends",
        ),
        (serde_json::json!({"place": "bank", "send": "yes"}), "send"),
        (serde_json::json!({"place": "bank", "send": 1}), "send"),
        (
            serde_json::json!({"place": "bank", "reads": "/search"}),
            "reads",
        ),
        (
            serde_json::json!({"place": "bank", "reads": ["search"]}),
            "reads",
        ),
        (
            serde_json::json!({"place": "bank", "day_limit": "20.00"}),
            "amount",
        ),
        (
            serde_json::json!({"place": "bank", "amount": "a", "day_limit": "-1"}),
            "day_limit",
        ),
        (
            serde_json::json!({"place": "bank", "amount": "a..b"}),
            "amount",
        ),
        (
            serde_json::json!({"place": "bank", "amount": "a", "amount_in": "euro"}),
            "amount_in",
        ),
    ] {
        let error = parse(config.clone()).unwrap_err();
        assert!(error.starts_with(word), "{config}: {error}");
    }
    assert!(Rules::parse(None).is_err());
}

#[test]
fn a_read_is_a_get_without_a_body_or_a_post_that_the_owner_has_listed() {
    let mut rules = parse(serde_json::json!({"place": "git"})).unwrap();
    rules.reads = vec!["/git-upload-pack".into()];
    for (method, path, body, read) in [
        ("GET", "/x", false, true),
        ("HEAD", "/x", false, true),
        ("GET", "/x", true, false),
        ("POST", "/x", false, false),
        ("POST", "/x/git-upload-pack", true, true),
        ("POST", "/x/git-receive-pack", true, false),
        ("POST", "/x/git-receive-pack;/git-upload-pack", true, false),
        ("POST", "/x/%67it/git-upload-pack", true, false),
        ("POST", "/a/../git-upload-pack", true, false),
        ("PUT", "/x/git-upload-pack", true, false),
        ("DELETE", "/x", false, false),
        ("get", "/x", false, false),
    ] {
        assert_eq!(
            rules.is_read(method, path, body),
            read,
            "{method} {path} {body}"
        );
    }
}

#[test]
fn cents_are_exact_or_nothing() {
    for (text, units, cents) in [
        ("12.34", Some(1234), None),
        ("12.3", Some(1230), None),
        ("12", Some(1200), Some(12)),
        ("0", Some(0), Some(0)),
        ("007", Some(700), Some(7)),
        ("12.345", None, None),
        ("12.", None, None),
        (".5", None, None),
        ("-1", None, None),
        ("+1", None, None),
        ("1e3", None, None),
        ("1,000", None, None),
        (" 1", None, None),
        ("", None, None),
        ("٣", None, None),
        (
            "999999999999999",
            Some(99_999_999_999_999_900),
            Some(999_999_999_999_999),
        ),
        ("9999999999999999", None, None),
    ] {
        assert_eq!(in_cents(text, false), units, "{text}");
        assert_eq!(in_cents(text, true), cents, "{text} in cents");
    }
}

fn amount(field: &str, kind: &str, body: &str) -> Option<u64> {
    let field = field.split('.').map(str::to_string).collect();
    Amount {
        field,
        cents: false,
    }
    .of(kind, body.as_bytes())
}

#[test]
fn an_amount_that_two_servers_could_read_differently_is_none() {
    let json = "application/json";
    let form = "application/x-www-form-urlencoded";
    for (kind, body, want) in [
        (json, r#"{"amount":"12.00"}"#, Some(1200)),
        (json, r#"{"to":"alice","amount":12.5}"#, Some(1250)),
        (
            "application/json; charset=utf-8",
            r#" { "amount" : 7 } "#,
            Some(700),
        ),
        ("application/vnd.api+json", r#"{"amount":7}"#, Some(700)),
        (json, r#"{"am\u006funt":"3"}"#, Some(300)),
        // The same name twice: which one counts?
        (json, r#"{"amount":"1.00","amount":"1000.00"}"#, None),
        (json, r#"{"amount":"1.00","am\u006funt":"1000.00"}"#, None),
        (json, r#"{"amount":"1.00","Amount":"1000.00"}"#, None),
        (json, r#"{"Amount":"1000.00"}"#, None),
        // It is not where it should be, or no number.
        (json, r#"{"payment":{"amount":"1.00"}}"#, None),
        (json, r#"{"amount":{"value":"1.00"}}"#, None),
        (json, r#"{"amount":["1.00"]}"#, None),
        (json, r#"{"amount":null}"#, None),
        (json, r#"{"amount":-1}"#, None),
        (json, r#"{"amount":1e3}"#, None),
        (json, r#"[{"amount":"1.00"}]"#, None),
        // Not one whole document.
        (json, r#"{"amount":"1.00"}{"amount":"1000.00"}"#, None),
        (json, r#"{"amount":"1.00""#, None),
        (json, r#"{"amount":"1.00",}"#, None),
        (json, "\u{feff}{\"amount\":\"1.00\"}", None),
        (json, "amount=1.00", None),
        ("text/plain", r#"{"amount":"1.00"}"#, None),
        ("", r#"{"amount":"1.00"}"#, None),
        (form, "to=alice&amount=12.00", Some(1200)),
        (form, "to=alice&am%6funt=12%2e00", Some(1200)),
        (form, "amount=1.00&amount=1000.00", None),
        (form, "amount=1.00&Amount=1000.00", None),
        (form, "amount=1.00&amount[]=1000.00", None),
        (form, "amount=%zz", None),
        (form, "to=alice", None),
    ] {
        assert_eq!(amount("amount", kind, body), want, "{kind}: {body}");
    }
    let deep = r#"{"payment":{"amount":"2.00"},"amount":"9"}"#;
    assert_eq!(amount("payment.amount", json, deep), Some(200));
    let twice = r#"{"payment":{"amount":"2.00"},"payment":{"amount":"9"}}"#;
    assert_eq!(amount("payment.amount", json, twice), None);
    let nested = "[".repeat(100_000);
    assert_eq!(amount("amount", json, &format!("{{\"x\":{nested}")), None);
}

/// Random documents: when an amount is found, a well-known library finds the
/// same one, and what that library refuses is refused here, too.
#[test]
fn the_small_reader_agrees_with_a_well_known_one() {
    let mut chance = 7u64;
    let mut below = move |most: u64| {
        chance ^= chance << 13;
        chance ^= chance >> 7;
        chance ^= chance << 17;
        chance % most
    };
    let names = [
        "\"amount\"",
        "\"to\"",
        "\"a\\u006dount\"",
        "\"\"",
        "\"\\q\"",
        "amount",
        "\"é\"",
    ];
    let values = [
        "12",
        "1.50",
        "0",
        "01",
        "-3",
        "1.",
        "1e2",
        "true",
        "null",
        "\"7.25\"",
        "\"\\x\"",
        "\"\\ud83d\\ude00\"",
        "\"\\ud83d\"",
        "[]",
        "[1,2]",
        "[1,]",
        "{}",
        "{\"amount\":5}",
        "{\"to\":[{\"amount\":\"6\"}]}",
        "\"\n\"",
    ];
    let (between, ends) = (
        [",", ",", ",", " ,\n", "", ",,"],
        ["}", "}", "} ", "", "}}", "},"],
    );
    let (mut found, mut good) = (0, 0);
    for _ in 0..200_000 {
        let mut pick = |from: &[&str]| from[below(from.len() as u64) as usize].to_string();
        let mut text = pick(&["{", "{", "{ ", "", "[{"]);
        for number in 0..pick(&["1", "2", "3"]).parse().unwrap() {
            if number > 0 {
                text += &pick(&between);
            }
            text += &(pick(&names) + &pick(&[":", ":", ": ", ""]) + &pick(&values));
        }
        text += &pick(&ends);
        let theirs: Option<serde_json::Value> = serde_json::from_str(&text).ok();
        good += usize::from(theirs.is_some());
        let ours = amount("amount", "application/json", &text);
        let Some(ours) = ours else { continue };
        found += 1;
        let theirs = theirs.unwrap_or_else(|| panic!("this is no JSON: {text}"));
        let field = &theirs["amount"];
        let theirs = field
            .as_str()
            .map_or_else(|| field.to_string(), str::to_string);
        assert_eq!(
            in_cents(&theirs, false).or(theirs.parse::<f64>().ok().map(|n| (n * 100.0) as u64)),
            Some(ours),
            "{text}"
        );
    }
    assert!(
        found > 200 && good > 2000,
        "{found} found in {good} good ones"
    );
}
