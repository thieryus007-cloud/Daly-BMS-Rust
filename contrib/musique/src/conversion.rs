//! Préparation d'un titre pour l'enceinte : FLAC 24 bits, 48 kHz au plus, deux voies au plus, au
//! volume visé. Les fichiers d'origine ne sont pas touchés ; le résultat va dans un cache.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use flacenc::bitsink::ByteSink;
use flacenc::component::BitRepr;
use flacenc::error::Verify;
use rubato::{FftFixedIn, Resampler};

use crate::audio;

/// Limite de lecture de l'enceinte (documentation Sonos).
const HZ_MAX: u32 = 48_000;
/// Au-delà, le titre est envoyé tel quel (volume non corrigé) : la conversion serait trop longue.
pub const DUREE_MAX_MS: i64 = 20 * 60_000;
/// Marge gardée sous le maximum (dBTP).
const PIC_MAX_DB: f64 = -1.0;
const BLOC: usize = 4096;
/// Version de la conversion, dans le nom des fichiers gardés : la changer les fait refaire.
const VERSION: u32 = 2;

/// Correction de volume : atteint la cible sans que le pic dépasse la marge.
pub fn gain_db(lufs: Option<f64>, pic_db: Option<f64>, cible: f64) -> f64 {
    let Some(l) = lufs else { return 0.0 };
    (cible - l).min(PIC_MAX_DB - pic_db.unwrap_or(0.0))
}

/// Vrai si l'enceinte lit ce fichier sans conversion.
pub fn lisible(format: &str, hz: Option<i64>, bits: Option<i64>, voies_max_2: bool) -> bool {
    matches!(format, "mp3" | "flac" | "m4a") && voies_max_2 && hz.is_some_and(|h| h <= i64::from(HZ_MAX)) && bits.unwrap_or(16) <= 24
}

/// Format sous lequel un titre part tel quel, ou `None` : à convertir. Un titre long part toujours tel
/// quel s'il est lisible. Un titre court, seulement si son volume est déjà le bon ; jamais un M4A, ni un
/// MP3 dans un album : leur codage ajoute un silence au début et à la fin, que le décodage retire.
pub fn tel_quel(format: &str, lisible: bool, duree_ms: i64, gain: f64, album: bool) -> Option<&'static str> {
    let ext = match format {
        "mp3" => "mp3",
        "m4a" => "m4a",
        _ => "flac",
    };
    let court = gain.abs() < 0.5 && ext != "m4a" && !(album && ext == "mp3");
    (lisible && (duree_ms > DUREE_MAX_MS || court)).then_some(ext)
}

/// Type annoncé à l'enceinte. MP4 pour le M4A, quel que soit le codage dedans (AAC, ALAC).
pub fn type_son(ext: &str) -> &'static str {
    match ext {
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        _ => "audio/flac",
    }
}

/// Correction commune à un album : le niveau ne saute pas d'une piste à l'autre. Volume de
/// l'album : moyenne des énergies des pistes, pesées par leur durée. `(lufs, pic, durée)`.
pub fn gain_album_db(pistes: &[(Option<f64>, Option<f64>, f64)], cible: f64) -> f64 {
    let (e, d) = pistes.iter().filter_map(|p| Some((10f64.powf(p.0? / 10.0) * p.2, p.2))).fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
    let pic = pistes.iter().filter_map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    gain_db((d > 0.0).then(|| 10.0 * (e / d).log10()), pic.is_finite().then_some(pic), cible)
}

/// Fréquence envoyée à l'enceinte : diviseur entier de l'origine quand c'est possible.
fn hz_envoye(hz: u32) -> u32 {
    match hz {
        h if h <= HZ_MAX => h,
        h if h % 44_100 == 0 => 44_100,
        _ => HZ_MAX,
    }
}

/// Voisinage d'une piste dans son album : le filtre du rééchantillonnage voit le son réel de part
/// et d'autre, et la grille d'échantillons est celle de l'album entier. Mises bout à bout, les
/// pistes converties sont l'album converti d'un seul tenant.
#[derive(Debug, Clone, Default)]
pub struct Voisins {
    pub avant: Option<PathBuf>,
    pub apres: Option<PathBuf>,
    /// Échantillons de l'album avant cette piste, à la fréquence d'origine.
    pub debut: u64,
}

type Voies = Vec<Vec<f32>>;

/// Échantillons lus chez les voisins (plus que la portée du filtre).
const CONTEXTE: usize = 16_384;

/// Décode en voies séparées. `garde` : ne garder que tant d'échantillons, au début ou à la fin.
fn voies_de(p: &Path, garde: Option<(usize, bool)>) -> anyhow::Result<(u32, Voies)> {
    let (mut hz, mut pistes) = (0, Voies::new());
    audio::decoder(p, |f, voies, ech| {
        anyhow::ensure!(voies <= 2, "{voies} voies : non géré");
        hz = f;
        pistes.resize_with(voies, Vec::new);
        for (v, p) in pistes.iter_mut().enumerate() {
            p.extend(ech.iter().skip(v).step_by(voies));
            if let Some((n, false)) = garde {
                if p.len() > 8 * n {
                    p.drain(..p.len() - n);
                }
            }
        }
        if let Some((n, true)) = garde {
            return Ok(pistes[0].len() < n);
        }
        anyhow::ensure!(
            garde.is_some() || pistes[0].len() as u64 / u64::from(f) <= DUREE_MAX_MS as u64 / 1000 + 1,
            "titre trop long à convertir"
        );
        Ok(true)
    })?;
    if let Some((n, tete)) = garde {
        for p in &mut pistes {
            if tete { p.truncate(n) } else { p.drain(..p.len().saturating_sub(n)); }
        }
    }
    Ok((hz, pistes))
}

/// Rééchantillonne chaque voie, en retirant le retard du filtre.
fn reechantillonner(voies: &Voies, de: u32, vers: u32) -> anyhow::Result<Voies> {
    let n = voies[0].len();
    let attendu = (n as u64 * u64::from(vers)).div_ceil(u64::from(de)) as usize;
    let mut r = FftFixedIn::<f32>::new(de as usize, vers as usize, BLOC, 1, voies.len())?;
    let retard = r.output_delay();
    let mut sortie = vec![Vec::with_capacity(attendu + retard + BLOC); voies.len()];
    let mut i = 0;
    while sortie[0].len() < attendu + retard {
        let k = r.input_frames_next();
        let bloc: Voies = voies
            .iter()
            .map(|v| {
                let mut b = v[i.min(n)..(i + k).min(n)].to_vec();
                b.resize(k, 0.0);
                b
            })
            .collect();
        for (s, x) in sortie.iter_mut().zip(r.process(&bloc, None)?) {
            s.extend(x);
        }
        i += k;
    }
    for s in &mut sortie {
        s.drain(..retard);
        s.truncate(attendu);
    }
    Ok(sortie)
}

/// Rééchantillonne une piste avec le son de ses voisins autour.
fn reechantillonner_piste(pistes: Voies, de: u32, vers: u32, v: &Voisins) -> anyhow::Result<Voies> {
    let r = (de / vers) as usize;
    if !de.is_multiple_of(vers) || (v.avant.is_none() && v.apres.is_none()) {
        return reechantillonner(&pistes, de, vers);
    }
    let voisin = |p: &Option<PathBuf>, n: usize, tete: bool| -> anyhow::Result<Option<Voies>> {
        let Some(p) = p else { return Ok(None) };
        let (hz, x) = voies_de(p, Some((n, tete)))?;
        // Un voisin d'un autre format ne peut pas s'enchaîner : ignoré.
        Ok((hz == de && x.len() == pistes.len()).then_some(x))
    };
    // Le tampon commence sur la grille de l'album.
    let avance = CONTEXTE + (v.debut % r as u64) as usize;
    let (avant, apres) = (voisin(&v.avant, avance, false)?, voisin(&v.apres, CONTEXTE, true)?);
    let n = pistes[0].len();
    let tampon: Voies = pistes
        .iter()
        .enumerate()
        .map(|(c, x)| {
            let a = avant.as_ref().map_or(&[][..], |a| &a[c]);
            let mut t = vec![0.0; avance - a.len()];
            t.extend_from_slice(a);
            t.extend_from_slice(x);
            t.extend_from_slice(apres.as_ref().map_or(&[][..], |a| &a[c]));
            t
        })
        .collect();
    drop(pistes);
    let mut sortie = reechantillonner(&tampon, de, vers)?;
    let (de_, a) = (avance.div_ceil(r), (avance + n).div_ceil(r));
    for s in &mut sortie {
        s.truncate(a);
        s.drain(..de_);
    }
    Ok(sortie)
}

/// Écrit un FLAC 24 bits (d'un coup : jamais de fichier à moitié fait).
fn ecrire_flac(pistes: &Voies, hz: u32, gain: f64, sortie: &Path) -> anyhow::Result<()> {
    let g = gain * 8_388_608.0;
    let (n, voies) = (pistes[0].len(), pistes.len());
    let mut ech = Vec::with_capacity(n * voies);
    for i in 0..n {
        ech.extend(pistes.iter().map(|p| (f64::from(p[i]) * g).round().clamp(-8_388_608.0, 8_388_607.0) as i32));
    }
    let mut config = flacenc::config::Encoder::default();
    // La prédiction fixe est retenue sur une taille estimée ou calculée sur 28 bits, fausse pour un son
    // fort en 24 bits : des trames sortent plusieurs fois plus grosses que le son brut, et l'enceinte
    // abandonne le titre. Sans elle, la taille réelle est comparée à celle du son brut.
    config.subframe_coding.use_fixed = false;
    let config = config.into_verified().map_err(|e| anyhow::anyhow!("encodeur : {e:?}"))?;
    let source = flacenc::source::MemSource::from_samples(&ech, voies, 24, hz as usize);
    let mut flux = flacenc::encode_with_fixed_block_size(&config, source, BLOC).map_err(|e| anyhow::anyhow!("encodage : {e:?}"))?;
    // L'encodeur compte le dernier bloc, plus court, dans la taille minimale. La norme l'exclut : sans
    // cette correction, des lecteurs croient à des blocs de taille variable et rejettent le flux.
    flux.stream_info_mut().set_block_sizes(BLOC, BLOC).map_err(|e| anyhow::anyhow!("encodage : {e:?}"))?;
    let mut octets = ByteSink::new();
    flux.write(&mut octets).map_err(|e| anyhow::anyhow!("encodage : {e:?}"))?;
    let provisoire = sortie.with_extension("tmp");
    std::fs::write(&provisoire, octets.as_slice())?;
    std::fs::rename(&provisoire, sortie)?;
    Ok(())
}

/// Convertit `entree` en FLAC dans `sortie`.
pub fn convertir(entree: &Path, sortie: &Path, gain_db: f64, voisins: &Voisins) -> anyhow::Result<()> {
    let (hz, mut pistes) = voies_de(entree, None)?;
    let vers = hz_envoye(hz);
    if vers != hz {
        pistes = reechantillonner_piste(pistes, hz, vers, voisins)?;
    }
    ecrire_flac(&pistes, vers, 10f64.powf(gain_db / 20.0), sortie)
}

/// Convertit une voix de synthèse (22 050 Hz, une voie) au format des titres : 48 kHz, deux voies.
pub fn convertir_voix(entree: &Path, sortie: &Path, gain_db: f64) -> anyhow::Result<()> {
    let (hz, mut pistes) = voies_de(entree, None)?;
    anyhow::ensure!(pistes.first().is_some_and(|p| !p.is_empty()), "voix vide");
    if hz != HZ_MAX {
        pistes = reechantillonner(&pistes, hz, HZ_MAX)?;
    }
    if pistes.len() == 1 {
        pistes.push(pistes[0].clone());
    }
    ecrire_flac(&pistes, HZ_MAX, 10f64.powf(gain_db / 20.0), sortie)
}

pub struct Cache {
    pub dossier: PathBuf,
    pub max: u64,
    /// Une conversion à la fois : la même, demandée deux fois, n'est faite qu'une fois.
    pub tour: Mutex<()>,
}

impl Cache {
    /// Fichier converti, créé au besoin. `cle` désigne le son, et son voisinage s'il compte.
    pub fn obtenir(&self, entree: &Path, cle: &str, gain: f64, voisins: &Voisins) -> anyhow::Result<PathBuf> {
        let _tour = self.tour.lock().unwrap_or_else(|e| e.into_inner());
        std::fs::create_dir_all(&self.dossier)?;
        let p = self.dossier.join(format!("{cle}_{gain:+.1}_v{VERSION}.flac"));
        if !p.exists() {
            convertir(entree, &p, gain, voisins)?;
            self.purger(&p)?;
        }
        Ok(p)
    }

    /// Enlève les conversions les plus anciennes au-delà de la place prévue.
    fn purger(&self, garde: &Path) -> anyhow::Result<()> {
        let mut f: Vec<(SystemTime, u64, PathBuf)> = std::fs::read_dir(&self.dossier)?
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "flac"))
            .filter_map(|e| e.metadata().ok().map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len(), e.path())))
            .collect();
        f.sort();
        let mut total: u64 = f.iter().map(|x| x.1).sum();
        for (_, taille, p) in f {
            if total <= self.max {
                break;
            }
            // Un fichier en cours d'envoi peut être verrouillé : il partira la fois suivante.
            if p != garde && std::fs::remove_file(&p).is_ok() {
                total -= taille;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lire(p: &Path) -> (u32, usize, Vec<f32>) {
        let mut r = (0, 0, vec![]);
        audio::decoder(p, |hz, v, e| {
            (r.0, r.1) = (hz, v);
            r.2.extend_from_slice(e);
            Ok(true)
        })
        .unwrap();
        r
    }

    #[test]
    fn un_titre_long_part_tel_quel() {
        let (long, court) = (DUREE_MAX_MS + 1, 200_000);
        let aac = lisible("m4a", Some(44_100), None, true);
        assert!(aac && !lisible("m4a", Some(96_000), None, true) && !lisible("ogg", Some(44_100), None, true));
        assert_eq!([tel_quel("m4a", aac, long, -7.9, false), tel_quel("m4a", aac, long, -7.9, true)], [Some("m4a"); 2]);
        assert_eq!([tel_quel("m4a", aac, court, 0.0, false), tel_quel("m4a", false, long, 0.0, false)], [None; 2], "court : converti ; 96 kHz : refusé");
        assert_eq!([tel_quel("mp3", true, court, 0.1, false), tel_quel("mp3", true, court, 0.1, true), tel_quel("mp3", true, court, 3.0, false)], [Some("mp3"), None, None]);
        assert_eq!([tel_quel("flac", true, court, 0.1, true), tel_quel("flac", true, long, 9.0, false)], [Some("flac"); 2]);
        assert_eq!(["mp3", "m4a", "flac"].map(type_son), ["audio/mpeg", "audio/mp4", "audio/flac"]);
    }

    #[test]
    fn gain_vers_la_cible_sans_depasser_le_pic() {
        assert_eq!(gain_db(Some(-8.5), Some(0.0), -16.0), -7.5);
        assert_eq!(gain_db(Some(-20.0), Some(-3.0), -16.0), 2.0);
        assert_eq!(gain_db(None, None, -16.0), 0.0);
    }

    #[test]
    fn flac_fidele_au_gain_pres() {
        let d = crate::essai::dossier("flac");
        let (a, b) = (d.join("a.wav"), d.join("b.flac"));
        audio::tests::wav(&a, 0.5, 2, "x");
        convertir(&a, &b, -6.0, &Voisins::default()).unwrap();
        let ((hz, v, x), (hz2, v2, y)) = (lire(&a), lire(&b));
        assert_eq!((hz, v, x.len()), (hz2, v2, y.len()));
        let g = 10f32.powf(-0.3);
        assert!(x.iter().zip(&y).all(|(x, y)| (x * g - y).abs() < 1e-6));
        let e = audio::etiquettes(&b).unwrap();
        assert_eq!((e.hz, e.bits, e.duree_ms), (Some(48_000), Some(24), 2000));
    }

    /// Un son fort et peu prévisible : au pire, une trame contient le son brut. L'enceinte abandonne
    /// un titre dont les trames sont plus grosses.
    #[test]
    fn trame_jamais_plus_grosse_que_le_son_brut() {
        let d = crate::essai::dossier("trames");
        let mut x = 1u32;
        let mut bruit = || -> Vec<f32> {
            (0..5 * BLOC + 100)
                .map(|_| {
                    x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (f64::from(x >> 8) / 8_388_608.0 - 1.0) as f32
                })
                .collect()
        };
        // Une voie seule aussi : en stéréo, le choix entre les voies peut masquer une trame ratée.
        for v in [vec![bruit()], vec![bruit(), bruit()]] {
            // Niveaux serrés : certains débordements de l'encodeur ne touchent que quelques trames sur mille.
            for force in (1..=250).map(|k| f64::from(k) / 250.0) {
                let p = d.join("t.flac");
                ecrire_flac(&v, 48_000, force, &p).unwrap();
                let f = std::fs::read(&p).unwrap();
                assert!(f.len() <= (v[0].len() * 3 + 16) * v.len() + 200, "{} voie(s), force {force} : fichier de {} octets", v.len(), f.len());
                let max = u32::from_be_bytes([0, f[15], f[16], f[17]]) as usize;
                assert!(max <= BLOC * v.len() * 3 + 16, "{} voie(s), force {force} : trame de {max} octets", v.len());
                let y = lire(&p).2;
                assert!(y.chunks(v.len()).zip(&v[0]).all(|(y, x)| (y[0] - x * force as f32).abs() < 1e-6));
            }
        }
    }

    #[test]
    fn voix_au_format_des_titres() {
        let d = crate::essai::dossier("voix48");
        let (a, b) = (d.join("v.wav"), d.join("v.flac"));
        let x: Vec<f32> = (0..22_050).map(|i| 0.3 * (i as f32 * 0.1).sin()).collect();
        wav_f32(&a, 22_050, &vec![x]);
        convertir_voix(&a, &b, 0.0).unwrap();
        let e = audio::etiquettes(&b).unwrap();
        assert_eq!((e.hz, e.bits, e.duree_ms), (Some(48_000), Some(24), 1000));
        let (hz, v) = voies_de(&b, None).unwrap();
        assert_eq!((hz, v.len(), v[0].len()), (48_000, 2, 48_000));
        assert_eq!(v[0], v[1]);
    }

    #[test]
    fn de_192_a_48_khz_aligne_et_sans_repliement() {
        let sin = |f: f64, i: usize, hz: f64| (2.0 * std::f64::consts::PI * f * i as f64 / hz).sin();
        // 1 kHz à garder, 60 kHz à enlever (sans filtre, il se replierait à 12 kHz).
        let x: Vec<f32> =
            (0..192_000).map(|i| (0.4 * sin(1000.0, i, 192_000.0) + 0.4 * sin(60_000.0, i, 192_000.0)) as f32).collect();
        let y = reechantillonner(&vec![x], 192_000, 48_000).unwrap().remove(0);
        assert_eq!(y.len(), 48_000);
        let ecart = (2_000..46_000).map(|i| (f64::from(y[i]) - 0.4 * sin(1000.0, i, 48_000.0)).abs()).fold(0.0, f64::max);
        assert!(ecart < 1e-3, "{ecart}");
    }

    fn wav_f32(p: &Path, hz: u32, v: &Voies) {
        let (n, c) = (v[0].len() as u32, v.len() as u32);
        let mut f = b"RIFF".to_vec();
        f.extend((36 + n * c * 4).to_le_bytes());
        f.extend(b"WAVEfmt ");
        f.extend(16u32.to_le_bytes());
        f.extend(3u16.to_le_bytes());
        f.extend((c as u16).to_le_bytes());
        f.extend(hz.to_le_bytes());
        f.extend((hz * c * 4).to_le_bytes());
        f.extend((c as u16 * 4).to_le_bytes());
        f.extend(32u16.to_le_bytes());
        f.extend(b"data");
        f.extend((n * c * 4).to_le_bytes());
        (0..n as usize).for_each(|i| v.iter().for_each(|x| f.extend(x[i].to_le_bytes())));
        std::fs::write(p, f).unwrap();
    }

    /// Ajoute un bloc d'étiquettes après STREAMINFO (lofty laisse ce dernier marqué « dernier bloc »
    /// quand il est seul, et le fichier devient illisible au début).
    fn etiqueter(p: &Path, e: &[(&str, &str)]) {
        let mut b = 0u32.to_le_bytes().to_vec();
        b.extend((e.len() as u32).to_le_bytes());
        for (k, v) in e {
            let x = format!("{k}={v}");
            b.extend((x.len() as u32).to_le_bytes());
            b.extend(x.as_bytes());
        }
        let mut f = std::fs::read(p).unwrap();
        assert_eq!(f[4], 0x80);
        f[4] = 0;
        let mut bloc = (0x8400_0000u32 | b.len() as u32).to_be_bytes().to_vec();
        bloc.extend(b);
        f.splice(42..42, bloc);
        std::fs::write(p, f).unwrap();
    }

    /// Album d'essai : un accord tenu, coupé en trois pistes étiquetées (FLAC à 96 kHz, WAV au-delà). Les coupes
    /// tombent hors de la grille à 48 kHz et en plein son. Renvoie les fichiers et le son entier.
    fn album(d: &Path, secondes: usize, hz: u32) -> (Vec<PathBuf>, Voies) {
        let n = secondes * hz as usize;
        let son = |f: [f64; 3]| -> Vec<f32> {
            let s = |i: usize| f.iter().map(|f| (2.0 * std::f64::consts::PI * f * i as f64 / f64::from(hz)).sin() / 12.0).sum::<f64>();
            let fondu = |i: usize| (2.0 * i.min(n - i) as f64 / f64::from(hz)).min(1.0);
            (0..n).map(|i| (s(i) * fondu(i)) as f32).collect()
        };
        let tout = vec![son([220.0, 277.18, 329.63]), son([220.0, 277.18, 440.0])];
        let coupes = [0, n / 3 + 1, 2 * n / 3 + 2, n];
        let fichiers = (0..3)
            .map(|k| {
                let flac = hz <= 96_000;
                let p = d.join(format!("{} Accord tenu, partie {}.{}", k + 1, k + 1, if flac { "flac" } else { "wav" }));
                let v: Voies = tout.iter().map(|x| x[coupes[k]..coupes[k + 1]].to_vec()).collect();
                if !flac {
                    wav_f32(&p, hz, &v);
                    return p;
                }
                ecrire_flac(&v, hz, 1.0, &p).unwrap();
                let n = format!("{}", k + 1);
                let titre = format!("Accord tenu, partie {n}");
                etiqueter(&p, &[("TITLE", &titre), ("ARTIST", "Essai"), ("ALBUM", "Essai d'enchaînement"), ("TRACKNUMBER", &n)]);
                p
            })
            .collect();
        (fichiers, tout)
    }

    #[test]
    fn album_bout_a_bout_comme_d_un_seul_tenant() {
        for hz in [96_000, 192_000] {
            comparer(hz);
        }
    }

    fn comparer(hz: u32) {
        let d = crate::essai::dossier(&format!("album-{hz}"));
        let (f, tout) = album(&d, 3, hz);
        let entier = reechantillonner(&tout, hz, 48_000).unwrap();
        let assembler = |avec: bool| {
            let (mut bout, mut debut) = (Vec::new(), 0);
            for k in 0..3 {
                let v = Voisins { avant: (k > 0).then(|| f[k - 1].clone()), apres: f.get(k + 1).cloned(), debut };
                let s = d.join("s.flac");
                convertir(&f[k], &s, 0.0, &if avec { v } else { Voisins::default() }).unwrap();
                bout.extend(lire(&s).2);
                debut += voies_de(&f[k], None).unwrap().1[0].len() as u64;
            }
            bout
        };
        let ecart = |b: &[f32]| b.chunks(2).zip(&entier[0]).map(|(x, y)| (x[0] - y).abs()).fold(0.0, f32::max);
        let (bon, seul) = (assembler(true), assembler(false));
        assert_eq!(bon.len(), 2 * entier[0].len());
        println!("{hz} Hz : écart avec voisins {}, sans {}", ecart(&bon), ecart(&seul));
        assert!(ecart(&bon) < 1e-4, "{}", ecart(&bon));
        assert!(ecart(&seul) > 1e-2, "l'essai ne voit pas le défaut qu'il doit détecter : {}", ecart(&seul));
    }

    #[test]
    fn gain_d_album_commun() {
        // Une piste forte et une faible de même durée : l'énergie moyenne, pas la moyenne des dB.
        let g = gain_album_db(&[(Some(-10.0), Some(-1.0), 60.0), (Some(-20.0), Some(-5.0), 60.0)], -16.0);
        assert!((g - (-16.0 + 12.596)).abs() < 0.01, "{g}");
        assert_eq!(gain_album_db(&[(None, None, 1.0)], -16.0), 0.0);
    }

    /// Fabrique l'album d'essai : `ALBUM=dossier cargo test --release fabriquer -- --ignored`.
    #[test]
    #[ignore = "écrit un album d'essai"]
    fn fabriquer_album() {
        let d = PathBuf::from(std::env::var("ALBUM").unwrap());
        std::fs::create_dir_all(&d).unwrap();
        album(&d, 36, 96_000);
    }

    #[test]
    fn cache_reutilise_puis_purge() {
        let d = crate::essai::dossier("cache");
        let a = d.join("a.wav");
        audio::tests::wav(&a, 0.5, 1, "x");
        let c = Cache { dossier: d.join("c"), max: 1, tour: Mutex::new(()) };
        let p = c.obtenir(&a, "e", -1.0, &Voisins::default()).unwrap();
        let m = p.metadata().unwrap().modified().unwrap();
        assert_eq!(c.obtenir(&a, "e", -1.0, &Voisins::default()).unwrap().metadata().unwrap().modified().unwrap(), m);
        let q = c.obtenir(&a, "e", -2.0, &Voisins::default()).unwrap();
        assert!(q.exists() && !p.exists());
    }

    /// Sur un vrai fichier : `FICHIER=… cargo test --release vrai_fichier -- --ignored --nocapture`.
    #[test]
    #[ignore = "demande un fichier audio"]
    fn vrai_fichier() {
        let a = PathBuf::from(std::env::var("FICHIER").unwrap());
        let b = crate::essai::dossier("vrai").join("b.flac");
        let s = audio::analyser(&a).unwrap();
        let g = gain_db(s.lufs, s.pic_db, -16.0);
        let debut = std::time::Instant::now();
        convertir(&a, &b, g, &Voisins::default()).unwrap();
        let (duree, e, r) = (debut.elapsed(), audio::etiquettes(&b).unwrap(), audio::analyser(&b).unwrap());
        println!("gain {g:.2} dB en {duree:.1?} : {:?} Hz {:?} bits, {} octets", e.hz, e.bits, b.metadata().unwrap().len());
        println!("avant {:?} LUFS {} ms, après {:?} LUFS pic {:?} {} ms", s.lufs, s.duree_ms, r.lufs, r.pic_db, r.duree_ms);
        assert!((r.lufs.unwrap() - s.lufs.unwrap() - g).abs() < 0.1 && (r.duree_ms - s.duree_ms).abs() <= 1);
    }
}
