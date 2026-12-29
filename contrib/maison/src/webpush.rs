//! Web Push : message chiffré pour un seul navigateur (RFC 8291, « aes128gcm ») et signé par ce service (RFC 8292, VAPID).
//! Le service du navigateur transporte le message sans pouvoir le lire.

use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, ensure, Context, Result};
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use base64::Engine;
use reqwest::{StatusCode, Url};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
use ring::{aead, agreement, hkdf};
use serde_json::json;

const JETON_S: i64 = 12 * 3600;
/// Un téléphone éteint reçoit l'alarme s'il revient dans les quatre heures.
const GARDE_S: u32 = 4 * 3600;
/// Un seul bloc de 4096 octets, en-tête et sceau compris.
const CLAIR_MAX: usize = 3500;

/// Un navigateur abonné : son adresse chez le service de notification, et de quoi chiffrer pour lui.
#[derive(Clone)]
pub struct Destinataire {
    pub point: String,
    pub cle: Vec<u8>,
    pub secret: Vec<u8>,
}

impl Destinataire {
    pub fn lire(point: &str, cle: &str, secret: &str, hotes: &[String]) -> Result<Self> {
        adresse(point, hotes)?;
        let (cle, secret) = (B64.decode(cle.trim_end_matches('='))?, B64.decode(secret.trim_end_matches('='))?);
        ensure!(cle.len() == 65 && cle[0] == 4 && secret.len() == 16, "clés de l'abonnement");
        Ok(Self { point: point.into(), cle, secret })
    }
}

/// Le service n'écrit qu'aux services de notification connus : une page ne peut pas lui faire appeler autre chose.
fn adresse(point: &str, hotes: &[String]) -> Result<Url> {
    let u = Url::parse(point)?;
    let hote = u.host_str().unwrap_or("");
    let connu = hotes.iter().any(|h| hote == h || hote.strip_suffix(h.as_str()).is_some_and(|x| x.ends_with('.')));
    // Le banc d'essai a son propre service de notification, sur ce poste.
    let local = hote == "127.0.0.1" && u.scheme() == "http";
    ensure!(point.len() <= 1024 && connu && (local || (u.scheme() == "https" && u.port().is_none())) && u.username().is_empty(), "service de notification inconnu");
    Ok(u)
}

struct Octets(usize);
impl hkdf::KeyType for Octets {
    fn len(&self) -> usize {
        self.0
    }
}
fn deriver<const N: usize>(prk: &hkdf::Prk, quoi: &[&[u8]]) -> Result<[u8; N]> {
    let mut x = [0; N];
    prk.expand(quoi, Octets(N)).and_then(|o| o.fill(&mut x)).map_err(|_| anyhow!("dérivation"))?;
    Ok(x)
}

pub fn chiffrer(d: &Destinataire, clair: &[u8]) -> Result<Vec<u8>> {
    ensure!(clair.len() <= CLAIR_MAX, "message trop long");
    let hasard = SystemRandom::new();
    let non = |quoi: &'static str| move |_: ring::error::Unspecified| anyhow!(quoi);
    let mienne = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &hasard).map_err(non("clé"))?;
    let publique = mienne.compute_public_key().map_err(non("clé"))?.as_ref().to_vec();
    let mut sel = [0; 16];
    hasard.fill(&mut sel).map_err(non("hasard"))?;
    let pair = agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, &d.cle);
    let commun: [u8; 32] = agreement::agree_ephemeral(mienne, &pair, |s| deriver(&hkdf::Salt::new(hkdf::HKDF_SHA256, &d.secret).extract(s), &[b"WebPush: info\0", &d.cle, &publique])).map_err(non("clé de l'abonnement"))??;
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &sel).extract(&commun);
    let (cle, unique): ([u8; 16], [u8; 12]) = (deriver(&prk, &[b"Content-Encoding: aes128gcm\0"])?, deriver(&prk, &[b"Content-Encoding: nonce\0"])?);
    let cle = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &cle).map_err(non("clé"))?);
    // « 2 » : dernier bloc.
    let mut bloc = [clair, &[2]].concat();
    cle.seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(unique), aead::Aad::empty(), &mut bloc).map_err(non("chiffrement"))?;
    Ok([&sel[..], &4096u32.to_be_bytes(), &[publique.len() as u8], &publique, &bloc].concat())
}

#[derive(Debug, PartialEq)]
pub enum Envoi {
    Pris,
    /// Le navigateur s'est désabonné : ne plus jamais lui écrire.
    Fini,
    Refuse(String),
}

pub struct Expediteur {
    paire: EcdsaKeyPair,
    contact: String,
    http: reqwest::Client,
}

impl Expediteur {
    /// La clé qui signe naît au premier démarrage et reste sur le Pi5 : la perdre, c'est réabonner chaque appareil.
    pub fn ouvrir(fichier: &Path, contact: &str) -> Result<Self> {
        let hasard = SystemRandom::new();
        let octets = match std::fs::read(fichier) {
            Ok(x) => x,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let x = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &hasard).map_err(|_| anyhow!("clé"))?;
                garder(fichier, x.as_ref()).with_context(|| fichier.display().to_string())?;
                x.as_ref().to_vec()
            }
            Err(e) => return Err(e).with_context(|| fichier.display().to_string()),
        };
        let paire = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &octets, &hasard).map_err(|e| anyhow!("{} : {e}", fichier.display()))?;
        let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(10)).build()?;
        Ok(Self { paire, contact: contact.into(), http })
    }

    /// Clé publique, que chaque navigateur demande pour s'abonner.
    pub fn publique(&self) -> String {
        B64.encode(self.paire.public_key().as_ref())
    }

    fn jeton(&self, origine: &str) -> Result<String> {
        // L'heure vraie, même au banc d'essai : le service de notification la contrôle.
        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs() as i64;
        let corps = format!("{}.{}", B64.encode(r#"{"typ":"JWT","alg":"ES256"}"#), B64.encode(json!({"aud": origine, "exp": ts + JETON_S, "sub": self.contact}).to_string()));
        let s = self.paire.sign(&SystemRandom::new(), corps.as_bytes()).map_err(|_| anyhow!("signature"))?;
        Ok(format!("{corps}.{}", B64.encode(s.as_ref())))
    }

    /// Un essai. L'adresse du navigateur ne figure dans aucun message d'erreur : la connaître, c'est pouvoir le déranger.
    pub async fn envoyer(&self, d: &Destinataire, message: &[u8]) -> Envoi {
        let preparer = || -> Result<_> {
            let u = Url::parse(&d.point)?;
            let jeton = self.jeton(&u.origin().ascii_serialization())?;
            Ok(self.http.post(u).header("authorization", format!("vapid t={jeton}, k={}", self.publique())).header("content-type", "application/octet-stream").header("content-encoding", "aes128gcm").header("ttl", GARDE_S).header("urgency", "high").body(chiffrer(d, message)?))
        };
        let r = match preparer() {
            Ok(r) => r.send().await,
            Err(e) => return Envoi::Refuse(e.to_string()),
        };
        match r {
            Ok(r) if r.status().is_success() => Envoi::Pris,
            Ok(r) if matches!(r.status(), StatusCode::NOT_FOUND | StatusCode::GONE) => Envoi::Fini,
            Ok(r) => Envoi::Refuse(format!("réponse {}", r.status().as_u16())),
            Err(e) => Envoi::Refuse(if e.is_timeout() { "pas de réponse en 10 s".into() } else { "service de notification injoignable".into() }),
        }
    }
}

/// Lisible par ce service seulement.
fn garder(fichier: &Path, octets: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(fichier)?;
    f.write_all(octets)?;
    f.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hotes() -> Vec<String> {
        crate::config::essai().notifications.hotes
    }

    #[test]
    fn services_de_notification_connus() {
        for bon in ["https://fcm.googleapis.com/fcm/send/abc", "https://web.push.apple.com/Qx", "https://updates.push.services.mozilla.com/wpush/v2/g", "https://wns2-par02p.notify.windows.com/w/?token=B"] {
            assert!(adresse(bon, &hotes()).is_ok(), "{bon}");
        }
        for mauvais in ["http://fcm.googleapis.com/x", "https://192.168.1.1/x", "https://evilfcm.googleapis.com.exemple.org/", "https://xfcm.googleapis.com/", "https://fcm.googleapis.com:8443/", "https://a@fcm.googleapis.com/", "http://127.0.0.1:8080/api", "https://127.0.0.1/", "x"] {
            assert!(adresse(mauvais, &hotes()).is_err(), "{mauvais}");
        }
        let long = format!("https://fcm.googleapis.com/{}", "a".repeat(1100));
        assert!(adresse(&long, &hotes()).is_err());
    }

    /// Le déchiffrement par une autre bibliothèque est au banc (essai `notifications`).
    #[test]
    fn bloc_chiffre() {
        let k = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &SystemRandom::new()).unwrap();
        let cle = B64.encode(k.compute_public_key().unwrap().as_ref());
        let d = Destinataire::lire("https://fcm.googleapis.com/x", &cle, &B64.encode([7; 16]), &hotes()).unwrap();
        let (a, b) = (chiffrer(&d, b"bonjour").unwrap(), chiffrer(&d, b"bonjour").unwrap());
        assert_eq!((a.len(), &a[16..21]), (16 + 4 + 1 + 65 + 8 + 16, &[0, 0, 16, 0, 65][..]));
        assert_ne!(a, b, "sel et clé neufs à chaque message");
        assert!(chiffrer(&d, &[0; CLAIR_MAX + 1]).is_err());
        for (c, s) in [("AAAA", B64.encode([7; 16])), (cle.as_str(), "AAAA".into()), ("é", "x".into())] {
            assert!(Destinataire::lire("https://fcm.googleapis.com/x", c, &s, &hotes()).is_err());
        }
    }

    #[test]
    fn cle_gardee_entre_deux_demarrages() {
        let f = std::env::temp_dir().join(format!("maison-cle-{}", std::process::id()));
        let _ = std::fs::remove_file(&f);
        let (a, b) = (Expediteur::ouvrir(&f, "mailto:x@example.com").unwrap(), Expediteur::ouvrir(&f, "mailto:x@example.com").unwrap());
        assert_eq!((a.publique(), a.publique().len()), (b.publique(), 87));
        assert_eq!(a.jeton("https://fcm.googleapis.com").unwrap().split('.').count(), 3);
        std::fs::write(&f, b"abime").unwrap();
        assert!(Expediteur::ouvrir(&f, "x").is_err(), "une clé abîmée n'est jamais remplacée en silence");
        let _ = std::fs::remove_file(&f);
    }
}
