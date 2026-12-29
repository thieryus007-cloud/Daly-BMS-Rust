// OpenWeatherMap d'essai (docs/dashboards/ecrans/14-meteo.md) : un temps inventé, aux formes des deux formules.
import { createServer } from 'node:http';

const CIEL = { 800: 'ciel dégagé', 801: 'peu nuageux', 804: 'couvert', 500: 'légère pluie', 502: 'forte pluie', 600: 'chutes de neige' };
const temps = (id, nuit) => [{ id, main: '', description: CIEL[id], icon: `10${nuit ? 'n' : 'd'}` }];

/** Un après-midi d'hiver : éclaircies, pluie le soir, gel au matin. `ts` : secondes Unix. */
export function complet(ts, alerte = true) {
  const h0 = ts - ts % 3600, heure = i => new Date((h0 + 3600 * i) * 1000).getHours(), nuit = i => heure(i) < 8 || heure(i) >= 17, pluie = i => i >= 4 && i <= 8;
  const lever = h0 - 6 * 3600, coucher = h0 + 3 * 3600;
  return {
    current: { dt: ts, sunrise: lever, sunset: coucher, temp: 9.4, feels_like: 7.8, pressure: 1016, humidity: 68, dew_point: 3.9, uvi: 1.1, clouds: 35, visibility: 10000, wind_speed: 4.2, wind_deg: 318, wind_gust: 8.6, weather: temps(801, false) },
    hourly: Array.from({ length: 48 }, (_, i) => ({ dt: h0 + 3600 * i, temp: +(5 + 5 * Math.cos((heure(i) - 14) / 24 * 2 * Math.PI) - i / 12).toFixed(2), pop: pluie(i) ? 0.8 : 0.05, wind_speed: 3 + 2 * Math.sin(i / 5), weather: temps(pluie(i) ? 500 : nuit(i) ? 800 : 801, nuit(i)), ...(pluie(i) && { rain: { '1h': 0.6 + i / 10 } }) })),
    daily: Array.from({ length: 8 }, (_, i) => ({ dt: h0 + 86400 * i, temp: { min: 1.2 - i % 4 * 1.7, max: 9.8 + (i * 3) % 5 }, pop: [0.8, 0.1, 0, 0.6, 0.3, 0, 0.9, 0.2][i], wind_speed: 4 + i % 3, weather: temps([500, 801, 800, 804, 801, 800, 502, 600][i], false), ...(i % 3 === 0 && { rain: 3.4 + i }) })),
    alerts: alerte ? [{ sender_name: 'Service météo d’essai', event: 'Vent fort', start: ts - 3600, end: ts + 9 * 3600, description: 'Rafales attendues sur les reliefs.\nAttachez ce qui peut s’envoler.' }] : [],
  };
}
const gratuit = c => ({
  actuel: { dt: c.current.dt, main: { temp: c.current.temp, feels_like: c.current.feels_like, pressure: c.current.pressure, humidity: c.current.humidity }, visibility: 10000, wind: { speed: 4.2, deg: 318 }, clouds: { all: 35 }, sys: { sunrise: c.current.sunrise, sunset: c.current.sunset }, weather: c.current.weather },
  suite: { list: Array.from({ length: 40 }, (_, i) => { const h = c.hourly[i * 3 % 48]; return { dt: c.hourly[0].dt + 10800 * i, main: { temp: h.temp, temp_min: h.temp - 0.5, temp_max: h.temp + 0.5 }, pop: h.pop, wind: { speed: h.wind_speed }, weather: h.weather, ...(h.rain && { rain: { '3h': 2.1 } }) }; }) },
});

/** `formule` : « complet », « gratuit », « refus » ou « panne », changée pendant l'essai. */
export async function demarrer(port, ts) {
  const recu = [], etat = { formule: 'complet' }, c = complet(ts);
  const s = createServer((q, r) => {
    const u = new URL(q.url, 'http://x'), p = u.pathname; recu.push({ chemin: p, lat: u.searchParams.get('lat'), lon: u.searchParams.get('lon'), cle: u.searchParams.get('appid') });
    const dire = (code, corps) => r.writeHead(code, { 'Content-Type': 'application/json' }).end(JSON.stringify(corps));
    if (etat.formule === 'panne') { q.socket.destroy(); return; }
    if (etat.formule === 'refus' || (etat.formule === 'gratuit' && p.includes('onecall'))) { dire(401, { cod: 401, message: 'Invalid API key' }); return; }
    if (p.endsWith('/onecall')) dire(200, c); else if (p.endsWith('/weather')) dire(200, gratuit(c).actuel); else if (p.endsWith('/forecast')) dire(200, gratuit(c).suite); else dire(404, {});
  });
  await new Promise(r => s.listen(port, '127.0.0.1', r));
  return { recu, etat, adresse: `http://127.0.0.1:${port}`, arreter: () => { s.closeAllConnections(); s.close(); } };
}
