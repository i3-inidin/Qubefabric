//! Settings for Envoy, the program that receives the visitors of websites.
//!
//! It reads them from files and notices when they are replaced. Only the names
//! change, so nobody is interrupted when a website is added.

use qf_capability::{Connection, Site};
use serde_json::{Value, json};

use crate::manner::Visitors;
use crate::routes::{filters, routes};

/// Where the Cube finds them.
const FOLDER: &str = "/etc/envoy";
pub const TYPES: &str = "type.googleapis.com/envoy";
/// Each visitor needs two of the 1024 connections a program may have.
const VISITORS: u32 = 450;
/// So many seconds nothing may be heard of either side, if nobody decides otherwise.
const SILENCE: u32 = 300;

/// A website with its certificate and private key in PEM form.
pub struct Ready {
    /// The website.
    pub site: Site,
    /// The certificate and those that vouch for it.
    pub certificate: String,
    /// Its private key.
    pub key: String,
    /// Who gets in, if a password is needed.
    pub visitors: Visitors,
}

/// What an authority wants to see before it issues a certificate.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Shown {
    /// Name of the website.
    pub name: String,
    /// Last part of the address.
    pub token: String,
    /// What is found there.
    pub answer: String,
}

/// The files for these websites, by name. Those that are not ready only show what
/// is wanted for their certificate.
pub fn files(all: &[Site], sites: &[Ready], shown: &[Shown]) -> Vec<(&'static str, Vec<u8>)> {
    let list = |resources: Vec<Value>| json!({ "resources": resources });
    let mut places: Vec<(String, Value)> = sites
        .iter()
        .flat_map(|one| one.site.inwards())
        .map(|way| place(&way))
        .collect();
    // Two websites can lead to the same pages.
    places.sort_by(|one, other| one.0.cmp(&other.0));
    places.dedup_by(|one, other| one.0 == other.0);
    let places = places.into_iter().map(|(_, place)| place).collect();
    let mut doors = Vec::new();
    if !all.is_empty() {
        doors.push(plain(all, shown));
    }
    if !sites.is_empty() {
        doors.push(secure(sites));
    }
    [
        // First where requests go, then who may send some.
        ("clusters.json", list(places)),
        ("listeners.json", list(doors)),
        // Valid as YAML as well. The image expects this name.
        ("envoy.yaml", start()),
    ]
    .map(|(name, value)| (name, value.to_string().into_bytes()))
    .into()
}

/// What Envoy reads once, when it starts.
fn start() -> Value {
    let from = |file: &str| {
        json!({
            "resource_api_version": "V3",
            "path_config_source": {
                "path": format!("{FOLDER}/{file}"),
                "watched_directory": { "path": FOLDER }
            }
        })
    };
    let limit = format!(
        "{TYPES}.extensions.resource_monitors.downstream_connections.v3.DownstreamConnectionsConfig"
    );
    json!({
        "node": { "id": "ingress", "cluster": "qubefabric" },
        "dynamic_resources": {
            "cds_config": from("clusters.json"),
            "lds_config": from("listeners.json")
        },
        "overload_manager": {
            "resource_monitors": [{
                "name": "envoy.resource_monitors.global_downstream_max_connections",
                "typed_config": {
                    "@type": limit,
                    "max_active_downstream_connections": VISITORS
                }
            }]
        }
    })
}

/// Where the pages of a website come from. The name is looked up like in any
/// other Cube, and the way there is encrypted by the endpoints.
fn place(way: &Connection) -> (String, Value) {
    let name = format!("{}:{}", way.to, way.port);
    let options = format!("{TYPES}.extensions.upstreams.http.v3.HttpProtocolOptions");
    let value = json!({
        "@type": format!("{TYPES}.config.cluster.v3.Cluster"),
        "name": name,
        "type": "STRICT_DNS",
        "dns_lookup_family": "V4_ONLY",
        "connect_timeout": "5s",
        "typed_extension_protocol_options": {
            "envoy.extensions.upstreams.http.v3.HttpProtocolOptions": {
                "@type": options,
                // Most web servers give up unused connections after a minute.
                "common_http_protocol_options": { "idle_timeout": "30s" },
                "explicit_http_config": { "http_protocol_options": {} }
            }
        },
        "load_assignment": {
            "cluster_name": name,
            "endpoints": [{ "lb_endpoints": [{ "endpoint": { "address": { "socket_address": {
                "address": way.to.as_str(), "port_value": way.port.number().get()
            } } } }] }]
        }
    });
    (name, value)
}

fn listener(name: &str, port: u16, inspect: bool, chains: &Value) -> Value {
    // The gateway tells who the visitor is.
    let mut filters = vec![json!({
        "name": "envoy.filters.listener.proxy_protocol",
        "typed_config": {
            "@type": format!("{TYPES}.extensions.filters.listener.proxy_protocol.v3.ProxyProtocol")
        }
    })];
    if inspect {
        filters.push(json!({
            "name": "envoy.filters.listener.tls_inspector",
            "typed_config": {
                "@type": format!("{TYPES}.extensions.filters.listener.tls_inspector.v3.TlsInspector")
            }
        }));
    }
    json!({
        "@type": format!("{TYPES}.config.listener.v3.Listener"),
        "name": name,
        "address": { "socket_address": { "address": "0.0.0.0", "port_value": port } },
        "per_connection_buffer_limit_bytes": 32768,
        "listener_filters": filters,
        "filter_chains": chains
    })
}

/// Sends everybody on to the encrypted website, except for an authority that wants
/// to see a proof.
fn plain(sites: &[Site], shown: &[Shown]) -> Value {
    let hosts: Vec<Value> = sites
        .iter()
        .map(|site| {
            let own = shown.iter().filter(|shown| shown.name == site.name);
            let mut routes: Vec<Value> = own.map(proof).collect();
            routes.push(json!({
                "match": { "prefix": "/" },
                "redirect": { "https_redirect": true }
            }));
            json!({ "name": site.name, "domains": names(site), "routes": routes })
        })
        .collect();
    // The web interface has a name of its own, but no website.
    let known = |one: &&Shown| sites.iter().any(|site| site.name == one.name);
    let others = shown.iter().filter(|one| !known(one)).map(|one| {
        json!({
            "name": one.name,
            "domains": [one.name, format!("{}:*", one.name)],
            "routes": [proof(one)]
        })
    });
    let hosts = hosts.into_iter().chain(others).collect();
    let [entry, _] = Site::entries();
    listener(
        "plain",
        entry.at.get(),
        false,
        &json!([{ "filters": [pages("plain", &hosts, Vec::new(), None)] }]),
    )
}

fn proof(shown: &Shown) -> Value {
    json!({
        "match": { "path": format!("/.well-known/acme-challenge/{}", shown.token) },
        "direct_response": { "status": 200, "body": { "inline_string": shown.answer } }
    })
}

/// Each name proves itself with its own certificate. Whoever asks for another
/// one is turned away before anything else happens.
fn secure(sites: &[Ready]) -> Value {
    let chains: Vec<Value> = sites.iter().map(chain).collect();
    let [_, entry] = Site::entries();
    listener("secure", entry.at.get(), true, &chains.into())
}

fn chain(ready: &Ready) -> Value {
    let site = &ready.site;
    let hosts = json!([{
        "name": site.name, "domains": names(site),
        "routes": routes(site)
    }, {
        // A browser uses one connection for all names of a certificate. This tells
        // it to open another one for this name.
        "name": "elsewhere", "domains": ["*"],
        "routes": [{ "match": { "prefix": "/" }, "direct_response": { "status": 421 } }]
    }]);
    let tls = format!("{TYPES}.extensions.transport_sockets.tls.v3.DownstreamTlsContext");
    json!({
        "name": site.name,
        "filter_chain_match": { "server_names": [site.name] },
        "transport_socket": {
            "name": "envoy.transport_sockets.tls",
            "typed_config": {
                "@type": tls,
                "common_tls_context": {
                    "tls_params": {
                        "tls_minimum_protocol_version": "TLSv1_3",
                        "tls_maximum_protocol_version": "TLSv1_3",
                        // The first one withstands quantum computers. Browsers
                        // that do not know it yet use the second one.
                        "ecdh_curves": ["X25519MLKEM768", "X25519"]
                    },
                    "tls_certificates": [{
                        "certificate_chain": { "inline_string": ready.certificate },
                        "private_key": { "inline_string": ready.key }
                    }],
                    "alpn_protocols": ["h2", "http/1.1"]
                }
            }
        },
        "filters": [pages(&site.name, &hosts, filters(ready), site.manner.silence_seconds)]
    })
}

/// How requests are read and passed on.
fn pages(name: &str, hosts: &Value, mut filters: Vec<Value>, silence: Option<u32>) -> Value {
    let http = format!("{TYPES}.extensions.filters.network.http_connection_manager.v3");
    let router = format!("{TYPES}.extensions.filters.http.router.v3.Router");
    let log = format!("{TYPES}.extensions.access_loggers.stream.v3.StdoutAccessLog");
    filters.push(json!({
        "name": "envoy.filters.http.router",
        "typed_config": { "@type": router }
    }));
    json!({
        "name": "envoy.filters.network.http_connection_manager",
        "typed_config": {
            "@type": format!("{http}.HttpConnectionManager"),
            "stat_prefix": name,
            "use_remote_address": true,
            "normalize_path": true,
            "server_header_transformation": "PASS_THROUGH",
            "request_headers_timeout": "10s",
            "stream_idle_timeout": format!("{}s", silence.unwrap_or(SILENCE)),
            "common_http_protocol_options": { "idle_timeout": "60s" },
            "http2_protocol_options": {
                "max_concurrent_streams": 100,
                "initial_stream_window_size": 65536,
                "initial_connection_window_size": 1_048_576
            },
            "upgrade_configs": [{ "upgrade_type": "websocket" }],
            "access_log": [{
                "name": "envoy.access_loggers.stdout",
                "typed_config": {
                    "@type": log,
                    "log_format": { "text_format_source": { "inline_string":
                        "%START_TIME% %DOWNSTREAM_REMOTE_ADDRESS_WITHOUT_PORT% %RESPONSE_CODE% \
                         %REQ(:METHOD)% %REQ(:AUTHORITY)% %REQ(:PATH)% %BYTES_SENT% B \
                         %DURATION% ms %RESPONSE_FLAGS%\n"
                    } }
                }
            }],
            "route_config": {
                "name": name,
                "virtual_hosts": hosts,
                // Both files are read independently, in any order.
                "validate_clusters": false,
                // The pages learn the address of the visitor from the usual
                // header. One that was brought along is replaced.
                "request_headers_to_add": [{
                    "header": {
                        "key": "x-forwarded-for",
                        "value": "%DOWNSTREAM_REMOTE_ADDRESS_WITHOUT_PORT%"
                    },
                    "append_action": "OVERWRITE_IF_EXISTS_OR_ADD"
                }]
            },
            "http_filters": filters
        }
    })
}

/// Some programs add the port to the name.
fn names(site: &Site) -> Vec<String> {
    vec![site.name.clone(), format!("{}:*", site.name)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready(name: &str, cube: &str) -> Ready {
        Ready {
            site: Site::parse(name, cube, "8080").unwrap(),
            certificate: format!("certificate of {name}"),
            key: format!("key of {name}"),
            visitors: Visitors::new(),
        }
    }

    fn file(sites: &[Ready], name: &str) -> Value {
        let all: Vec<Site> = sites.iter().map(|one| one.site.clone()).collect();
        let files = files(&all, sites, &[]);
        let data = &files.iter().find(|file| file.0 == name).unwrap().1;
        serde_json::from_slice(data).unwrap()
    }

    #[test]
    fn each_name_has_its_own_certificate_and_pages() {
        let sites = [ready("a.example.org", "web"), ready("b.example.org", "web")];
        let listeners = file(&sites, "listeners.json");
        let secure = &listeners["resources"][1];
        assert_eq!(secure["address"]["socket_address"]["port_value"], 8443);
        let chains = secure["filter_chains"].as_array().unwrap();
        assert_eq!(chains.len(), 2);
        assert_eq!(
            chains[1]["filter_chain_match"]["server_names"][0],
            "b.example.org"
        );
        assert!(chains[1].to_string().contains("key of b.example.org"));
        assert!(!chains[1].to_string().contains("a.example.org"));
        let clusters = file(&sites, "clusters.json");
        assert_eq!(clusters["resources"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn a_new_website_only_shows_its_proof() {
        let site = ready("new.example.org", "web").site;
        let shown = Shown {
            name: site.name.clone(),
            token: "abc".to_owned(),
            answer: "abc.def".to_owned(),
        };
        let files = files(&[site], &[], &[shown]);
        let data = &files.iter().find(|file| file.0 == "listeners.json");
        let data: Value = serde_json::from_slice(&data.unwrap().1).unwrap();
        let doors = data["resources"].as_array().unwrap();
        assert_eq!(doors.len(), 1);
        let text = doors[0].to_string();
        assert!(text.contains("/.well-known/acme-challenge/abc"));
        assert!(text.contains("abc.def"));
    }

    #[test]
    fn a_name_without_a_website_only_shows_its_proof() {
        let site = ready("www.example.org", "web").site;
        let shown = Shown {
            name: "qf.example.org".to_owned(),
            token: "abc".to_owned(),
            answer: "abc.def".to_owned(),
        };
        let door = plain(&[site], &[shown]).to_string();
        assert!(door.contains("qf.example.org:*") && door.contains("abc.def"));
    }

    #[test]
    fn without_a_website_nobody_is_received() {
        let listeners = file(&[], "listeners.json");
        assert_eq!(listeners["resources"], json!([]));
    }
}
