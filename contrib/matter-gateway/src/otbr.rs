//! État des routeurs de bordure OTBR (ESP32-S3 + H2) par leur API REST
//! (`GET /node`, compatible ot-br-posix). LECTURE SEULE, et jamais
//! `/node/dataset/*` : le jeu de données Thread contient la clé du réseau.

use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value as Json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::config::OtbrConfig;

/// Taille maximale lue (la réponse fait environ 300 octets).
const MAX_RESPONSE: usize = 16 * 1024;

fn role_name(state: u64) -> &'static str {
    match state {
        0 => "disabled",
        1 => "detached",
        2 => "child",
        3 => "router",
        4 => "leader",
        _ => "unknown",
    }
}

/// Sépare l'en-tête HTTP du corps et vérifie le code 200.
///
/// # Errors
/// Réponse tronquée, code différent de 200.
pub fn http_body(raw: &[u8]) -> Result<&[u8]> {
    let end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| anyhow!("réponse HTTP sans fin d'en-tête"))?;
    let head = std::str::from_utf8(&raw[..end]).context("en-tête HTTP non UTF-8")?;
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .ok_or_else(|| anyhow!("ligne d'état HTTP illisible"))?;
    if status != 200 {
        bail!("HTTP {status}");
    }
    let body = &raw[end + 4..];
    let len = head.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case("content-length").then(|| v.trim().parse::<usize>().ok())?
    });
    match len {
        Some(n) if body.len() < n => bail!("corps HTTP tronqué ({} / {n} octets)", body.len()),
        Some(n) => Ok(&body[..n]),
        None => Ok(body),
    }
}

/// Champs publiés à partir de la réponse `/node`. L'`ExtPanId`, l'adresse RLOC
/// (préfixe mesh-local) et tout le jeu de données sont volontairement omis.
///
/// # Errors
/// JSON invalide ou champ `State` absent.
pub fn parse_node(body: &[u8]) -> Result<Json> {
    let n: Json = serde_json::from_slice(body).context("JSON /node invalide")?;
    let state = n
        .get("State")
        .and_then(Json::as_u64)
        .ok_or_else(|| anyhow!("champ State absent"))?;
    let leader = n.get("LeaderData");
    Ok(json!({
        "state": state,
        "role": role_name(state),
        "network_name": n.get("NetworkName").and_then(Json::as_str),
        "ext_address": n.get("ExtAddress").and_then(Json::as_str).map(str::to_ascii_lowercase),
        "rloc16": n.get("Rloc16").and_then(Json::as_u64),
        "partition_id": leader.and_then(|l| l.get("PartitionId")).and_then(Json::as_u64),
        "leader_router_id": leader.and_then(|l| l.get("LeaderRouterId")).and_then(Json::as_u64),
        "num_routers": n.get("NumOfRouter").and_then(Json::as_u64),
    }))
}

/// Requête HTTP/1.0 minimale (l'OTBR ferme la connexion après la réponse).
///
/// # Errors
/// Connexion, délai dépassé, réponse invalide.
pub async fn fetch_node(host: &str, port: u16, timeout: Duration) -> Result<Json> {
    tokio::time::timeout(timeout, async {
        let mut s = TcpStream::connect((host, port)).await.context("connexion")?;
        let req = format!(
            "GET /node HTTP/1.0\r\nHost: {host}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
        );
        s.write_all(req.as_bytes()).await.context("envoi")?;
        let mut raw = Vec::with_capacity(1024);
        let mut buf = [0u8; 2048];
        loop {
            let n = s.read(&mut buf).await.context("lecture")?;
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
            if raw.len() > MAX_RESPONSE {
                bail!("réponse trop longue");
            }
            // Corps complet selon Content-Length : inutile d'attendre la fermeture.
            if let Ok(body) = http_body(&raw) {
                if let Ok(j) = parse_node(body) {
                    return Ok(j);
                }
            }
        }
        parse_node(http_body(&raw)?)
    })
    .await
    .map_err(|_| anyhow!("pas de réponse en {} s", timeout.as_secs()))?
}

/// État publié d'un OTBR (`<prefix>/otbr/<name>/state`).
#[must_use]
pub fn status_json(cfg: &OtbrConfig, now: u64, result: &Result<Json>, last_ok: Option<u64>) -> Json {
    let mut j = json!({
        "name": cfg.name,
        "host": cfg.host,
        "location": cfg.location,
        "checked_at": now,
        "last_ok": last_ok,
    });
    match result {
        Ok(node) => {
            j["online"] = json!(true);
            if let (Some(dst), Some(src)) = (j.as_object_mut(), node.as_object()) {
                for (k, v) in src {
                    dst.insert(k.clone(), v.clone());
                }
            }
        }
        Err(e) => {
            j["online"] = json!(false);
            j["error"] = json!(format!("{e:#}"));
        }
    }
    j
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = "{\"NetworkName\":\"Essai\",\"ExtPanId\":\"0011223344556677\",\"ExtAddress\":\"A1B2C3D4E5F60718\",\"RlocAddress\":\"fd00::ff:fe00:cc00\",\"LeaderData\":{\"PartitionId\":42,\"LeaderRouterId\":55},\"State\":3,\"Rloc16\":52224,\"NumOfRouter\":8}";

    fn raw() -> Vec<u8> {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{BODY}",
            BODY.len()
        )
        .into_bytes()
    }

    #[test]
    fn node_response_is_parsed_without_dataset_fields() {
        let raw = raw();
        let body = http_body(&raw).expect("body");
        let j = parse_node(body).expect("node");
        assert_eq!(j["role"], json!("router"));
        assert_eq!(j["partition_id"], json!(42));
        assert_eq!(j["leader_router_id"], json!(55));
        assert_eq!(j["num_routers"], json!(8));
        assert_eq!(j["ext_address"], json!("a1b2c3d4e5f60718"));
        let s = j.to_string();
        assert!(!s.contains("0011223344556677"), "ExtPanId ne doit pas être publié");
        assert!(!s.contains("fd00::"), "adresse RLOC non publiée");
    }

    #[test]
    fn truncated_or_failed_responses_are_errors() {
        let raw = raw();
        assert!(http_body(&raw[..raw.len() - 5]).is_err());
        assert!(http_body(b"HTTP/1.1 404 Not Found\r\n\r\n").is_err());
        assert!(http_body(b"HTTP/1.1 200 OK\r\n").is_err());
        assert!(parse_node(b"{\"NetworkName\":\"x\"}").is_err());
    }

    #[test]
    fn status_marks_offline_with_error() {
        let cfg = OtbrConfig {
            name: "otbr-1".into(),
            host: "192.0.2.1".into(),
            port: 80,
            location: "RDC".into(),
        };
        let off = status_json(&cfg, 100, &Err(anyhow!("pas de réponse en 5 s")), Some(40));
        assert_eq!(off["online"], json!(false));
        assert_eq!(off["last_ok"], json!(40));
        assert!(off["error"].as_str().unwrap_or("").contains("5 s"));
        let raw = raw();
        let on = status_json(&cfg, 100, &parse_node(http_body(&raw).expect("b")), Some(100));
        assert_eq!(on["online"], json!(true));
        assert_eq!(on["role"], json!("router"));
        assert_eq!(on["location"], json!("RDC"));
    }
}
