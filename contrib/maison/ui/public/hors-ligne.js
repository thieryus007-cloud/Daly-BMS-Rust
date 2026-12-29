// Page « Le Pi5 ne répond pas. » : le thème choisi, puis un essai toutes les cinq secondes.
let choix = null;
try { choix = localStorage.getItem('maison.theme'); } catch { /* navigation privée */ }
document.documentElement.dataset.theme = choix === 'sombre' || (choix !== 'clair' && matchMedia('(prefers-color-scheme: dark)').matches) ? 'sombre' : 'clair';

let enCours = false;
async function essayer() {
  if (enCours || document.hidden) return;
  enCours = true;
  try {
    await fetch('/api/v1/maison/https', { cache: 'no-store', signal: AbortSignal.timeout(4000) });
    location.reload();
  } catch { document.getElementById('dernier').textContent = `Dernier essai à ${new Date().toLocaleTimeString('fr-FR')}.`; }
  enCours = false;
}
document.addEventListener('DOMContentLoaded', () => {
  document.getElementById('essayer').addEventListener('click', essayer);
  document.addEventListener('visibilitychange', essayer);
  setInterval(essayer, 5000);
});
