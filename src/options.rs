//! Options de la ligne de commande.

pub const HELP: &str = "PsyWave
  --fenetre          ouvre dans une fenêtre au lieu du plein écran
  --3d               démarre en 3D
  --micro            écoute le micro au lieu du son du PC
  --sortie NOM       écoute une sortie audio précise (Linux : pactl list short sinks)
  --graine N         rejoue le même enchaînement
Essais :
  --duree S          quitte après S secondes
  --mesures F.csv    écrit une ligne de mesures par seconde
  --captures DIR:S   enregistre une image toutes les S secondes
  --touches 5:f,8:m  simule des touches (seconde:touche) ;
                     gauche, droite, haut, bas : appuie, puis relâche la fois suivante";

#[derive(Default)]
pub struct Options {
    pub windowed: bool,
    pub solid: bool,
    pub mic: bool,
    pub sink: Option<String>,
    pub seed: Option<u64>,
    pub secs: Option<f32>,
    pub metrics: Option<String>,
    pub captures: Option<(String, f32)>,
    pub keys: Vec<(f32, String)>,
}

pub fn options() -> Result<Options, String> {
    let mut o = Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = || args.next().ok_or(format!("valeur manquante après {a}"));
        match a.as_str() {
            "--fenetre" => o.windowed = true,
            "--3d" => o.solid = true,
            "--micro" => o.mic = true,
            "--sortie" => o.sink = Some(val()?),
            "--graine" => o.seed = Some(val()?.parse().map_err(|_| "graine invalide")?),
            "--duree" => o.secs = Some(val()?.parse().map_err(|_| "durée invalide")?),
            "--mesures" => o.metrics = Some(val()?),
            "--captures" => {
                let v = val()?;
                let (d, s) = v.rsplit_once(':').ok_or("format attendu : DIR:S")?;
                o.captures = Some((d.into(), s.parse().map_err(|_| "intervalle invalide")?));
            }
            "--touches" => {
                for k in val()?.split(',') {
                    let (t, k) = k.split_once(':').ok_or("format attendu : 5:f,8:m")?;
                    o.keys.push((t.parse().map_err(|_| "seconde invalide")?, k.into()));
                }
            }
            "--aide" | "--help" | "-h" => return Err(String::new()),
            _ => return Err(format!("option inconnue : {a}")),
        }
    }
    Ok(o)
}
