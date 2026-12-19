use base64::{engine::general_purpose, Engine as _};
use serde_json::Value;

pub fn backend_for_config(config: &str) -> &'static str {
    let Ok(url) = url::Url::parse(config.split('#').next().unwrap_or(config)) else {
        return "sing-box";
    };

    let query_value = |names: &[&str]| {
        url.query_pairs()
            .find(|(key, value)| {
                names.iter().any(|name| key.eq_ignore_ascii_case(name)) && !value.is_empty()
            })
            .map(|(_, value)| value.into_owned())
            .unwrap_or_default()
    };
    let has_query_key = |names: &[&str]| {
        url.query_pairs()
            .any(|(key, _)| names.iter().any(|name| key.eq_ignore_ascii_case(name)))
    };

    let xray_only_tls_extensions = || {
        let pcs = query_value(&["pcs", "pinnedPeerCertSha256"]);
        let vcn = query_value(&["vcn", "verifyPeerCertByName"]);
        let ech = query_value(&["ech"]);
        !pcs.is_empty() || !vcn.is_empty() || ech.contains("://")
    };

    let transport = query_value(&["type", "network"]).to_ascii_lowercase();
    let security = query_value(&["security"]).to_ascii_lowercase();
    let scheme = url.scheme().to_ascii_lowercase();

    if matches!(scheme.as_str(), "socks4" | "socks4a") {
        return "sing-box";
    }
    if matches!(scheme.as_str(), "http" | "socks" | "socks5" | "socks5h") {
        return "xray";
    }
    if scheme == "tuic" {
        return "sing-box";
    }

    if scheme == "vmess" {
        if let Some(value) = decode_vmess(config) {
            let network = value
                .get("net")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();

            if matches!(network.as_str(), "xhttp" | "splithttp" | "kcp" | "mkcp") {
                return "xray";
            }
            if network == "quic" {
                return "sing-box";
            }

            if network == "grpc" {
                let mode = value
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let has_authority = ["authority", "host"].iter().any(|key| {
                    value
                        .get(*key)
                        .and_then(Value::as_str)
                        .is_some_and(|item| !item.is_empty())
                });

                if mode == "multi" || has_authority {
                    return "xray";
                }
            }

            let has_certificate_extension = ["pcs", "vcn"].iter().any(|key| {
                value
                    .get(*key)
                    .and_then(Value::as_str)
                    .is_some_and(|item| !item.is_empty())
            });
            let ech = value
                .get("ech")
                .and_then(Value::as_str)
                .unwrap_or("")
                .replace(' ', "+");
            if has_certificate_extension || ech.contains("://") {
                return "xray";
            }
        }
    }

    let legacy_raw_http = (transport.is_empty() || transport == "tcp" || transport == "raw")
        && query_value(&["headerType"]).eq_ignore_ascii_case("http");
    if legacy_raw_http && !xray_only_tls_extensions() {
        return "sing-box";
    }

    if matches!(transport.as_str(), "xhttp" | "splithttp" | "kcp" | "mkcp") {
        return "xray";
    }
    if transport == "quic" {
        return "sing-box";
    }
    if transport == "grpc"
        && (has_query_key(&["authority", "host"])
            || query_value(&["mode"]).eq_ignore_ascii_case("multi"))
    {
        return "xray";
    }

    if xray_only_tls_extensions() {
        return "xray";
    }

    if matches!(scheme.as_str(), "hysteria2" | "hy2") && has_query_key(&["pinSHA256"]) {
        return "xray";
    }

    if scheme == "vless" {
        let flow = query_value(&["flow"]).to_ascii_lowercase();
        if !flow.is_empty() && flow != "xtls-rprx-vision" {
            return "xray";
        }

        if has_query_key(&["fm", "finalmask"]) {
            return "xray";
        }
        let encryption = query_value(&["encryption"]);
        if !encryption.is_empty() && !encryption.eq_ignore_ascii_case("none") {
            return "xray";
        }
        if !query_value(&["extra"]).is_empty() {
            return "xray";
        }
    }

    if security == "reality" {
        return "fallback";
    }

    "sing-box"
}

pub(crate) fn decode_vmess(config: &str) -> Option<Value> {
    let payload = config.split_once("://")?.1.split('#').next()?.trim();
    let mut candidates = vec![payload.to_string()];
    let normalized = payload.replace('-', "+").replace('_', "/");
    if normalized != payload {
        candidates.push(normalized);
    }

    for candidate in candidates {
        let mut padded = candidate;
        while !padded.len().is_multiple_of(4) {
            padded.push('=');
        }

        let Ok(decoded) = general_purpose::STANDARD.decode(padded) else {
            continue;
        };
        let Ok(value) = serde_json::from_slice::<Value>(&decoded) else {
            continue;
        };
        if value.is_object() {
            return Some(value);
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::backend_for_config;

    #[test]
    fn routes_hysteria2_aliases_to_sing_box_by_default() {
        for scheme in ["hysteria2", "hy2"] {
            let config = format!("{scheme}://example.com:443");
            assert_eq!(backend_for_config(&config), "sing-box");
        }
    }

    #[test]
    fn keeps_hysteria2_pin_sha256_on_xray() {
        for scheme in ["hysteria2", "hy2"] {
            let config = format!("{scheme}://example.com:443?pinSHA256=abc");
            assert_eq!(backend_for_config(&config), "xray");
        }
    }
}
