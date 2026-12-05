// Regenerates data/kits.json and tests/data/golden.json from the Drum Synth JS sources.
// usage (from this repo): node tools/export-kits.mjs ../Drum-Synth-JS
import { writeFileSync, mkdirSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { join } from 'node:path';

const root = process.argv[2] ?? '../Drum-Synth-JS';
const here = new URL('..', import.meta.url).pathname;
mkdirSync(join(here, 'data'), { recursive: true });
mkdirSync(join(here, 'tests/data'), { recursive: true });
const ds = await import(pathToFileURL(join(root, 'src/drum-synth.js')));
const k = await import(pathToFileURL(join(root, 'src/kits.js')));
const voices = Object.keys(ds.PRESETS);

const info = {
  'middle-eastern': ['Middle Eastern Percussion', 'Darbuka doum, tek and slap; riq taps and jingles, daf, and finger cymbals. Synthesized interpretations.'],
  latin: ['Latin Percussion', 'Open and slapped conga, low/high bongos, timbale, claves, maracas, and a güiro scrape. Synthesized interpretations.'],
  'west-african': ['West African Percussion', 'Djembe bass, tone and slap; bending talking drum, shekere, and high/low gankogui bells. Synthesized interpretations.'],
  'indian-2': ['Indian Percussion II', 'Mridangam bass, treble and muted strokes; kanjira, dhol, khanjari, and ghungroo bells. Synthesized interpretations.'],
  indian: ['Indian Percussion', 'Tabla, bending bayan, dholak, ghatam, and ringing manjira. Synthesized interpretations with open and muted strokes.'],
  'original-refined': ['Drum Synth', 'Shaped pitch sweeps, independent layers, and focused noise filters.'],
  '808-refined': ['808-inspired', 'Deep bass drums, crisp claps, and tightly tuned metallic hats.'],
  'electro-fm': ['Electro / FM', 'Triangle-weighted kicks, pulse snares, and FM percussion with sharper waveforms.'],
  minimal: ['Minimal', 'Short thumps, dry claps, delicate hats, and tiny tonal clicks.'],
  'deep-dub': ['Deep / Dub', 'Rounded low drums, dark hats, muted claps, and lingering percussion.'],
  'retro-arcade': ['Retro Arcade', 'Square-wave bleeps, narrow pulse tones, and triangle kicks with game-inspired pitch sweeps.'],
  'soft-dusty': ['Soft / Dusty', 'Gentle attacks, dark rattles, damped hats, and soft tonal knocks.'],
  industrial: ['Industrial', 'Saw-driven kicks and snares, pulse-metal clangs, and detuned hats.'],
  original: ['Original', 'The first Drum Synth presets (library only; not offered in the demo).'],
  '808': ['808 (classic)', 'The first 808-inspired presets (library only; superseded by 808-inspired).'],
};
const world = {
  indian: [k.INDIAN_PERCUSSION, k.INDIAN_LABELS, k.INDIAN_GROOVE, 96],
  'indian-2': [k.INDIAN_PERCUSSION_2, k.INDIAN_2_LABELS, k.INDIAN_2_GROOVE, 108],
  'west-african': [k.WEST_AFRICAN_PERCUSSION, k.WEST_AFRICAN_LABELS, k.WEST_AFRICAN_GROOVE, 112],
  'middle-eastern': [k.MIDDLE_EASTERN_PERCUSSION, k.MIDDLE_EASTERN_LABELS, k.MIDDLE_EASTERN_GROOVE, 104],
  latin: [k.LATIN_PERCUSSION, k.LATIN_LABELS, k.LATIN_GROOVE, 116],
};
// Demo order first, then the two library-only kits.
const demoOrder = ['middle-eastern', 'latin', 'west-african', 'indian-2', 'indian', 'original-refined', '808-refined',
  'electro-fm', 'minimal', 'industrial', 'deep-dub', 'retro-arcade', 'soft-dusty'];
const order = [...demoOrder, 'original', '808'];
const kits = order.map(id => {
  const kit = k.KITS[id];
  const w = world[id];
  return {
    id, name: info[id][0], description: info[id][1], demo: demoOrder.includes(id),
    voices: voices.map(v => kit[v]),
    labels: w ? voices.map(v => w[1][v]) : null,
    groove: w ? voices.map(v => [...w[2][v]]) : null,
    grooveBpm: w ? w[3] : null,
    instruments: w ? Object.entries(w[0]).map(([iid, s]) => ({ id: iid, name: s.name, voice: s.voice })) : null,
  };
});
writeFileSync(join(here, 'data/kits.json'), JSON.stringify({ voices, kits, refinementNotes: voices.map(v => k.REFINEMENT_NOTES[v]) }));

// Reference renders: summary statistics plus every 97th sample, for tests/golden.rs.
const golden = [];
for (const kit of order) for (const voice of voices) for (const velocity of [1, 0.5]) {
  const sr = 22050;
  const { samples } = ds.render(voice, k.KITS[kit][voice], { sampleRate: sr, velocity });
  let sum = 0, sumsq = 0, peak = 0; const picks = [];
  samples.forEach((s, i) => { sum += s; sumsq += s * s; peak = Math.max(peak, Math.abs(s)); if (i % 97 === 0) picks.push(s); });
  golden.push({ kit, voice, velocity, sampleRate: sr, len: samples.length, sum, sumsq, peak, picks });
}
// Legacy-macro merges and the default presets.
const merges = [
  ['snare', { decay: 0.32, noise: 0.85, seed: 123 }],
  ['kick', { frequency: 48, decay: 0.7, pitchDrop: 3.5, drive: 1.2 }],
  ['clap', { decay: 0.5 }], ['clap', { noiseDecay: 0.4 }], ['openHat', { tone: 0.2, snap: 0.6, attack: 0.01 }],
  ['tom', { decay: 1, tailDecay: 0.2 }], ['cowbell', {}],
].map(([voice, overrides]) => ({ voice, overrides, resolved: ds.resolveParams(voice, overrides) }));
writeFileSync(join(here, 'tests/data/golden.json'), JSON.stringify({ renders: golden, merges, presets: ds.PRESETS }));
console.log('kits', kits.length, 'renders', golden.length);
