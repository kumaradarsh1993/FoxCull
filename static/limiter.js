// Keeps the film's sound under full scale. A song over loud wind adds up to more
// than a speaker can play, and what doesn't fit would be cut off: that is the
// crackle. This turns it down for a moment instead, starting 5 ms before the
// peak arrives, the way ffmpeg's `alimiter` does in the export (same limit, same
// times: see build_sound_filter in commands.rs). Below the limit nothing changes.
// A file of its own because the page may only run scripts from itself (CSP).
const LIMIT = 0.97;
const ATTACK_S = 0.005;
const RELEASE_S = 0.08;

class Limiter extends AudioWorkletProcessor {
  constructor() {
    super();
    const n = Math.max(1, Math.round(ATTACK_S * sampleRate));
    this.n = n;
    this.late = [new Float32Array(n), new Float32Array(n)];
    // What each sample waiting in there needs to be turned down to.
    this.need = new Float32Array(n).fill(1);
    this.at = 0;
    this.gain = 1;
    this.fall = 0;
    this.back = 1 - Math.exp(-1 / (RELEASE_S * sampleRate));
    this.least = 1;
    this.port.onmessage = () => {
      this.port.postMessage(this.least);
      this.least = 1;
    };
  }
  process(inputs, outputs) {
    const input = inputs[0];
    const out = outputs[0];
    const { n, late, need } = this;
    const l = input[0];
    const r = input[1] ?? l;
    for (let i = 0; i < out[0].length; i++) {
      const a = l ? l[i] : 0;
      const b = r ? r[i] : 0;
      const peak = Math.max(Math.abs(a), Math.abs(b));
      const k = this.at;
      const x = late[0][k];
      const y = late[1][k];
      const now = need[k];
      late[0][k] = a;
      late[1][k] = b;
      need[k] = peak > LIMIT ? LIMIT / peak : 1;
      this.at = k + 1 === n ? 0 : k + 1;
      // A new peak n samples ahead: go down in a straight line that arrives with
      // it, unless something nearer already goes down faster.
      if (need[k] < this.gain) this.fall = Math.max(this.fall, (this.gain - need[k]) / n);
      if (this.fall > 0) {
        this.gain -= this.fall;
        // Down far enough for everything still waiting?
        let low = 1;
        if (this.gain <= need[k] || now < 1) {
          for (let j = 0; j < n; j++) if (need[j] < low) low = need[j];
          if (this.gain <= low) {
            this.gain = Math.max(this.gain, Math.min(low, this.gain + this.fall));
            this.fall = 0;
          }
        }
      } else if (this.gain < 1) {
        let low = 1;
        for (let j = 0; j < n; j++) if (need[j] < low) low = need[j];
        this.gain = Math.min(low, this.gain + (1 - this.gain) * this.back);
      }
      const g = Math.min(this.gain, now);
      if (g < this.least) this.least = g;
      out[0][i] = x * g;
      if (out[1]) out[1][i] = y * g;
    }
    return true;
  }
}
registerProcessor("foxcull-limiter", Limiter);
