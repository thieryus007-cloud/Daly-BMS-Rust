//! `verifier-base` — rouvre une COPIE de la base de l'historique et relit toutes ses tables.
//!
//! `verifier-base <copie.redb>` : code 0 si la copie est saine, 1 si elle est abîmée ou a dû être réparée.
//! À lancer sur une copie seulement : l'ouverture peut réparer, donc écrire. La base en service est
//! verrouillée par `daly-bms-server`, elle ne s'ouvre pas.

use anyhow::{bail, Context, Result};
use metrics_store::encoding::dec_skey;
use metrics_store::tables::{TABLE_DAILY, TABLE_HOURLY, TABLE_RAW, TABLE_SERIES_META};
use redb::{Builder, ReadableDatabase, ReadableTable, ReadableTableMetadata};
use std::path::PathBuf;

fn main() -> Result<()> {
    let chemin: PathBuf = std::env::args_os().nth(1).context("usage : verifier-base <copie.redb>")?.into();
    if !chemin.is_file() {
        bail!("{} n'existe pas", chemin.display());
    }
    let mut db = Builder::new()
        .set_cache_size(256 * 1024 * 1024)
        .set_repair_callback(|s| eprintln!("réparation : {:.0} %", s.progress() * 100.0))
        .open(&chemin)
        .context("la copie ne s'ouvre pas")?;
    let saine = db.check_integrity().context("contrôle d'intégrité")?;

    let tx = db.begin_read()?;
    let series = tx.open_table(TABLE_SERIES_META)?.len()?;
    let brut = tx.open_table(TABLE_RAW)?;
    let (mut points, mut premier, mut dernier) = (0u64, i64::MAX, i64::MIN);
    for ligne in brut.iter()? {
        let (_, ts) = dec_skey(ligne?.0.value());
        points += 1;
        premier = premier.min(ts);
        dernier = dernier.max(ts);
    }
    let mut lus = [0u64; 2];
    for (n, t) in lus.iter_mut().zip([TABLE_HOURLY, TABLE_DAILY]) {
        for ligne in tx.open_table(t)?.iter()? {
            ligne?;
            *n += 1;
        }
    }
    println!(
        "séries {series} ; points {points} (du {premier} au {dernier}, ms Unix) ; heures {} ; jours {} ; intégrité : {}",
        lus[0],
        lus[1],
        if saine { "saine" } else { "RÉPARÉE" }
    );
    if !saine || points != brut.len()? {
        bail!("copie à refaire");
    }
    Ok(())
}
