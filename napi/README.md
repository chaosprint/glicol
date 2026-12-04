# `glicol-napi`

Native N-API bindings for the [Glicol](https://glicol.org/) audio engine (**Bun** and **Node.js**), supporting both zero-allocation 128-sample block stepping and offline audio/WAV rendering outside the browser.

## Build & Test

Requires a Rust toolchain (`cargo` / `rustc`) and Bun or Node.js.

```bash
bun install
bun run build
bun test
```

## Quick Start

### 128-sample block-by-block processing

```ts
import { Engine, GLICOL_BLOCK_SIZE, WavFormat, encodeWav } from "./index.js";

const engine = new Engine({ sampleRate: 44100, bpm: 120 });
engine.run("o: sin 440 >> mul 0.4");

// Zero-allocation planar stereo (128 frames per channel)
const outLeft = new Float32Array(GLICOL_BLOCK_SIZE);
const outRight = new Float32Array(GLICOL_BLOCK_SIZE);
engine.nextBlockInto(outLeft, outRight);

// Zero-allocation interleaved stereo ([L0, R0, ...], 256 floats)
const interleaved = new Float32Array(GLICOL_BLOCK_SIZE * 2);
engine.nextBlockInterleavedInto(interleaved);

// Live parameter update between 128-sample blocks
engine.sendMsg("o,0,0,880");
engine.nextBlockInterleavedInto(interleaved);

// Encode captured interleaved PCM to RIFF WAVE
const wav = encodeWav(interleaved, engine.sampleRate, 2, WavFormat.Pcm16);
```

### Object chains (`play` / `stop`) & offline WAV rendering

```ts
import { Engine, WavFormat } from "./index.js";

const engine = new Engine({ sampleRate: 44100, bpm: 124 });
engine.play({
  o: "seq 60 64 67 72 >> sawsynth 0.01 0.2 >> lpf 1800 1.0 >> mul 0.5",
});

const wav = engine.renderWav(4.0, WavFormat.Pcm16);
await Bun.write("out.wav", wav);

engine.stop();
```

### Custom samples

```ts
engine.addSample("kick", monoFloat32Array, 1, 44100);
engine.addSampleStereo("pad", leftFloat32Array, rightFloat32Array, 44100);
engine.run("o: imp 2 >> sp \\kick");
```

## API Reference

### `new Engine(options?: EngineOptions)`
Creates an independent Glicol engine instance (no global singleton).
- `sampleRate?: number` — Sample rate in Hz (default `44100`)
- `bpm?: number` — Tempo in BPM (default `120`)
- `seed?: number` — RNG seed (default `42`)
- `trackAmp?: number` — Track amplitude (default `1.0`)
- `isLiveCoding?: boolean` — Live-coding mode flag (default `true`)

### Graph & Control
- `run(code: string)` — Parses and updates the active audio graph; throws a descriptive error on syntax, missing sample, or missing reference errors.
- `play(chains: Record<string, string | { code: string }>)` — Formats a map of chains into Glicol DSL and calls `run()`. Accepts raw chain strings or `{ code }` objects.
- `stop()` — Clears active chains (`run("")`) while keeping loaded samples intact.
- `sendMsg(msg: string)` — Sends `;`-separated `chain,nodeIndex,paramIndex,value` updates. Validates syntax, bounds, and finite numeric values atomically before dispatch.
- `setBPM(bpm: number)` — Updates tempo and notifies active graph nodes.
- `setSampleRate(sr: number)` — Sets sample rate for newly created nodes.
- `setSeed(seed: number)` — Sets RNG seed for newly created nodes.
- `setTrackAmp(amp: number)` — Sets track amplitude.
- `liveCodingMode(enabled: boolean)` — Toggles live-coding mode.
- `reset(options?: EngineOptions)` — Atomically clears the graph, clock, and loaded samples; preserves `sampleRate` unless overridden and resets other options to defaults.

### Samples
- `addSample(name, data, channels?, sampleRate?)` — Registers a mono (`channels = 1`) or planar concatenated stereo (`channels = 2`, `[...left, ...right]`) `Float32Array`. Leading `\` is added automatically if omitted.
- `addSampleStereo(name, left, right, sampleRate?)` — Registers a stereo sample from separate left/right `Float32Array` channels.
- `sampleNames` *(getter)* — Sorted list of currently registered sample names.

### Block Stepping (128 frames)
All block methods optionally accept `inputLeft` / `inputRight` `Float32Array`s routed to `~input`. Omitted input channels are automatically zeroed so previous blocks never bleed through.
- `nextBlockInto(outLeft, outRight, inputLeft?, inputRight?): number`
- `nextBlockInterleavedInto(out, inputLeft?, inputRight?): number`
- `nextBlock(inputLeft?, inputRight?): { left: Float32Array; right: Float32Array }`
- `nextBlockInterleaved(inputLeft?, inputRight?): Float32Array`

### Offline Rendering & WAV Encoding
- `renderFrames(numFrames: number): Float32Array` — Interleaved stereo PCM (`numFrames * 2` floats).
- `renderPlanar(numFrames: number): { left: Float32Array; right: Float32Array }`
- `renderSeconds(seconds: number): Float32Array` — Interleaved stereo PCM.
- `renderWav(seconds: number, format?: WavFormat): Buffer` — Encodes stereo RIFF WAVE (`WavFormat.Pcm16` default or `WavFormat.Float32`).
- `encodeWav(interleaved, sampleRate, channels?, format?): Buffer` — Standalone WAV encoder for buffers captured via `nextBlock*`.

### Getters & Constants
- `GLICOL_BLOCK_SIZE` (`128`)
- `blockSize`, `sampleRate`, `bpm`, `seed`, `trackAmp`, `isLiveCoding`, `clockFrames`, `currentTime`, `sampleNames`

### Notes
- `renderFrames`, `renderPlanar`, `renderSeconds`, and `renderWav` process in 128-frame blocks, advancing `clockFrames` by `ceil(frames / 128) * 128` and truncating trailing samples beyond `frames`.
- Sample buffers are owned per `Engine` instance and freed automatically on `reset()` or garbage collection.
