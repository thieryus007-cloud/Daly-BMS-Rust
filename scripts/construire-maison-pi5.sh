#!/bin/sh
# Pi5 : santuario-maison (tests puis release) depuis /tmp/ma-$1.tgz. N'installe rien.
# Copié dans ~/emmc-rust/construire-maison.sh ; mode d'emploi : docs/dashboards/01-architecture.md § 16.
R=${1:?commit}
S=$HOME/emmc-rust
export RUSTUP_HOME=$S/rustup CARGO_HOME=$S/cargo RUSTUP_TOOLCHAIN=1.94.1 CARGO_TARGET_DIR=$S/target-maison SANTUARIO_COMMIT=$R
rm -rf $S/src-maison && mkdir $S/src-maison && tar -xzf /tmp/ma-$R.tgz -C $S/src-maison && echo $R > $S/src-maison/SOURCE-COMMIT || exit 2
cd $S/src-maison/contrib/maison || exit 2
echo "== tests $(date +%T)"; nice -n 15 $CARGO_HOME/bin/cargo test --release --locked -j 3 2>&1 | grep -E "^error|^warning|test result|FAILED|panicked"
echo "== release $(date +%T)"; nice -n 15 $CARGO_HOME/bin/cargo build --release --locked -j 3 2>&1 | tail -2
echo "fin $(date +%T)"; sha256sum $CARGO_TARGET_DIR/release/santuario-maison | cut -c1-16
