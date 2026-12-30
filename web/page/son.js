// Dans le fil audio du navigateur : mélange en mono, 48 kHz, et envoie par petits blocs.
class Ecoute extends AudioWorkletProcessor {
  constructor() {
    super();
    this.bloc = new Float32Array(256);
    this.n = 0;
    this.pos = 0; // position de lecture entre deux échantillons d'entrée
    this.avant = 0;
  }
  process([entree]) {
    const voies = entree.length;
    if (!voies) return true;
    const pas = sampleRate / 48000;
    for (let i = 0; i < entree[0].length; i++) {
      let x = 0;
      for (const v of entree) x += v[i];
      x /= voies;
      for (; this.pos < 1; this.pos += pas) {
        this.bloc[this.n++] = this.avant + (x - this.avant) * this.pos;
        if (this.n === 256) {
          this.port.postMessage(this.bloc);
          this.n = 0;
        }
      }
      this.pos -= 1;
      this.avant = x;
    }
    return true;
  }
}
registerProcessor('ecoute', Ecoute);
