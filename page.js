import init, { App, names, codes, palettes, defaults, first_solid } from './psywave_web.js';

const $ = (id) => document.getElementById(id);
const canvas = $('image');
const options = new URLSearchParams(location.search);
const graine = Number(options.get('graine')) || Date.now() % 2 ** 32;
let app, contexte, source;

// ---------- messages et commandes qui s'effacent
let finMessage;
function dire(texte, secondes = 2) {
  $('message').textContent = texte;
  $('message').hidden = false;
  clearTimeout(finMessage);
  if (secondes) finMessage = setTimeout(() => ($('message').hidden = true), secondes * 1000);
}
let repos;
function reveil() {
  document.body.classList.remove('calme');
  clearTimeout(repos);
  repos = setTimeout(() => {
    const occupe = !$('accueil').hidden || !$('panneau').hidden || $('barre').contains(document.activeElement) && document.activeElement.matches('select, :focus-visible');
    if (!occupe) document.body.classList.add('calme');
  }, 2500);
}
addEventListener('pointermove', reveil);
addEventListener('pointerdown', reveil);

// ---------- son
function arreter() {
  if (!source) return;
  source.noeud.disconnect();
  source.flux?.getTracks().forEach((p) => p.stop());
  $('lecteur').pause();
  $('lecteur').hidden = true;
  source = null;
}
async function ecouter(type, fichier) {
  // Le contexte audio doit naître pendant le clic, sinon le navigateur le bloque.
  if (!contexte) {
    contexte = new AudioContext({ sampleRate: 48000, latencyHint: 'interactive' });
    contexte.pret = contexte.audioWorklet.addModule('son.js');
  }
  contexte.resume();
  let flux = null;
  const brut = { echoCancellation: false, noiseSuppression: false, autoGainControl: false };
  if (type === 'onglet') {
    if (!navigator.mediaDevices?.getDisplayMedia) throw "Ce navigateur ne partage pas le son d'un onglet.";
    // Sans cela, Chrome passe sur l'onglet partagé et PsyWave, caché, s'arrête.
    const suivi = window.CaptureController ? new CaptureController() : undefined;
    suivi?.setFocusBehavior?.('no-focus-change');
    flux = await navigator.mediaDevices.getDisplayMedia({
      video: true, // une taille imposée ici ferait ignorer « no-focus-change »
      audio: { ...brut, suppressLocalAudioPlayback: false },
      controller: suivi,
      systemAudio: 'include',
      selfBrowserSurface: 'exclude',
    });
    // L'image partagée ne sert pas : la plus légère possible.
    flux.getVideoTracks()[0]?.applyConstraints({ width: 160, frameRate: 1 }).catch(() => {});
    if (!flux.getAudioTracks().length) {
      flux.getTracks().forEach((p) => p.stop());
      throw "Pas de son reçu : choisissez un onglet et cochez « Partager l'audio ».";
    }
  } else if (type === 'micro') {
    flux = await navigator.mediaDevices.getUserMedia({ audio: brut });
  }
  await contexte.pret;
  arreter();
  let entree;
  if (flux) {
    entree = contexte.createMediaStreamSource(new MediaStream(flux.getAudioTracks()));
    flux.getAudioTracks()[0].onended = () => {
      if (source?.flux === flux) { arreter(); dire('Partage du son arrêté', 4); }
    };
  } else {
    const l = $('lecteur');
    if (l.src) URL.revokeObjectURL(l.src);
    l.src = URL.createObjectURL(fichier);
    l.hidden = false;
    // Un lecteur ne se branche qu'une fois.
    entree = l.noeud ??= contexte.createMediaElementSource(l);
    entree.connect(contexte.destination);
    await l.play();
  }
  const noeud = new AudioWorkletNode(contexte, 'ecoute', { numberOfOutputs: 1 });
  noeud.port.onmessage = ({ data }) => source?.ecoute === noeud && app.hear(data);
  entree.connect(noeud);
  // Sortie muette : sans elle, certains navigateurs ne font pas tourner le nœud.
  noeud.connect(contexte.destination);
  app.listen(type === 'micro');
  source = { type, flux, noeud: entree, ecoute: noeud };
}
async function choisir(type, fichier) {
  if (type === 'fichier' && !fichier) return $('choix').click();
  try {
    if (type === 'rien') arreter();
    else await ecouter(type, fichier);
    $('accueil').hidden = true;
    $('barre').hidden = false;
    veille();
    reveil();
  } catch (e) {
    const refus = e?.name === 'NotAllowedError';
    if (!refus) console.warn(e);
    dire(typeof e === 'string' ? e : refus ? 'Accès au son refusé' : e?.name === 'NotFoundError' ? 'Aucun micro trouvé' : 'Son illisible', 5);
  }
}
for (const b of document.querySelectorAll('[data-son]')) b.onclick = () => choisir(b.dataset.son);
// Téléphones et tablettes : pas de partage d'onglet du tout.
if (!navigator.mediaDevices?.getDisplayMedia) document.querySelector('[data-son=onglet]').hidden = true;
// L'écran ne s'éteint pas pendant l'écoute.
const veille = () => document.visibilityState === 'visible' && $('accueil').hidden && navigator.wakeLock?.request('screen').catch(() => {});
document.addEventListener('visibilitychange', veille);
// Firefox et Safari partagent l'image d'un onglet, jamais son son.
if (!navigator.mediaDevices?.getSupportedConstraints?.().suppressLocalAudioPlayback) {
  const b = document.querySelector('[data-son=onglet]');
  b.disabled = true;
  b.querySelector('small').textContent = 'Seulement avec Chrome ou Edge';
}
$('choix').onchange = (e) => { if (e.target.files[0]) choisir('fichier', e.target.files[0]); e.target.value = ''; };
addEventListener('dragover', (e) => e.preventDefault());
addEventListener('drop', (e) => {
  e.preventDefault();
  const f = e.dataTransfer.files[0];
  if (f && app) choisir('fichier', f);
});

// ---------- réglages : même texte « clé = valeur » que l'appli PC, gardé par le navigateur
const lire = (texte) => Object.fromEntries(texte.split('\n').filter(Boolean).map((l) => {
  const i = l.indexOf('=');
  return [l.slice(0, i).trim(), l.slice(i + 1).trim()];
}));
const ecrire = (r) => Object.entries(r).map(([k, v]) => `${k} = ${v}`).join('\n');
const IMAGE = ['resolution_auto', 'resolution', 'images_max', 'details_3d', 'ombres', 'halo', 'luminosite', 'contraste', 'saturation'];
let reglages = {};
function regler(changes) {
  // La palette a pu avancer toute seule : on part de l'état réel.
  app.configure(ecrire({ ...lire(app.settings()), ...changes }));
  reglages = lire(app.settings());
  try { localStorage.setItem('psywave', app.settings()); } catch { /* navigation privée */ }
  montrer();
}
const champs = () => document.querySelectorAll('[data-cle]');
function montrer() {
  for (const c of champs()) {
    const v = reglages[c.dataset.cle];
    if (c.type === 'checkbox') c.checked = v === 'true';
    else c.value = v;
    if (c.type === 'range') {
      const n = Number(v);
      c.nextElementSibling.textContent = c.dataset.unite === 's'
        ? (n < 60 ? `${n} s` : `${Math.floor(n / 60)} min${n % 60 ? ' ' + (n % 60) : ''}`)
        : `${Math.round(n * 100)} %`;
    }
  }
  const auto = reglages.resolution_auto === 'true';
  document.querySelector('[data-cle=resolution]').parentElement.hidden = auto;
  const exclues = reglages.fractales_exclues.split(' ');
  for (const c of document.querySelectorAll('[data-code]')) c.checked = !exclues.includes(c.dataset.code);
}
function preparer(noms) {
  const p = document.querySelector('[data-cle=palette]');
  palettes().forEach((n, i) => p.append(new Option(n, i)));
  const code = codes();
  noms.forEach((n, i) => {
    const l = document.createElement('label');
    const c = Object.assign(document.createElement('input'), { type: 'checkbox' });
    c.dataset.code = code[i];
    c.onchange = () => regler({ fractales_exclues: [...document.querySelectorAll('[data-code]:not(:checked)')].map((x) => x.dataset.code).join(' ') });
    l.append(c, n.replace(/ infini.*/, ''));
    $('cycle').append(l);
  });
  for (const c of champs()) {
    c.oninput = () => regler({ [c.dataset.cle]: c.type === 'checkbox' ? c.checked : c.value });
    // Le clavier revient aux raccourcis après un choix à la souris.
    c.onpointerup = () => c.tagName !== 'SELECT' && c.blur();
    if (c.tagName === 'SELECT') c.onchange = () => c.blur();
  }
  $('b-defaut').onclick = () => {
    const d = lire(defaults());
    regler(Object.fromEntries(IMAGE.map((k) => [k, d[k]])));
  };
  let garde = null;
  try { garde = localStorage.getItem('psywave'); } catch { /* navigation privée */ }
  regler(garde ? lire(garde) : {});
}
const bascule = (cle, oui, non) => {
  const v = reglages[cle] !== 'true';
  regler({ [cle]: v });
  dire(v ? oui : non);
};

// ---------- pilotage : flèches tenues, ou distance glissée sur l'image
function vitesse(pas) {
  const v = Math.min(2.5, Math.max(0, Number(reglages.vitesse) + pas));
  regler({ vitesse: v });
  dire(v > 0.001 ? `Vitesse : ${Math.round(v * 100)} %` : 'Arrêt');
}
const FLECHES = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] };
const tenues = new Set();
let saisie = null;
// Touches de vol par leur place : Z S Q D A E sur un clavier français.
const VOL = ['KeyW', 'KeyS', 'KeyA', 'KeyD', 'KeyQ', 'KeyE'];
const libreEcran = (e) => !e.ctrlKey && !e.altKey && !e.metaKey && !e.target.matches?.('input, select, audio');
// En vol 3D, la souris est prise comme dans un jeu. Échap la rend, un clic la reprend.
// Seulement si une vraie souris a bougé : sans souris branchée, Chrome sous Linux plante.
let souris = false;
addEventListener('pointermove', (e) => { souris = e.pointerType === 'mouse'; }, true);
const prise = () => document.pointerLockElement === canvas;
async function prendre() {
  if (!souris || prise() || !app.manual() || !app.solid() || document.body.classList.contains('tactile') || !canvas.requestPointerLock) return;
  // Sans accélération du système quand le navigateur le permet.
  try { await canvas.requestPointerLock({ unadjustedMovement: true }); } catch { try { await canvas.requestPointerLock(); } catch { /* refusé : glisser marche toujours */ } }
}
addEventListener('mousemove', (e) => prise() && app.look(e.movementX, e.movementY));
document.addEventListener('pointerlockchange', () => {
  saisie = null;
  if (!prise() && app.manual() && app.solid() && $('panneau').hidden) dire('Clic : reprendre la souris · V quitter', 4);
});
/** Manette : la première qui bouge, en disposition standard. */
let manette = null;
function lireManette() {
  const actives = [...navigator.getGamepads?.() ?? []].filter((m) => m?.connected && m.mapping === 'standard');
  const bouge = (m) => m.buttons.some((b) => b.pressed) || m.axes.some((a) => Math.abs(a) > 0.4);
  const m = actives.find((x) => x.index === manette) ?? null;
  if (!m || !bouge(m)) manette = (actives.find(bouge) ?? m)?.index ?? null;
  const g = document.hasFocus() ? actives.find((x) => x.index === manette) : null;
  if (!g) return app.pad([], [], 0);
  const v = (i) => g.buttons[i]?.value ?? 0;
  return app.pad(g.axes.slice(0, 4), [v(6), v(7)], g.buttons.reduce((s, b, i) => s | (b.pressed && i < 16 ? 1 << i : 0), 0));
}
addEventListener('gamepadconnected', () => dire('Manette : manches diriger · Y contrôle manuel · A plongée suivante · X autre fractale', 5));
function manuel() {
  app.set_manual(!app.manual());
  lacher();
  $('b-manuel').setAttribute('aria-pressed', app.manual());
  if (!app.manual()) return dire('Plongée automatique');
  $('panneau').hidden = true;
  prendre();
  if (document.body.classList.contains('tactile')) {
    return dire(app.solid() ? 'Manche : voler · glisser : regarder' : 'Glisser : se déplacer · pincer : zoomer', 5);
  }
  dire(app.solid()
    ? 'Z S Q D voler · souris ou flèches regarder · A E pencher · molette vitesse · R face à la fractale · V quitter'
    : 'Souris glissée ou flèches se déplacer · molette ou Z S zoomer · A E tourner · R retrouver du détail · N nouveau départ · V quitter', 8);
}
function molette(crans, e) {
  if (!app.manual()) return vitesse(crans * 0.1);
  if (app.solid()) return dire(`Vitesse : ${Math.round(app.hurry(crans) * 100)} %`);
  const h = innerHeight / 2;
  app.zoom(crans, e?.clientX === undefined ? 0 : (e.clientX - innerWidth / 2) / h, e?.clientY === undefined ? 0 : (h - e.clientY) / h);
}
function orienter(e) {
  if (!app) return;
  const borne = (v) => Math.min(1, Math.max(-1, v));
  if (app.manual()) {
    if (saisie && e?.clientX !== undefined) {
      const h = innerHeight / 2;
      app.drag((e.clientX - saisie[0]) / h, (saisie[1] - e.clientY) / h);
      saisie = [e.clientX, e.clientY];
      return;
    }
    const t = (k) => +tenues.has(k);
    const [z, s, q, d, a, r] = VOL.map(t);
    return app.fly(borne(d - q + manche[0]), borne(z - s + manche[1]), t('ArrowRight') - t('ArrowLeft'), t('ArrowUp') - t('ArrowDown'), r - a);
  }
  if (saisie && e?.clientX !== undefined) {
    const k = 4 / innerHeight;
    return app.steer(borne((e.clientX - saisie[0]) * k), borne((saisie[1] - e.clientY) * k));
  }
  const d = [...tenues].map((f) => FLECHES[f] ?? [0, 0]);
  app.steer(borne(d.reduce((s, v) => s + v[0], 0)), borne(d.reduce((s, v) => s + v[1], 0)));
}
// Doigts posés sur l'image, et position du manche tactile (droite, avant).
const doigts = new Map();
let manche = [0, 0];
const lacher = () => { saisie = null; doigts.clear(); tenues.clear(); pousser(0, 0); };
function pousser(x, y) {
  manche = [x, y];
  $('manche').firstElementChild.style.transform = `translate(${x * 40}px, ${-y * 40}px)`;
  orienter();
}
{
  const m = $('manche');
  const suivre = (e) => {
    if (!m.hasPointerCapture(e.pointerId)) return;
    const r = m.getBoundingClientRect();
    const [x, y] = [(e.clientX - r.left - r.width / 2) / 50, (r.top + r.height / 2 - e.clientY) / 50];
    const l = Math.max(1, Math.hypot(x, y));
    pousser(x / l, y / l);
  };
  m.addEventListener('pointerdown', (e) => { m.setPointerCapture(e.pointerId); suivre(e); });
  m.addEventListener('pointermove', suivre);
  for (const fin of ['pointerup', 'pointercancel']) m.addEventListener(fin, () => pousser(0, 0));
}
const tactile = (e) => document.body.classList.toggle('tactile', e.pointerType === 'touch');
addEventListener('pointerdown', tactile, true);
document.body.classList.toggle('tactile', matchMedia('(pointer: coarse)').matches);
/** Deux doigts sur une carte 2D : elle suit leur milieu et leur écart. */
function pincer(e) {
  const avant = [...doigts.values()];
  doigts.set(e.pointerId, [e.clientX, e.clientY]);
  if (!app.manual() || app.solid()) return;
  const milieu = ([a, b]) => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
  const ecart = ([a, b]) => Math.max(20, Math.hypot(a[0] - b[0], a[1] - b[1]));
  const apres = [...doigts.values()];
  const [m, n, h] = [milieu(avant), milieu(apres), innerHeight / 2];
  app.drag((n[0] - m[0]) / h, (m[1] - n[1]) / h);
  // Un cran de zoom vaut 0,22 en logarithme.
  app.zoom(Math.log(ecart(apres) / ecart(avant)) / 0.22, (n[0] - innerWidth / 2) / h, (h - n[1]) / h);
}
addEventListener('keydown', (e) => {
  // Dans un curseur ou une liste, les flèches règlent la valeur.
  if (!FLECHES[e.key] || e.ctrlKey || e.altKey || e.metaKey || e.target.matches?.('input, select, audio')) return;
  e.preventDefault();
  tenues.add(e.key);
  orienter();
});
addEventListener('keyup', (e) => { if (tenues.delete(e.key) | tenues.delete(e.code)) orienter(); });
addEventListener('blur', lacher);
canvas.addEventListener('pointerdown', (e) => {
  if (e.button !== 0 || prise()) return;
  prendre();
  if (doigts.size > 1) return;
  canvas.setPointerCapture(e.pointerId);
  doigts.set(e.pointerId, [e.clientX, e.clientY]);
  saisie = [e.clientX, e.clientY];
});
canvas.addEventListener('pointermove', (e) => {
  if (!app || !doigts.has(e.pointerId)) return;
  if (doigts.size > 1) return pincer(e);
  doigts.set(e.pointerId, [e.clientX, e.clientY]);
  if (saisie) orienter(e);
});
for (const fin of ['pointerup', 'pointercancel']) {
  canvas.addEventListener(fin, (e) => {
    if (!doigts.delete(e.pointerId)) return;
    // Le doigt restant reprend la main, sans saut.
    saisie = [...doigts.values()][0] ?? null;
    orienter();
  });
}
canvas.addEventListener('wheel', (e) => {
  e.preventDefault();
  if (app) molette(-Math.sign(e.deltaY) * Math.min(1, Math.abs(e.deltaY) / 60), e);
}, { passive: false });

// ---------- commandes
const actions = {
  ' ': () => dire(app.next()),
  n: () => { app.dive_again(); dire('Plongée suivante'); },
  b: () => dire(app.dive_back() ? 'Plongée précédente' : 'Pas de plongée précédente'),
  v: manuel,
  r: () => app.manual() && app.face(),
  '+': () => molette(2),
  '=': () => molette(2),
  '-': () => molette(-2),
  Tab: () => { app.set_solid(!app.solid()); dire(app.solid() ? 'Mode 3D' : 'Mode 2D'); },
  p: () => { regler({ palette: (Number(lire(app.settings()).palette) + 1) % palettes().length }); dire('Palette : ' + palettes()[reglages.palette]); },
  c: () => bascule('couleurs_evolutives', 'Couleurs évolutives', 'Couleurs fixes'),
  d: () => bascule('mode_doux', 'Mode doux activé', 'Mode doux désactivé'),
  f: () => (document.fullscreenElement ? document.exitFullscreen() : document.documentElement.requestFullscreen()).catch(() => dire('Plein écran refusé')),
  i: () => ($('mesures').hidden = !$('mesures').hidden),
  m: () => { $('panneau').hidden = !$('panneau').hidden; reglages = lire(app.settings()); montrer(); reveil(); },
  s: () => { $('accueil').hidden = !$('accueil').hidden; $('barre').hidden = false; reveil(); },
  Escape: () => { if (!$('panneau').hidden) $('panneau').hidden = true; else if (app.manual()) manuel(); },
  h: () => dire('Espace autre fractale · N / B plongée suivante / précédente · flèches ou souris orienter · molette vitesse · V contrôle manuel · Tab 2D/3D · M réglages · S son · P palette · C couleurs · D doux · F plein écran · I mesures', 7),
};
addEventListener('keydown', (e) => {
  if (!app || e.repeat || e.ctrlKey || e.altKey || e.metaKey) return;
  if (app.manual() && VOL.includes(e.code) && libreEcran(e)) {
    e.preventDefault();
    tenues.add(e.code);
    return orienter();
  }
  // Tab et Espace servent d'abord à parcourir l'accueil et le panneau ouverts.
  const libre = $('accueil').hidden && $('panneau').hidden;
  if (!libre && (e.key === 'Tab' || e.key === ' ')) return;
  const a = actions[e.key.length === 1 ? e.key.toLowerCase() : e.key];
  if (a) { e.preventDefault(); a(); }
});
const boutons = { 'b-son': 's', 'b-mode': 'Tab', 'b-suite': 'n', 'b-avant': 'b', 'b-manuel': 'v', 'b-quitter': 'v', 'b-face': 'r', 'b-reglages': 'm', 'b-fermer': 'm', 'b-plein': 'f' };
for (const [id, touche] of Object.entries(boutons)) $(id).onclick = (e) => { actions[touche](); e.currentTarget.blur(); };
canvas.addEventListener('pointerdown', () => ($('panneau').hidden = true));

// ---------- image
function taille() {
  const d = devicePixelRatio || 1;
  return [Math.round(innerWidth * d), Math.round(innerHeight * d)];
}
/** Images par seconde de l'écran, d'après l'écart le plus courant entre deux images. */
function cadence() {
  return new Promise((fini) => {
    const t = [];
    const suite = (now) => {
      t.push(now);
      if (t.length < 40) return requestAnimationFrame(suite);
      const e = t.slice(1).map((x, i) => x - t[i]).sort((a, b) => a - b);
      fini(1000 / e[e.length >> 1]);
    };
    requestAnimationFrame(suite);
  });
}

async function demarrer() {
  await init();
  const hz = await cadence();
  [canvas.width, canvas.height] = taille();
  const noms = names();
  const solides = first_solid();
  const premiere = Number(options.get('fractale') ?? noms.indexOf('Cristal infini'));
  const debut = performance.now();
  app = await App.open(canvas, graine, premiere, options.has('webgl'));
  app.pace(hz);
  console.info(`PsyWave : ${app.backend()} | ${canvas.width}x${canvas.height} | ${hz.toFixed(0)} Hz | ouvert en ${(performance.now() - debut).toFixed(0)} ms`);

  const groupes = ['2D', '3D'].map((label) => Object.assign(document.createElement('optgroup'), { label }));
  noms.forEach((n, i) => groupes[+(i >= solides)].append(new Option(n, i)));
  $('fractale').append(...groupes);
  $('fractale').onchange = (e) => { app.show(Number(e.target.value)); e.target.blur(); };

  preparer(noms);

  // Destinations 2D : une recherche à la fois, dans un autre fil.
  const chercheur = new Worker('destinations.js', { type: 'module' });
  let libre = false;
  chercheur.onmessage = ({ data }) => {
    if (data.plan) app.plan(data.formule, data.plan);
    libre = true;
  };
  chercheur.postMessage({ graine });

  let redim = false;
  addEventListener('resize', () => (redim = true));
  let affiche = -1, derniere = 0, prochaine = 0;
  const image = (now) => {
    requestAnimationFrame(image);
    if (redim) {
      redim = false;
      app.resize(...([canvas.width, canvas.height] = taille()));
    }
    const limite = Number(reglages.images_max);
    if (limite && limite < hz - 5) {
      // Marge d'un quart d'image : les horloges ne tombent jamais tout à fait juste.
      if (now < prochaine - 250 / hz) return;
      prochaine = Math.max(prochaine + 1000 / limite, now);
    }
    app.pace(limite ? Math.min(limite, hz) : hz);
    for (const k of lireManette().split(',')) actions[k]?.();
    if (prise() && !(app.manual() && app.solid() && $('panneau').hidden)) document.exitPointerLock();
    app.frame(now);
    if (libre) {
      const formule = app.wants();
      if (formule >= 0) { libre = false; chercheur.postMessage({ formule }); }
    }
    document.body.classList.toggle('manuel', app.manual());
    document.body.classList.toggle('volume', app.solid());
    if (app.kind() !== affiche) $('fractale').value = affiche = app.kind();
    if (now - derniere > 500) {
      derniere = now;
      $('echelle').textContent = reglages.resolution_auto === 'true' ? `${Math.round(app.scale() * 100)} %` : '';
      if (app.lost() && $('message').hidden) dire(document.body.classList.contains('tactile') ? 'Recentrer : retrouver la fractale' : 'R  retrouver la fractale');
      if (!$('mesures').hidden) $('mesures').textContent = app.stats();
    }
  };
  requestAnimationFrame(image);
  // Pour les essais automatiques.
  window.psywave = { app, etat: () => ({ stats: app.stats(), entend: app.hears(), source: source?.type ?? null }) };
}
demarrer().catch((e) => {
  console.error(e);
  $('accueil').hidden = true;
  dire("PsyWave ne peut pas s'afficher ici. Essayez Chrome ou Edge à jour, avec l'accélération graphique activée.", 0);
});
