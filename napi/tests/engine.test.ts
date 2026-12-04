import { describe, expect, test } from "bun:test";
import {
  Engine,
  GLICOL_BLOCK_SIZE,
  WavFormat,
  encodeWav,
} from "../index.js";

function rms(samples: Float32Array): number {
  let sum = 0;
  for (let i = 0; i < samples.length; i++) {
    sum += samples[i]! * samples[i]!;
  }
  return Math.sqrt(sum / samples.length);
}

describe("Engine N-API bindings", () => {
  test("exports block size and respects constructor options", () => {
    expect(GLICOL_BLOCK_SIZE).toBe(128);

    const engine = new Engine({
      sampleRate: 48000,
      bpm: 135,
      seed: 99,
      trackAmp: 0.8,
      isLiveCoding: false,
    });

    expect(engine.blockSize).toBe(128);
    expect(engine.sampleRate).toBe(48000);
    expect(engine.bpm).toBe(135);
    expect(engine.seed).toBe(99);
    expect(engine.trackAmp).toBeCloseTo(0.8);
    expect(engine.isLiveCoding).toBe(false);
    expect(engine.clockFrames).toBe(0);
    expect(engine.currentTime).toBe(0);
    expect(engine.sampleNames).toEqual([]);

    engine.setBPM(110);
    engine.liveCodingMode(true);
    expect(engine.bpm).toBe(110);
    expect(engine.isLiveCoding).toBe(true);
  });

  test("128-sample block-by-block APIs match offline batch rendering bit-for-bit", () => {
    const code = "o: sin 440 >> mul 0.5";
    const numBlocks = 16;
    const totalFrames = numBlocks * GLICOL_BLOCK_SIZE;

    const engBatch = new Engine({ sampleRate: 44100 });
    engBatch.run(code);
    const batchPlanar = engBatch.renderPlanar(totalFrames);

    const engInto = new Engine({ sampleRate: 44100 });
    engInto.run(code);
    const outL = new Float32Array(128);
    const outR = new Float32Array(128);

    for (let b = 0; b < numBlocks; b++) {
      expect(engInto.nextBlockInto(outL, outR)).toBe(128);
      const base = b * 128;
      for (let i = 0; i < 128; i++) {
        expect(outL[i]).toBe(batchPlanar.left[base + i]);
        expect(outR[i]).toBe(batchPlanar.right[base + i]);
      }
    }
    expect(engInto.clockFrames).toBe(totalFrames);

    const engInterleaved = new Engine({ sampleRate: 44100 });
    engInterleaved.run(code);
    const batchInterleaved = engInterleaved.renderFrames(totalFrames);

    const engStepInterleaved = new Engine({ sampleRate: 44100 });
    engStepInterleaved.run(code);
    const blockOut = new Float32Array(256);

    for (let b = 0; b < numBlocks; b++) {
      expect(engStepInterleaved.nextBlockInterleavedInto(blockOut)).toBe(128);
      const base = b * 256;
      for (let i = 0; i < 256; i++) {
        expect(blockOut[i]).toBe(batchInterleaved[base + i]);
      }
    }

    expect(rms(batchPlanar.left)).toBeGreaterThan(0.3);
    expect(rms(batchPlanar.left)).toBeLessThan(0.4);
  });

  test("play() accepts string chains and { code } objects, and stop() silences while keeping samples", () => {
    const engine = new Engine({ sampleRate: 44100 });
    engine.addSample("ping", new Float32Array(256).fill(0.5), 1, 44100);
    expect(engine.sampleNames).toEqual(["ping"]);

    engine.play({
      o: "sin 440 >> mul ~amp",
      "~amp": { code: "constsig 0.5" },
    });
    expect(rms(engine.renderFrames(512))).toBeGreaterThan(0.3);

    engine.stop();
    expect(rms(engine.renderFrames(512))).toBe(0);
    expect(engine.sampleNames).toEqual(["ping"]);

    engine.run("o: imp 4 >> sp \\ping");
    expect(rms(engine.renderFrames(512))).toBeGreaterThan(0.1);
  });

  test("allocating nextBlock and nextBlockInterleaved return expected shapes", () => {
    const engine = new Engine({ sampleRate: 44100 });
    engine.run("o: saw 220 >> lpf 1200 1.0 >> mul 0.4");

    const planar = engine.nextBlock();
    expect(planar.left).toBeInstanceOf(Float32Array);
    expect(planar.right).toBeInstanceOf(Float32Array);
    expect(planar.left.length).toBe(128);
    expect(planar.right.length).toBe(128);
    expect(rms(planar.left)).toBeGreaterThan(0.01);

    const interleaved = engine.nextBlockInterleaved();
    expect(interleaved).toBeInstanceOf(Float32Array);
    expect(interleaved.length).toBe(256);
    expect(engine.clockFrames).toBe(256);
  });

  test("processes stereo ~input audio every 128 samples", () => {
    const engine = new Engine({ sampleRate: 44100 });
    engine.run("o: ~input >> mul 0.5");

    const inL = new Float32Array(128).fill(0.8);
    const inR = new Float32Array(128).fill(-0.4);
    const outL = new Float32Array(128);
    const outR = new Float32Array(128);
    engine.nextBlockInto(outL, outR, inL, inR);

    for (let i = 0; i < 128; i++) {
      expect(outL[i]).toBeCloseTo(0.4, 5);
      expect(outR[i]).toBeCloseTo(-0.2, 5);
    }
  });

  test("supports live parameter changes between 128-sample blocks", () => {
    const engine = new Engine({ sampleRate: 44100 });
    engine.run("o: sin 440 >> mul 0.2");

    const rms1 = rms(engine.nextBlock().left);
    engine.sendMsg("o,1,0,0.8");
    engine.nextBlock();
    const rms2 = rms(engine.nextBlock().left);

    expect(rms2).toBeGreaterThan(rms1 * 2.5);
  });

  test("renders non-multiples of 128 frames accurately", () => {
    const engine = new Engine({ sampleRate: 44100 });
    engine.run("o: sin 440 >> mul 0.5");

    const samples = engine.renderFrames(300);
    expect(samples.length).toBe(600);
    expect(rms(samples)).toBeGreaterThan(0.3);
  });

  test("encodes valid PCM16 and Float32 WAV buffers", () => {
    const engine = new Engine({ sampleRate: 44100 });
    engine.run(
      "o: seq 60 64 67 72 >> sawsynth 0.01 0.2 >> lpf 1800 1.0 >> mul 0.5",
    );

    const wav16 = engine.renderWav(0.5, WavFormat.Pcm16);
    expect(wav16.subarray(0, 4).toString("ascii")).toBe("RIFF");
    expect(wav16.subarray(8, 12).toString("ascii")).toBe("WAVE");
    expect(wav16.readUInt16LE(20)).toBe(1);
    expect(wav16.readUInt16LE(22)).toBe(2);
    expect(wav16.readUInt32LE(24)).toBe(44100);
    expect(wav16.readUInt16LE(34)).toBe(16);
    expect(wav16.length).toBe(44 + 22050 * 2 * 2);

    const wav32 = engine.renderWav(0.25, WavFormat.Float32);
    expect(wav32.readUInt16LE(20)).toBe(3);
    expect(wav32.readUInt16LE(34)).toBe(32);
    expect(wav32.length).toBe(44 + 11025 * 2 * 4);

    const pcm = new Float32Array(256);
    engine.nextBlockInterleavedInto(pcm);
    const manualWav = encodeWav(pcm, 44100, 2, WavFormat.Pcm16);
    expect(manualWav.length).toBe(44 + 128 * 2 * 2);
  });

  test("loads mono & stereo custom samples and cleans up on reset", () => {
    const engine = new Engine({ sampleRate: 44100 });

    const mono = new Float32Array(512);
    for (let i = 0; i < mono.length; i++) {
      mono[i] = Math.sin((2 * Math.PI * 880 * i) / 44100) * 0.8;
    }
    engine.addSample("ping", mono, 1, 44100);

    const stereoL = new Float32Array(512).fill(0.5);
    const stereoR = new Float32Array(512).fill(-0.5);
    engine.addSampleStereo("wide", stereoL, stereoR, 44100);
    expect(engine.sampleNames).toEqual(["ping", "wide"]);

    engine.run("o: imp 4 >> sp \\ping");
    expect(rms(engine.renderFrames(2048))).toBeGreaterThan(0.05);

    const stereoEng = new Engine({ sampleRate: 44100 });
    stereoEng.addSampleStereo("wide", stereoL, stereoR, 44100);
    stereoEng.run("o: imp 4 >> sp \\wide");
    const stereoOut = stereoEng.renderPlanar(512);
    expect(stereoOut.left[0]).toBeCloseTo(0.5, 4);
    expect(stereoOut.right[0]).toBeCloseTo(-0.5, 4);

    engine.reset();
    expect(engine.clockFrames).toBe(0);
    expect(engine.sampleNames).toEqual([]);
    expect(() => engine.run("o: imp 4 >> sp \\ping")).toThrow(/sample not found/i);

    engine.run("o: ~input >> mul 1.0");
    const inBuf = new Float32Array(128).fill(0.25);
    expect(engine.nextBlock(inBuf, inBuf).left[0]).toBeCloseTo(0.25, 5);
  });

  test("supports Rhai meta node offline", () => {
    const engine = new Engine({ sampleRate: 44100 });
    engine.run(`
      o: meta \`
        output.pad(128, 0.0);
        for i in 0..128 {
          output[i] = sin(2.0 * PI() * phase) * 0.5;
          phase += 440.0 / sr;
        };
        while phase > 1.0 { phase -= 1.0 };
        output
      \`
    `);

    expect(rms(engine.renderFrames(1024))).toBeGreaterThan(0.3);
  });

  test("runs multiple independent engine instances concurrently without cross-talk", () => {
    const engA = new Engine({ sampleRate: 44100 });
    const engB = new Engine({ sampleRate: 48000 });

    engA.run("o: constsig 0.25");
    engB.run("o: constsig -0.75");

    expect(engA.nextBlock().left[0]).toBeCloseTo(0.25, 5);
    expect(engB.nextBlock().left[0]).toBeCloseTo(-0.75, 5);
  });

  test("throws clean JS errors on invalid code or invalid buffers", () => {
    const engine = new Engine();

    expect(() => engine.run("o: @@@ invalid")).toThrow(/parse error/i);
    expect(() => engine.run("o: sin 440 >> mul ~missing")).toThrow(
      /reference not found/i,
    );

    const tooSmall = new Float32Array(64);
    expect(() => engine.nextBlockInto(tooSmall, new Float32Array(128))).toThrow(
      /at least 128/i,
    );
    expect(() => engine.nextBlockInterleavedInto(tooSmall)).toThrow(
      /at least 256/i,
    );
  });

  test("sendMsg rejects malformed, out-of-bounds, and non-finite messages without panicking", () => {
    const engine = new Engine({ sampleRate: 44100 });
    engine.run("o: sin 440 >> mul 0.5");

    expect(() => engine.sendMsg("o,99,0,440")).toThrow(/out of bounds/i);
    expect(() => engine.sendMsg("o,-1,0,440")).toThrow(/invalid node index/i);
    expect(() => engine.sendMsg("o,0,0,NaN")).toThrow(/non-finite/i);
    expect(() => engine.sendMsg("o,0,0,Infinity")).toThrow(/non-finite/i);
    expect(() => engine.sendMsg("bad_message")).toThrow(/invalid message syntax/i);

    const block = engine.nextBlock();
    expect(Number.isFinite(block.left[0]!)).toBe(true);
    expect(rms(block.left)).toBeGreaterThan(0.3);
  });

  test("omitted ~input channels zero out instead of bleeding stale audio", () => {
    const engine = new Engine({ sampleRate: 44100 });
    engine.run("o: ~input >> mul 1.0");

    const inL = new Float32Array(128).fill(0.6);
    const inR = new Float32Array(128).fill(-0.6);
    const first = engine.nextBlock(inL, inR);
    expect(first.left[0]).toBeCloseTo(0.6, 5);
    expect(first.right[0]).toBeCloseTo(-0.6, 5);

    const leftOnly = engine.nextBlock(inL);
    expect(leftOnly.left[0]).toBeCloseTo(0.6, 5);
    expect(leftOnly.right[0]).toBe(0);

    const silent = engine.nextBlock();
    expect(silent.left[0]).toBe(0);
    expect(silent.right[0]).toBe(0);
  });

  test("validates numeric boundaries, sample layouts, WAV headers, and atomic reset", () => {
    const engine = new Engine({ sampleRate: 44100 });

    expect(() => engine.setBPM(0)).toThrow(/bpm/i);
    expect(() => engine.setBPM(-10)).toThrow(/bpm/i);
    expect(() => engine.setBPM(Number.NaN)).toThrow(/bpm/i);
    expect(() => engine.setBPM(1e300)).toThrow(/bpm/i);
    expect(() => engine.setBPM(1e-40)).toThrow(/bpm/i);
    expect(() => engine.setSampleRate(0)).toThrow(/sampleRate/i);
    expect(() => engine.setTrackAmp(Number.NaN)).toThrow(/trackAmp/i);
    expect(() => engine.renderSeconds(-1)).toThrow(/seconds/i);
    expect(() => engine.renderSeconds(Number.NaN)).toThrow(/seconds/i);
    expect(() => engine.renderSeconds(1e20)).toThrow(/maximum frame count/i);

    expect(() => engine.addSample("", new Float32Array(4), 1, 44100)).toThrow(/empty/i);
    expect(() => engine.addSample("\\", new Float32Array(4), 1, 44100)).toThrow(/empty/i);
    expect(() => engine.addSample("x", new Float32Array(0), 1, 44100)).toThrow(/empty/i);
    expect(() => engine.addSample("x", new Float32Array(4), 3, 44100)).toThrow(/channels/i);
    expect(() => engine.addSample("x", new Float32Array(3), 2, 44100)).toThrow(/divisible/i);
    expect(() => engine.addSample("x", new Float32Array(2), 2, 44100)).toThrow(/at least 2/i);
    expect(() =>
      engine.addSampleStereo("x", new Float32Array(4), new Float32Array(8), 44100),
    ).toThrow(/match/i);

    // Planar stereo via addSample(..., 2)
    const planarStereo = new Float32Array([0.5, 0.5, 0.5, 0.5, -0.5, -0.5, -0.5, -0.5]);
    engine.addSample("planar", planarStereo, 2, 44100);
    engine.run("o: imp 4 >> sp \\planar");
    const stereoOut = engine.renderPlanar(128);
    expect(stereoOut.left[0]).toBeCloseTo(0.5, 4);
    expect(stereoOut.right[0]).toBeCloseTo(-0.5, 4);

    // WAV overflow & validation
    expect(() => encodeWav(new Float32Array(4), 44100, 0)).toThrow(/channels/i);
    expect(() => encodeWav(new Float32Array(4), 0, 2)).toThrow(/sampleRate/i);
    expect(() => encodeWav(new Float32Array(3), 44100, 2)).toThrow(/multiple/i);
    expect(() => encodeWav(new Float32Array(40000), 44100, 40000, WavFormat.Pcm16)).toThrow(
      /overflow/i,
    );

    // Failed reset must leave engine state untouched
    const framesBefore = engine.clockFrames;
    expect(() => engine.reset({ bpm: -1 })).toThrow(/bpm/i);
    expect(engine.clockFrames).toBe(framesBefore);
    expect(engine.sampleNames).toEqual(["planar"]);
  });

  test("stress: sustained 128-sample real-time parameter morphing across stereo graph", () => {
    const engine = new Engine({ sampleRate: 44100, bpm: 96, seed: 7 });
    engine.run(`
      ~f0:  constsig 146.83 >> onepole 0.0002
      ~f1:  constsig 220.00 >> onepole 0.0002
      ~g0:  constsig 0.15   >> onepole 0.0004
      ~pan: constsig -0.5   >> onepole 0.0004

      ~v0: saw ~f0 >> lpf 800 1.0 >> mul ~g0 >> pan ~pan
      ~v1: sin ~f1 >> mul 0.12 >> pan 0.5
      ~d1: ~v1 >> delayms 250.0 >> mul 0.4
      o: mix ~v0 ~v1 ~d1 >> plate 0.5 >> mul 0.6
    `);

    const blocks = 1500;
    const blockBuf = new Float32Array(GLICOL_BLOCK_SIZE * 2);
    const captured = new Float32Array(blocks * GLICOL_BLOCK_SIZE * 2);
    let stereoDiffSq = 0;

    for (let b = 0; b < blocks; b++) {
      const progress = b / blocks;
      const freq0 = 146.83 + 73.42 * progress;
      const freq1 = 220.0 + 110.0 * Math.sin(progress * Math.PI * 2);
      const cutoff = 400 + 1600 * progress;
      const pan = -0.7 + 1.4 * progress;
      const reverb = 0.3 + 0.45 * progress;

      engine.sendMsg(
        `~f0,0,0,${freq0.toFixed(3)};~f1,0,0,${freq1.toFixed(3)};~pan,0,0,${pan.toFixed(4)};~v0,1,0,${cutoff.toFixed(2)};o,1,0,${reverb.toFixed(3)}`,
      );
      engine.nextBlockInterleavedInto(blockBuf);

      for (let i = 0; i < blockBuf.length; i += 2) {
        const l = blockBuf[i]!;
        const r = blockBuf[i + 1]!;
        expect(Number.isFinite(l)).toBe(true);
        expect(Number.isFinite(r)).toBe(true);
        expect(Math.abs(l)).toBeLessThan(4.0);
        expect(Math.abs(r)).toBeLessThan(4.0);
        stereoDiffSq += (l - r) * (l - r);
      }
      captured.set(blockBuf, b * GLICOL_BLOCK_SIZE * 2);
    }

    expect(engine.clockFrames).toBe(blocks * GLICOL_BLOCK_SIZE);
    expect(rms(captured)).toBeGreaterThan(0.02);
    expect(stereoDiffSq).toBeGreaterThan(1.0);

    const wav = encodeWav(captured, 44100, 2, WavFormat.Pcm16);
    expect(wav.length).toBe(44 + captured.length * 2);
  });

  test("stress: repeated sample registration, playback, and reset cycles", () => {
    const engine = new Engine({ sampleRate: 44100 });
    const sample = new Float32Array(256);
    for (let i = 0; i < sample.length; i++) {
      sample[i] = Math.sin((2 * Math.PI * 440 * i) / 44100);
    }

    for (let iter = 0; iter < 50; iter++) {
      engine.addSample("click", sample, 1, 44100);
      engine.run("o: imp 8 >> sp \\click");
      const out = engine.renderFrames(512);
      expect(rms(out)).toBeGreaterThan(0.01);
      engine.reset();
    }

    expect(engine.clockFrames).toBe(0);
  });

  test("stress: multi-second offline batch render", () => {
    const engine = new Engine({ sampleRate: 44100, bpm: 124 });
    engine.run(`
      ~kick: imp 2 >> bd 0.2
      ~lead: speed 2.0 >> seq 60 63 67 70 >> sawsynth 0.01 0.18 >> lpf 1600 1.1 >> mul 0.35
      o: mix ~kick ~lead >> plate 0.3
    `);

    const wav = engine.renderWav(4.0, WavFormat.Pcm16);
    expect(wav.length).toBe(44 + 44100 * 4 * 2 * 2);
    expect(engine.clockFrames).toBeGreaterThanOrEqual(44100 * 4);
  });
});
