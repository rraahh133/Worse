import {readFileSync, writeFileSync} from "node:fs";

const read = (path) => JSON.parse(readFileSync(new URL(path, import.meta.url), "utf8"));
const {fps, scenes} = read("../src/timeline.json");
const {lines} = read("../src/narration.json");
const RATE = 44100;
const starts = scenes.reduce((list, [, length]) => [...list, list[list.length - 1] + length / fps], [0]);
const total = starts[starts.length - 1];
const size = Math.ceil(total * RATE);
const left = new Float32Array(size);
const right = new Float32Array(size);

let seed = 7;
const noise = () => ((seed = (seed * 16807) % 2147483647) / 2147483647) * 2 - 1;

const add = (at, length, pan, sample) => {
  const first = Math.max(0, Math.floor(at * RATE));
  for (let i = 0; i < length * RATE && first + i < size; i++) {
    const value = sample(i / RATE);
    left[first + i] += value * (1 - pan);
    right[first + i] += value * (1 + pan);
  }
};

const hz = (note) => 440 * 2 ** ((note - 69) / 12);
const CHORDS = [[45, 57, 60, 64], [41, 57, 60, 65], [48, 55, 60, 64], [43, 55, 59, 62]];
const BEAT = 0.6;
const BAR = BEAT * 4;

for (let bar = 0; bar * BAR < total; bar++) {
  const chord = CHORDS[bar % CHORDS.length];
  chord.forEach((note, i) => {
    add(bar * BAR, BAR + 1.2, (i - 1.5) * 0.18, (t) => {
      const shape = Math.min(1, t / 0.7) * Math.min(1, (BAR + 1.2 - t) / 1.2);
      return shape * 0.045 * (Math.sin(2 * Math.PI * hz(note) * t) + 0.5 * Math.sin(2 * Math.PI * hz(note) * 1.004 * t));
    });
  });
  for (let step = 0; step < 8; step++) {
    const at = bar * BAR + step * BEAT * 0.5;
    if (at < starts[1] || at > starts[starts.length - 2]) continue;
    const note = chord[1 + (step % 3)] + 12;
    add(at, 0.35, step % 2 ? 0.4 : -0.4, (t) => 0.05 * Math.exp(-t * 14) * Math.sin(2 * Math.PI * hz(note) * t));
    add(at, 0.3, 0, (t) => 0.09 * Math.exp(-t * 9) * Math.sin(2 * Math.PI * hz(chord[0] - 12) * t));
    if (at < starts[2]) continue;
    let last = 0;
    add(at + BEAT * 0.25, 0.08, step % 2 ? -0.3 : 0.3, (t) => {
      const raw = noise();
      const high = raw - last;
      last = raw;
      return 0.035 * Math.exp(-t * 70) * high;
    });
    if (step % 2 === 0) add(at, 0.4, 0, (t) => 0.24 * Math.exp(-t * 11) * Math.sin(2 * Math.PI * (48 * t + 3 * (1 - Math.exp(-t * 30)))));
    if (step % 4 === 2) add(at, 0.2, 0, (t) => 0.09 * Math.exp(-t * 26) * noise());
  }
}

starts.slice(1, -1).forEach((at, i) => {
  let low = 0;
  add(at - 0.55, 1.1, i % 2 ? 0.35 : -0.35, (t) => {
    const swell = Math.exp(-(((t - 0.55) / 0.2) ** 2));
    low += (noise() - low) * (0.02 + swell * 0.22);
    return low * swell * 0.3;
  });
  [81, 88].forEach((note, j) => add(at + j * 0.07, 1.4, 0, (t) => 0.035 * Math.exp(-t * 3.5) * Math.sin(2 * Math.PI * hz(note) * t)));
});

const loudest = (channel) => channel.reduce((max, v) => Math.max(max, Math.abs(v)), 0);

const readWave = (path) => {
  const file = readFileSync(new URL(path, import.meta.url));
  let at = 12;
  let rate = 0;
  while (at + 8 <= file.length) {
    const id = file.toString("ascii", at, at + 4);
    const length = file.readUInt32LE(at + 4);
    if (id === "fmt ") rate = file.readUInt32LE(at + 12);
    if (id === "data") return {rate, samples: Float32Array.from({length: length / 2}, (_, i) => file.readInt16LE(at + 8 + i * 2) / 32768)};
    at += 8 + length + (length % 2);
  }
  throw new Error(`no audio data in ${path}`);
};

const voice = new Float32Array(size);
lines.forEach(([scene, offset], index) => {
  const {rate, samples} = readWave(`../public/voice/${String(index).padStart(2, "0")}.wav`);
  const gain = 0.85 / loudest(samples);
  const first = Math.round((starts[scenes.findIndex(([id]) => id === scene)] + offset) * RATE);
  for (let i = 0; i < (samples.length * RATE) / rate && first + i < size; i++) {
    const at = (i * rate) / RATE;
    const low = Math.floor(at);
    const next = samples[Math.min(low + 1, samples.length - 1)];
    voice[first + i] += (samples[low] + (next - samples[low]) * (at - low)) * gain;
  }
});

const music = 0.55 / Math.max(loudest(left), loudest(right));
let envelope = 0;
const duck = new Float32Array(size);
for (let i = size - 1; i >= 0; i--) {
  envelope = Math.max(Math.abs(voice[i]) > 0.03 ? 1 : 0, envelope - 1 / (RATE * 0.25));
  duck[i] = envelope;
}
envelope = 0;
for (let i = 0; i < size; i++) {
  envelope = Math.max(duck[i], envelope - 1 / (RATE * 0.45));
  const level = music * (1 - 0.6 * envelope);
  left[i] = left[i] * level + voice[i];
  right[i] = right[i] * level + voice[i];
}
const peak = Math.max(loudest(left), loudest(right));

const out = Buffer.alloc(44 + size * 4);
out.write("RIFF", 0);
out.writeUInt32LE(36 + size * 4, 4);
out.write("WAVEfmt ", 8);
out.writeUInt32LE(16, 16);
out.writeUInt16LE(1, 20);
out.writeUInt16LE(2, 22);
out.writeUInt32LE(RATE, 24);
out.writeUInt32LE(RATE * 4, 28);
out.writeUInt16LE(4, 32);
out.writeUInt16LE(16, 34);
out.write("data", 36);
out.writeUInt32LE(size * 4, 40);
for (let i = 0; i < size; i++) {
  const fade = Math.min(1, i / (RATE * 1.5), (size - i) / (RATE * 2.5));
  out.writeInt16LE(Math.round((left[i] / peak) * 0.89 * fade * 32767), 44 + i * 4);
  out.writeInt16LE(Math.round((right[i] / peak) * 0.89 * fade * 32767), 46 + i * 4);
}
writeFileSync(new URL("../public/soundtrack.wav", import.meta.url), out);
console.log(`soundtrack ${total}s`);
