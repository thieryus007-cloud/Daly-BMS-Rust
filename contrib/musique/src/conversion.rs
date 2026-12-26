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

/// Correction de volume : atteint la cible sans que le pic dépasse la marge.
pub fn gain_db(lufs: Option<f64>, pic_db: Option<f64>, cible: f64) -> f64 {
    let Some(l) = lufs else { return 0.0 };
    (cible - l).min(PIC_MAX_DB - pic_db.unwrap_or(0.0))
}

/// Vrai si l'enceinte lit ce fichier sans conversion.
pub fn lisible(format: &str, hz: Option<i64>, bits: Option<i64>, voies_max_2: bool) -> bool {
    matches!(format, "mp3" | "flac") && voies_max_2 && hz.is_some_and(|h| h <= i64::from(HZ_MAX)) && bits.unwrap_or(16) <= 24
}

/// Rééchantillonne chaque voie, en retirant le retard du filtre.
fn reechantillonner(voies: Vec<Vec<f32>>, de: u32, vers: u32) -> anyhow::Result<Vec<Vec<f32>>> {
    let n = voies[0].len();
    let attendu = (n as u64 * u64::from(vers)).div_ceil(u64::from(de)) as usize;
    let mut r = FftFixedIn::<f32>::new(de as usize, vers as usize, BLOC, 1, voies.len())?;
    let retard = r.output_delay();
    let mut sortie = vec![Vec::with_capacity(attendu + retard + BLOC); voies.len()];
    let mut i = 0;
    while sortie[0].len() < attendu + retard {
        let k = r.input_frames_next();
        let bloc: Vec<Vec<f32>> = voies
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

/// Convertit `entree` en FLAC dans `sortie` (écrite d'un coup : jamais de fichier à moitié fait).
pub fn convertir(entree: &Path, sortie: &Path, gain_db: f64) -> anyhow::Result<()> {
    let (mut hz, mut pistes) = (0, Vec::<Vec<f32>>::new());
    audio::decoder(entree, |f, voies, ech| {
        anyhow::ensure!(voies <= 2, "{voies} voies : non géré");
        hz = f;
        pistes.resize_with(voies, Vec::new);
        for (v, p) in pistes.iter_mut().enumerate() {
            p.extend(ech.iter().skip(v).step_by(voies));
        }
        anyhow::ensure!(pistes[0].len() as u64 / u64::from(f) <= DUREE_MAX_MS as u64 / 1000 + 1, "titre trop long à convertir");
        Ok(())
    })?;
    let vers = match hz {
        h if h <= HZ_MAX => h,
        h if h % 44_100 == 0 => 44_100,
        _ => HZ_MAX,
    };
    if vers != hz {
        pistes = reechantillonner(pistes, hz, vers)?;
    }
    let g = 10f64.powf(gain_db / 20.0) * 8_388_608.0;
    let (n, voies) = (pistes[0].len(), pistes.len());
    let mut ech = Vec::with_capacity(n * voies);
    for i in 0..n {
        ech.extend(pistes.iter().map(|p| (f64::from(p[i]) * g).round().clamp(-8_388_608.0, 8_388_607.0) as i32));
    }
    drop(pistes);
    let config = flacenc::config::Encoder::default().into_verified().map_err(|e| anyhow::anyhow!("encodeur : {e:?}"))?;
    let source = flacenc::source::MemSource::from_samples(&ech, voies, 24, vers as usize);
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

pub struct Cache {
    pub dossier: PathBuf,
    pub max: u64,
    /// Une conversion à la fois : la même, demandée deux fois, n'est faite qu'une fois.
    pub tour: Mutex<()>,
}

impl Cache {
    /// Fichier converti pour cette empreinte et ce gain, créé au besoin.
    pub fn obtenir(&self, entree: &Path, empreinte: &str, gain: f64) -> anyhow::Result<PathBuf> {
        let _tour = self.tour.lock().unwrap_or_else(|e| e.into_inner());
        std::fs::create_dir_all(&self.dossier)?;
        let p = self.dossier.join(format!("{empreinte}_{:+.1}.flac", gain));
        if !p.exists() {
            convertir(entree, &p, gain)?;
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
            Ok(())
        })
        .unwrap();
        r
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
        convertir(&a, &b, -6.0).unwrap();
        let ((hz, v, x), (hz2, v2, y)) = (lire(&a), lire(&b));
        assert_eq!((hz, v, x.len()), (hz2, v2, y.len()));
        let g = 10f32.powf(-0.3);
        assert!(x.iter().zip(&y).all(|(x, y)| (x * g - y).abs() < 1e-6));
        let e = audio::etiquettes(&b).unwrap();
        assert_eq!((e.hz, e.bits, e.duree_ms), (Some(48_000), Some(24), 2000));
    }

    #[test]
    fn de_192_a_48_khz_aligne_et_sans_repliement() {
        let sin = |f: f64, i: usize, hz: f64| (2.0 * std::f64::consts::PI * f * i as f64 / hz).sin();
        // 1 kHz à garder, 60 kHz à enlever (sans filtre, il se replierait à 12 kHz).
        let x: Vec<f32> =
            (0..192_000).map(|i| (0.4 * sin(1000.0, i, 192_000.0) + 0.4 * sin(60_000.0, i, 192_000.0)) as f32).collect();
        let y = reechantillonner(vec![x], 192_000, 48_000).unwrap().remove(0);
        assert_eq!(y.len(), 48_000);
        let ecart = (2_000..46_000).map(|i| (f64::from(y[i]) - 0.4 * sin(1000.0, i, 48_000.0)).abs()).fold(0.0, f64::max);
        assert!(ecart < 1e-3, "{ecart}");
    }

    #[test]
    fn cache_reutilise_puis_purge() {
        let d = crate::essai::dossier("cache");
        let a = d.join("a.wav");
        audio::tests::wav(&a, 0.5, 1, "x");
        let c = Cache { dossier: d.join("c"), max: 1, tour: Mutex::new(()) };
        let p = c.obtenir(&a, "e", -1.0).unwrap();
        let m = p.metadata().unwrap().modified().unwrap();
        assert_eq!(c.obtenir(&a, "e", -1.0).unwrap().metadata().unwrap().modified().unwrap(), m);
        let q = c.obtenir(&a, "e", -2.0).unwrap();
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
        convertir(&a, &b, g).unwrap();
        let (duree, e, r) = (debut.elapsed(), audio::etiquettes(&b).unwrap(), audio::analyser(&b).unwrap());
        println!("gain {g:.2} dB en {duree:.1?} : {:?} Hz {:?} bits, {} octets", e.hz, e.bits, b.metadata().unwrap().len());
        println!("avant {:?} LUFS {} ms, après {:?} LUFS pic {:?} {} ms", s.lufs, s.duree_ms, r.lufs, r.pic_db, r.duree_ms);
        assert!((r.lufs.unwrap() - s.lufs.unwrap() - g).abs() < 0.1 && (r.duree_ms - s.duree_ms).abs() <= 1);
    }
}
