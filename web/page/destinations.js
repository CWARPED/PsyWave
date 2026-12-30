// Fil à part : cherche les zooms 2D sans jamais ralentir l'image.
import init, { Scout } from './psywave_web.js';
let scout;
onmessage = async ({ data }) => {
  if (data.graine !== undefined) {
    await init();
    scout = new Scout(data.graine);
    postMessage({ pret: true });
    return;
  }
  const plan = scout.search(data.formule);
  postMessage({ formule: data.formule, plan }, plan ? [plan.buffer] : []);
};
