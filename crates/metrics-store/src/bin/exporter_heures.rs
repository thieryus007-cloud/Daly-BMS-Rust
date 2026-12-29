//! `exporter-heures` — résume heure par heure des mesures d'une COPIE de l'historique, en texte tabulé.
//!
//! `exporter-heures <copie.redb> <mesure>… > heures.tsv` : une ligne par série et par heure (UTC) :
//! `mesure{étiquettes}`, heure (secondes Unix / 3600), première, dernière, minimum, maximum, moyenne.
//! Lit les résumés horaires et les points bruts. Entrée de `scripts/importer-energie-passee.py`.

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::Arc;

use anyhow::{Context, Result};
use metrics_store::encoding::{dec_skey, enc_skey};
use metrics_store::tables::{TABLE_HOURLY, TABLE_RAW};
use metrics_store::{AggBucket, Reader};
use redb::{Builder, ReadableDatabase};

const HEURE_MS: i64 = 3_600_000;

struct Heure {
    premiere: f64,
    derniere: f64,
    min: f64,
    max: f64,
    somme: f64,
    n: u64,
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let chemin = args.next().context("usage : exporter-heures <copie.redb> <mesure>…")?;
    let mesures: Vec<String> = args.collect();
    let db = Arc::new(Builder::new().set_cache_size(1 << 30).open(&chemin).context("la copie ne s'ouvre pas")?);
    let lecteur = Reader::from_db(db.clone());
    let tx = db.begin_read()?;
    let (heures, brut) = (tx.open_table(TABLE_HOURLY)?, tx.open_table(TABLE_RAW)?);
    let mut sortie = std::io::BufWriter::new(std::io::stdout().lock());
    for (sid, meta) in lecteur.list_series()? {
        if !mesures.contains(&meta.metric) {
            continue;
        }
        let (de, a) = (enc_skey(sid, 0), enc_skey(sid, i64::MAX));
        let mut par_heure: BTreeMap<i64, Heure> = BTreeMap::new();
        for ligne in heures.range(&de[..]..&a[..])? {
            let (k, v) = ligne?;
            let b: AggBucket = bincode::deserialize(v.value())?;
            par_heure.insert(
                dec_skey(k.value()).1 / HEURE_MS,
                Heure { premiere: b.first, derniere: b.last, min: b.min, max: b.max, somme: b.sum, n: u64::from(b.cnt) },
            );
        }
        for ligne in brut.range(&de[..]..&a[..])? {
            let (k, v) = ligne?;
            let v = v.value();
            let h = par_heure
                .entry(dec_skey(k.value()).1 / HEURE_MS)
                .or_insert(Heure { premiere: v, derniere: v, min: v, max: v, somme: 0.0, n: 0 });
            h.derniere = v;
            h.min = h.min.min(v);
            h.max = h.max.max(v);
            h.somme += v;
            h.n += 1;
        }
        for (t, h) in par_heure {
            let moyenne = h.somme / h.n.max(1) as f64;
            writeln!(sortie, "{}{}\t{t}\t{}\t{}\t{}\t{}\t{moyenne}", meta.metric, meta.labels_json, h.premiere, h.derniere, h.min, h.max)?;
        }
    }
    Ok(())
}
