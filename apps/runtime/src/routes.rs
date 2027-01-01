//! The part of the settings for Envoy that treats the visitors of one website: who
//! gets in, and which request goes where.

use qf_capability::{Branch, Site};
use serde_json::{Value, json};

use crate::envoy::{Ready, TYPES};

/// The largest number Envoy can compare a size with.
const ENDLESS: &str = "9223372036854775807";
const YEAR: &str = "max-age=31536000";

/// What a request has to pass before it reaches the pages.
pub fn filters(ready: &Ready) -> Vec<Value> {
    let manner = &ready.site.manner;
    let mut all = Vec::new();
    if !manner.from.is_empty() {
        let networks: Vec<Value> = manner
            .from
            .iter()
            .map(|net| {
                json!({ "remote_ip": {
                    "address_prefix": net.first().to_string(), "prefix_len": net.length()
                } })
            })
            .collect();
        all.push(only(&json!({
            "visitors": { "permissions": [{ "any": true }], "principals": networks }
        })));
    }
    if manner.login {
        if ready.visitors.is_empty() {
            // As long as nobody has a password, nobody gets in.
            all.push(only(&json!({})));
        } else {
            let visitors = ready.visitors.iter();
            let lines: String = visitors
                .map(|(name, mark)| format!("{name}:{mark}\n"))
                .collect();
            all.push(json!({
                "name": "envoy.filters.http.basic_auth",
                "typed_config": {
                    "@type": format!("{TYPES}.extensions.filters.http.basic_auth.v3.BasicAuth"),
                    "users": { "inline_string": lines }
                }
            }));
        }
    }
    all
}

/// Only lets requests through that one of these covers.
fn only(policies: &Value) -> Value {
    json!({
        "name": "envoy.filters.http.rbac",
        "typed_config": {
            "@type": format!("{TYPES}.extensions.filters.http.rbac.v3.RBAC"),
            "rules": { "action": "ALLOW", "policies": policies }
        }
    })
}

/// Where requests go. The first one that fits counts.
pub fn routes(site: &Site) -> Vec<Value> {
    let manner = &site.manner;
    if let Some(name) = &manner.onward {
        return vec![finish(
            site,
            json!({
                "match": { "prefix": "/" },
                "redirect": { "host_redirect": name }
            }),
        )];
    }
    let mut all = Vec::new();
    if let Some(most) = manner.upload_mib {
        let first = u64::from(most) * 1024 * 1024 + 1;
        let size = json!({
            "name": "content-length",
            "range_match": { "start": first.to_string(), "end": ENDLESS }
        });
        all.push(json!({
            "match": { "prefix": "/", "headers": [size] },
            "direct_response": {
                "status": 413,
                "body": { "inline_string": format!("At most {most} MiB can be sent here.\n") }
            }
        }));
        // Whoever does not say how much follows could send without end.
        let silent = json!([
            { "name": "content-length", "present_match": true, "invert_match": true },
            { "name": ":method", "string_match": {
                "safe_regex": { "regex": "POST|PUT|PATCH" }
            } }
        ]);
        all.push(json!({
            "match": { "prefix": "/", "headers": silent },
            "direct_response": {
                "status": 411,
                "body": { "inline_string": "Please say first how much you send.\n" }
            }
        }));
    }
    for branch in &manner.paths {
        all.extend(ways(branch).into_iter().map(|(place, cut)| {
            let to = format!("{}:{}", branch.cube, branch.port);
            pass(site, place, &to, cut)
        }));
    }
    let to = format!("{}:{}", site.cube, site.port);
    all.push(pass(site, json!({ "prefix": "/" }), &to, false));
    all
}

/// What belongs to a path: itself and everything below it, but not `/apis` for
/// `/api`. With it, whether the beginning is cut off.
fn ways(branch: &Branch) -> Vec<(Value, bool)> {
    let path = &branch.path;
    if branch.cut {
        vec![
            (json!({ "prefix": format!("{path}/") }), true),
            (json!({ "path": path }), true),
        ]
    } else {
        vec![(json!({ "path_separated_prefix": path }), false)]
    }
}

fn pass(site: &Site, place: Value, to: &str, cut: bool) -> Value {
    // Without a limit, the pages decide how long an answer takes.
    let seconds = site.manner.answer_seconds.unwrap_or(0);
    let mut way = json!({
        "cluster": to,
        "timeout": format!("{seconds}s"),
        "retry_policy": { "retry_on": "connect-failure,refused-stream", "num_retries": 2 }
    });
    if cut {
        way["prefix_rewrite"] = "/".into();
    }
    let mut route = json!({ "match": place, "route": way });
    if site.manner.login {
        // The password is meant for the entrance, not for the pages.
        route["request_headers_to_remove"] = json!(["authorization"]);
    }
    finish(site, route)
}

/// Adds what every answer of this website says.
fn finish(site: &Site, mut route: Value) -> Value {
    if site.manner.strict {
        route["response_headers_to_add"] = json!([{
            "header": { "key": "strict-transport-security", "value": YEAR },
            "append_action": "OVERWRITE_IF_EXISTS_OR_ADD"
        }]);
    }
    route
}

#[cfg(test)]
mod tests {
    use qf_capability::Wanted;

    use super::*;
    use crate::manner::Visitors;

    fn site(wanted: &Wanted) -> Site {
        let site = Site::parse("www.example.org", "web", "8080").unwrap();
        site.with(wanted).unwrap()
    }

    fn text(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    #[test]
    fn a_path_leads_to_another_cube() {
        let routes = routes(&site(&Wanted {
            paths: text("/api=api:80/ /old=legacy:80"),
            answer: text("30"),
            ..Wanted::default()
        }));
        assert_eq!(routes.len(), 4);
        assert_eq!(routes[0]["match"]["path_separated_prefix"], "/old");
        assert_eq!(routes[1]["match"]["prefix"], "/api/");
        assert_eq!(routes[1]["route"]["prefix_rewrite"], "/");
        assert_eq!(routes[2]["match"]["path"], "/api");
        assert_eq!(routes[3]["route"]["cluster"], "web:8080");
        assert_eq!(routes[3]["route"]["timeout"], "30s");
    }

    #[test]
    fn a_large_upload_is_refused_before_anything_else() {
        let routes = routes(&site(&Wanted {
            upload: text("1"),
            ..Wanted::default()
        }));
        assert_eq!(routes[0]["direct_response"]["status"], 413);
        let size = &routes[0]["match"]["headers"][0]["range_match"];
        assert_eq!(size["start"], "1048577");
        assert_eq!(routes[1]["direct_response"]["status"], 411);
    }

    #[test]
    fn without_a_password_nobody_gets_in() {
        let mut ready = Ready {
            site: site(&Wanted {
                login: text("on"),
                from: text("203.0.113.0/24"),
                ..Wanted::default()
            }),
            certificate: String::new(),
            key: String::new(),
            visitors: Visitors::new(),
        };
        let all = filters(&ready);
        assert_eq!(all.len(), 2);
        assert_eq!(all[1]["typed_config"]["rules"]["policies"], json!({}));
        let mark = "{SHA}x".to_owned();
        ready.visitors.insert("anna".to_owned(), mark);
        let users = &filters(&ready)[1]["typed_config"]["users"];
        assert_eq!(users["inline_string"], "anna:{SHA}x\n");
    }
}
