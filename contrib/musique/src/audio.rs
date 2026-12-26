//! Lecture d'un fichier audio : étiquettes et pochette (lofty), puis décodage complet
//! (symphonia) pour le volume EBU R128, le pic vrai et l'empreinte du son.

use std::fs::File;
use std::path::Path;

use ebur128::{EbuR128, Mode};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::PictureType;
use lofty::tag::{Accessor, ItemKey};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as ErreurSon;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

pub const EXTENSIONS: [&str; 9] = ["mp3", "flac", "m4a", "mp4", "aac", "wav", "aif", "aiff", "ogg"];

pub fn extension(p: &Path) -> Option<String> {
    let e = p.extension()?.to_str()?.to_lowercase();
    EXTENSIONS.contains(&e.as_str()).then_some(e)
}

#[derive(Debug, Default, Clone)]
pub struct Etiquettes {
    pub titre: String,
    pub artiste: Option<String>,
    pub artiste_album: Option<String>,
    pub album: Option<String>,
    pub piste: Option<u32>,
    pub disque: Option<u32>,
    pub annee: Option<u32>,
    pub genre: Option<String>,
    pub duree_ms: i64,
    pub hz: Option<u32>,
    pub bits: Option<u8>,
    pub voies: Option<u8>,
    pub debit_kbps: Option<u32>,
    /// Type MIME et image de la pochette.
    pub pochette: Option<(String, Vec<u8>)>,
}

fn propre(s: impl AsRef<str>) -> Option<String> {
    let s = s.as_ref().trim_matches(|c: char| c.is_whitespace() || c == '\0');
    (!s.is_empty()).then(|| s.to_string())
}

fn nom_sans_extension(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Étiquettes du fichier ; sans titre écrit, le nom du fichier en tient lieu.
pub fn etiquettes(p: &Path) -> anyhow::Result<Etiquettes> {
    let f = lofty::probe::Probe::open(p)?.guess_file_type()?.read()?;
    let pr = f.properties();
    let mut e = Etiquettes {
        titre: nom_sans_extension(p),
        duree_ms: pr.duration().as_millis() as i64,
        hz: pr.sample_rate(),
        bits: pr.bit_depth(),
        voies: pr.channels(),
        debit_kbps: pr.audio_bitrate(),
        ..Default::default()
    };
    if let Some(t) = f.primary_tag().or_else(|| f.first_tag()) {
        if let Some(x) = t.title().and_then(propre) {
            e.titre = x;
        }
        e.artiste = t.artist().and_then(propre);
        e.artiste_album = t.get_string(&ItemKey::AlbumArtist).and_then(propre);
        e.album = t.album().and_then(propre);
        e.genre = t.genre().and_then(propre);
        e.piste = t.track().filter(|n| *n > 0);
        e.disque = t.disk().filter(|n| *n > 0);
        e.annee = t.year().filter(|n| *n > 0);
        let images = t.pictures();
        let image = images.iter().find(|i| i.pic_type() == PictureType::CoverFront).or_else(|| images.first());
        e.pochette = image.and_then(|i| Some((type_image(i.data())?.to_string(), i.data().to_vec())));
    }
    Ok(e)
}

/// Type d'après les premiers octets : l'étiquette du fichier n'est pas crue sur parole, et
/// seules des images matricielles sont servies (jamais de SVG).
pub fn type_image(d: &[u8]) -> Option<&'static str> {
    match d {
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub struct Son {
    /// Volume intégré (LUFS) ; absent pour un silence ou un extrait trop court.
    pub lufs: Option<f64>,
    /// Pic vrai (dBTP).
    pub pic_db: Option<f64>,
    /// Empreinte des échantillons décodés : la même pour deux copies du même son, même si
    /// leurs étiquettes diffèrent.
    pub empreinte: String,
    pub duree_ms: i64,
    /// Longueur exacte, en échantillons par voie.
    pub trames: i64,
    /// Paquets illisibles sautés.
    pub erreurs: u32,
}

/// Décode tout le fichier et donne les échantillons entrelacés, bloc par bloc :
/// `(fréquence, voies, échantillons)` ; la fonction renvoie faux pour s'arrêter là. Renvoie le nombre de paquets illisibles sautés.
pub fn decoder(p: &Path, mut f: impl FnMut(u32, usize, &[f32]) -> anyhow::Result<bool>) -> anyhow::Result<u32> {
    let mss = MediaSourceStream::new(Box::new(File::open(p)?), Default::default());
    let mut indice = Hint::new();
    if let Some(e) = extension(p) {
        indice.with_extension(&e);
    }
    let options = FormatOptions { enable_gapless: true, ..Default::default() };
    let mut format =
        symphonia::default::get_probe().format(&indice, mss, &options, &MetadataOptions::default())?.format;
    let piste = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL && t.codec_params.sample_rate.is_some())
        .ok_or_else(|| anyhow::anyhow!("aucune piste audio"))?;
    let id = piste.id;
    let mut decodeur = symphonia::default::get_codecs().make(&piste.codec_params, &DecoderOptions::default())?;
    let mut tampon: Option<SampleBuffer<f32>> = None;
    let mut premier: Option<(u32, usize)> = None;
    let mut erreurs = 0;
    loop {
        let paquet = match format.next_packet() {
            Ok(x) => x,
            Err(ErreurSon::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(ErreurSon::ResetRequired) => break,
            Err(e) => return Err(e.into()),
        };
        if paquet.track_id() != id {
            continue;
        }
        let son = match decodeur.decode(&paquet) {
            Ok(s) => s,
            Err(ErreurSon::DecodeError(_)) => {
                erreurs += 1;
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        let spec = *son.spec();
        let voies = spec.channels.count();
        if son.frames() == 0 || voies == 0 {
            continue;
        }
        anyhow::ensure!(*premier.get_or_insert((spec.rate, voies)) == (spec.rate, voies), "le format change au milieu du fichier");
        if tampon.as_ref().is_none_or(|t| t.capacity() < son.capacity() * voies) {
            tampon = Some(SampleBuffer::new(son.capacity() as u64, spec));
        }
        let t = tampon.as_mut().expect("tampon créé");
        t.copy_interleaved_ref(son);
        if !f(spec.rate, voies, t.samples())? {
            break;
        }
    }
    anyhow::ensure!(premier.is_some(), "aucun son décodé");
    Ok(erreurs)
}

/// Volume, pic et empreinte de tout le fichier.
pub fn analyser(p: &Path) -> anyhow::Result<Son> {
    let mut mesure: Option<(EbuR128, u32, usize)> = None;
    let mut hache = blake3::Hasher::new();
    let mut octets: Vec<u8> = Vec::new();
    let mut trames = 0u64;
    let erreurs = decoder(p, |hz, voies, ech| {
        if mesure.is_none() {
            mesure = Some((EbuR128::new(voies as u32, hz, Mode::I | Mode::TRUE_PEAK)?, hz, voies));
        }
        mesure.as_mut().expect("mesure créée").0.add_frames_f32(ech)?;
        trames += (ech.len() / voies) as u64;
        octets.clear();
        octets.extend(ech.iter().flat_map(|x| x.to_le_bytes()));
        hache.update(&octets);
        Ok(true)
    })?;
    let (m, hz, voies) = mesure.ok_or_else(|| anyhow::anyhow!("aucun son décodé"))?;
    hache.update(&hz.to_le_bytes());
    let pic = (0..voies as u32).filter_map(|c| m.true_peak(c).ok()).fold(0.0, f64::max);
    Ok(Son {
        lufs: m.loudness_global().ok().filter(|x| x.is_finite()),
        pic_db: (pic > 0.0).then(|| 20.0 * pic.log10()),
        empreinte: hache.finalize().to_hex().to_string(),
        duree_ms: (trames * 1000 / u64::from(hz)) as i64,
        trames: trames as i64,
        erreurs,
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// WAV 16 bits stéréo : sinus de 1 kHz, avec un commentaire dont la valeur change.
    pub fn wav(p: &Path, amplitude: f64, secondes: u32, note: &str) {
        let hz = 48_000u32;
        let mut son = Vec::new();
        for i in 0..hz * secondes {
            let x = amplitude * (2.0 * std::f64::consts::PI * 1000.0 * f64::from(i) / f64::from(hz)).sin();
            let v = ((x * 32767.0).round() as i16).to_le_bytes();
            son.extend(v);
            son.extend(v);
        }
        let mut n = note.as_bytes().to_vec();
        n.resize(16, b' ');
        let mut corps = b"WAVEfmt ".to_vec();
        corps.extend(16u32.to_le_bytes());
        corps.extend(1u16.to_le_bytes());
        corps.extend(2u16.to_le_bytes());
        corps.extend(hz.to_le_bytes());
        corps.extend((hz * 4).to_le_bytes());
        corps.extend(4u16.to_le_bytes());
        corps.extend(16u16.to_le_bytes());
        corps.extend(b"LIST");
        corps.extend(28u32.to_le_bytes());
        corps.extend(b"INFOICMT");
        corps.extend(16u32.to_le_bytes());
        corps.extend(n);
        corps.extend(b"data");
        corps.extend((son.len() as u32).to_le_bytes());
        corps.extend(son);
        let mut f = b"RIFF".to_vec();
        f.extend((corps.len() as u32).to_le_bytes());
        f.extend(corps);
        std::fs::write(p, f).unwrap();
    }

    #[test]
    fn volume_et_pic_d_un_sinus_connu() {
        let d = crate::essai::dossier("sinus");
        let p = d.join("a.wav");
        // Sinus de 1 kHz à -23 dBFS dans les deux voies : -23 LUFS (EBU Tech 3341, cas 1).
        wav(&p, 10f64.powf(-23.0 / 20.0), 5, "a");
        let s = analyser(&p).unwrap();
        assert!((s.lufs.unwrap() + 23.0).abs() < 0.1, "{:?}", s.lufs);
        assert!((s.pic_db.unwrap() + 23.0).abs() < 0.2, "{:?}", s.pic_db);
        assert_eq!(s.duree_ms, 5000);
    }

    #[test]
    fn empreinte_du_son_pas_des_etiquettes() {
        let d = crate::essai::dossier("empreinte");
        let (a, b, c) = (d.join("a.wav"), d.join("b.wav"), d.join("c.wav"));
        wav(&a, 0.5, 1, "un");
        wav(&b, 0.5, 1, "deux");
        wav(&c, 0.4, 1, "un");
        assert_ne!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
        let e = |p| analyser(p).unwrap().empreinte;
        assert_eq!(e(&a), e(&b));
        assert_ne!(e(&a), e(&c));
    }

    #[test]
    fn fichier_abime_en_erreur() {
        let d = crate::essai::dossier("abime");
        let p = d.join("x.mp3");
        std::fs::write(&p, b"ceci n'est pas du son").unwrap();
        assert!(analyser(&p).is_err());
    }

    #[test]
    fn type_d_image_par_les_octets() {
        assert_eq!(type_image(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(type_image(b"<svg onload=x>"), None);
    }
}
