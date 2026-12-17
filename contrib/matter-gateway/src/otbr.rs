//! État des routeurs de bordure OTBR (ESP32-S3 + H2) par leur API REST
//! (`GET /node`, compatible ot-br-posix). LECTURE SEULE.
//!
//! Le jeu de données Thread actif (`GET /node/dataset/active`) contient la clé du réseau : il
//! n'est lu que pendant une mise en service Bluetooth, pour être remis à l'appareil, et reste en
//! mémoire. Jamais journalisé, publié ni écrit ; les erreurs n'en citent jamais le contenu.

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

/// Corps de la réponse s'il est complet : code 200 et longueur annoncée atteinte.
fn complete_body(raw: &[u8]) -> Option<&[u8]> {
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&raw[..end]).ok()?;
    let announced = head.lines().any(|l| {
        l.split_once(':')
            .is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
    });
    if announced {
        http_body(raw).ok()
    } else {
        None
    }
}

fn hex_val(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        _ => c - b'A' + 10,
    }
}

/// Jeu de données hexadécimal -> octets (l'erreur ne cite jamais le contenu).
///
/// # Errors
/// Texte vide, de longueur impaire ou supérieure à 254 octets, ou non hexadécimal.
pub fn dataset_from_hex(body: &[u8]) -> Result<Vec<u8>> {
    let s = body.trim_ascii();
    let s = s
        .strip_prefix(b"\"")
        .and_then(|x| x.strip_suffix(b"\""))
        .unwrap_or(s);
    if s.is_empty() || !s.len().is_multiple_of(2) || s.len() > 2 * 254 || !s.iter().all(u8::is_ascii_hexdigit) {
        bail!("jeu de données reçu invalide (hexadécimal attendu)");
    }
    Ok(s.chunks_exact(2).map(|c| (hex_val(c[0]) << 4) | hex_val(c[1])).collect())
}

/// Jeu de données Thread actif d'un OTBR (TLV) : `GET /node/dataset/active` avec
/// `Accept: text/plain`. SECRET : voir l'en-tête du module.
///
/// # Errors
/// Connexion, délai dépassé, réponse HTTP différente de 200, contenu invalide.
pub async fn fetch_active_dataset(host: &str, port: u16, timeout: Duration) -> Result<Vec<u8>> {
    tokio::time::timeout(timeout, async {
        let mut s = TcpStream::connect((host, port)).await.context("connexion")?;
        let req = format!(
            "GET /node/dataset/active HTTP/1.0\r\nHost: {host}\r\nAccept: text/plain\r\nConnection: close\r\n\r\n"
        );
        s.write_all(req.as_bytes()).await.context("envoi")?;
        let mut raw = Vec::with_capacity(512);
        let mut buf = [0u8; 1024];
        loop {
            let n = s.read(&mut buf).await.context("lecture")?;
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
            if raw.len() > MAX_RESPONSE {
                bail!("réponse trop longue");
            }
            if let Some(body) = complete_body(&raw) {
                return dataset_from_hex(body);
            }
        }
        dataset_from_hex(http_body(&raw)?)
    })
    .await
    .map_err(|_| anyhow!("pas de réponse en {} s", timeout.as_secs()))?
}

/// Champs non secrets d'un jeu de données, une fois vérifiée la présence des TLV sans lesquels
/// l'appareil ne pourrait pas rejoindre le réseau.
#[derive(Debug, PartialEq, Eq)]
pub struct DatasetSummary {
    pub network_name: String,
    pub channel: u16,
}

/// # Errors
/// TLV tronqué, clé de taille inattendue, TLV indispensable absent.
pub fn dataset_summary(tlvs: &[u8]) -> Result<DatasetSummary> {
    let mut seen = [false; 256];
    let mut network_name = String::new();
    let mut channel = None;
    let mut i = 0;
    while i < tlvs.len() {
        let t = tlvs[i];
        let len = usize::from(*tlvs.get(i + 1).ok_or_else(|| anyhow!("jeu de données : TLV tronqué"))?);
        let v = tlvs
            .get(i + 2..i + 2 + len)
            .ok_or_else(|| anyhow!("jeu de données : TLV tronqué"))?;
        seen[usize::from(t)] = true;
        match t {
            0 if len == 3 => channel = Some(u16::from_be_bytes([v[1], v[2]])),
            3 => network_name = String::from_utf8_lossy(v).into_owned(),
            5 if len != 16 => bail!("jeu de données : clé du réseau de taille inattendue"),
            _ => {}
        }
        i += 2 + len;
    }
    for (t, what) in [
        (0, "canal"),
        (1, "PAN ID"),
        (2, "Extended PAN ID"),
        (3, "nom du réseau"),
        (5, "clé du réseau"),
        (7, "préfixe mesh-local"),
        (14, "horodatage actif"),
    ] {
        if !seen[t] {
            bail!("jeu de données : {what} absent");
        }
    }
    Ok(DatasetSummary {
        network_name,
        channel: channel.ok_or_else(|| anyhow!("jeu de données : canal illisible"))?,
    })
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

    /// Jeu de données factice (clé 00…0F) : canal 15, réseau « Essai ».
    const DATASET: &str = "0e080000000000010000000300000f35060004001fffe00208001122334455667707\
                           08fd00000000000000051000010203040506070809\
                           0a0b0c0d0e0f030545737361690102abcd0410000102030405060708090a0b0c0d0e0f\
                           0c0402a0f7f8";

    #[test]
    fn dataset_hex_is_decoded_and_checked() {
        let bytes = dataset_from_hex(format!(" {DATASET}\r\n").as_bytes()).expect("hex");
        assert_eq!(dataset_from_hex(format!("\"{DATASET}\"").as_bytes()).expect("guillemets"), bytes);
        let s = dataset_summary(&bytes).expect("résumé");
        assert_eq!(s, DatasetSummary { network_name: "Essai".into(), channel: 15 });
        // Clé absente : refusé.
        let no_key: Vec<u8> = {
            let mut v = Vec::new();
            let mut i = 0;
            while i < bytes.len() {
                let len = usize::from(bytes[i + 1]);
                if bytes[i] != 5 {
                    v.extend_from_slice(&bytes[i..i + 2 + len]);
                }
                i += 2 + len;
            }
            v
        };
        assert!(dataset_summary(&no_key).unwrap_err().to_string().contains("clé du réseau absent"));
        assert!(dataset_summary(&bytes[..bytes.len() - 1]).is_err(), "TLV tronqué");
    }

    #[test]
    fn dataset_errors_never_quote_the_content() {
        for bad in ["0e0800zz", "0e0", "", "\u{e9}\u{e9}"] {
            let e = dataset_from_hex(bad.as_bytes()).unwrap_err().to_string();
            assert!(!e.contains("0e08") && !e.contains("zz"), "{e}");
        }
        assert!(dataset_from_hex("00".repeat(255).as_bytes()).is_err(), "plus de 254 octets");
    }

    #[test]
    fn dataset_body_waits_for_announced_length() {
        let full = format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{DATASET}", DATASET.len());
        assert!(complete_body(&full.as_bytes()[..full.len() - 4]).is_none());
        assert_eq!(complete_body(full.as_bytes()), Some(DATASET.as_bytes()));
        assert!(complete_body(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n").is_none());
        assert!(complete_body(format!("HTTP/1.1 200 OK\r\n\r\n{DATASET}").as_bytes()).is_none());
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
