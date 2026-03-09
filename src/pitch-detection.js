/**
 * VoxPerfect — Advanced Multi-Algorithm Pitch Detection Engine
 *
 * Uses an ensemble of three algorithms for maximum accuracy:
 * 1. YIN — Autocorrelation-based, excellent for monophonic voice
 * 2. McLeod Pitch Method (MPM) — Normalized autocorrelation with peak picking
 * 3. Harmonic Product Spectrum (HPS) — Frequency domain analysis
 *
 * Final pitch is determined by weighted consensus of all three.
 */

const PitchDetector = (() => {

  // ===== YIN Algorithm =====
  // De Cheveigné & Kawahara (2002) - more robust than simple autocorrelation
  function yin(buffer, sampleRate, threshold = 0.15) {
    const halfLen = Math.floor(buffer.length / 2);
    const yinBuffer = new Float32Array(halfLen);

    // Step 1: Difference function
    for (let tau = 0; tau < halfLen; tau++) {
      let sum = 0;
      for (let i = 0; i < halfLen; i++) {
        const diff = buffer[i] - buffer[i + tau];
        sum += diff * diff;
      }
      yinBuffer[tau] = sum;
    }

    // Step 2: Cumulative mean normalized difference
    yinBuffer[0] = 1;
    let runningSum = 0;
    for (let tau = 1; tau < halfLen; tau++) {
      runningSum += yinBuffer[tau];
      yinBuffer[tau] *= tau / runningSum;
    }

    // Step 3: Absolute threshold
    let tauEstimate = -1;
    for (let tau = 2; tau < halfLen; tau++) {
      if (yinBuffer[tau] < threshold) {
        while (tau + 1 < halfLen && yinBuffer[tau + 1] < yinBuffer[tau]) {
          tau++;
        }
        tauEstimate = tau;
        break;
      }
    }

    if (tauEstimate === -1) return { pitch: -1, confidence: 0 };

    // Step 4: Parabolic interpolation for sub-sample accuracy
    let betterTau = tauEstimate;
    if (tauEstimate > 0 && tauEstimate < halfLen - 1) {
      const s0 = yinBuffer[tauEstimate - 1];
      const s1 = yinBuffer[tauEstimate];
      const s2 = yinBuffer[tauEstimate + 1];
      betterTau = tauEstimate + (s0 - s2) / (2 * (s0 - 2 * s1 + s2));
    }

    const confidence = 1 - yinBuffer[tauEstimate];
    return {
      pitch: sampleRate / betterTau,
      confidence: Math.max(0, Math.min(1, confidence))
    };
  }

  // ===== McLeod Pitch Method (MPM) =====
  // Philip McLeod & Geoff Wyvill — Normalized Square Difference Function
  function mcleod(buffer, sampleRate, cutoff = 0.93) {
    const len = buffer.length;
    const halfLen = Math.floor(len / 2);
    const nsdf = new Float32Array(halfLen);

    // Compute NSDF using incremental formulas
    for (let tau = 0; tau < halfLen; tau++) {
      let acf = 0;  // autocorrelation
      let m = 0;     // energy normalization
      for (let i = 0; i < halfLen; i++) {
        acf += buffer[i] * buffer[i + tau];
        m += buffer[i] * buffer[i] + buffer[i + tau] * buffer[i + tau];
      }
      nsdf[tau] = m > 0 ? 2 * acf / m : 0;
    }

    // Find positive-going zero crossings then peaks
    const maxPositions = [];
    let prevVal = 0;
    let searching = false;
    let maxVal = -Infinity;
    let maxPos = 0;

    for (let i = 1; i < halfLen; i++) {
      if (nsdf[i] > 0 && prevVal <= 0) {
        // Positive zero crossing — start searching for peak
        searching = true;
        maxVal = -Infinity;
      }
      if (searching && nsdf[i] > maxVal) {
        maxVal = nsdf[i];
        maxPos = i;
      }
      if (nsdf[i] < 0 && prevVal >= 0 && searching) {
        // Negative zero crossing — store peak
        maxPositions.push({ tau: maxPos, val: maxVal });
        searching = false;
      }
      prevVal = nsdf[i];
    }

    // If still searching at end, store last peak
    if (searching) {
      maxPositions.push({ tau: maxPos, val: maxVal });
    }

    if (maxPositions.length === 0) return { pitch: -1, confidence: 0 };

    // Find highest NSDF peak
    let highestVal = -Infinity;
    for (const p of maxPositions) {
      if (p.val > highestVal) highestVal = p.val;
    }

    // Select first peak above cutoff * highest
    const threshold = cutoff * highestVal;
    let selectedTau = maxPositions[0].tau;
    let selectedVal = maxPositions[0].val;
    for (const p of maxPositions) {
      if (p.val >= threshold) {
        selectedTau = p.tau;
        selectedVal = p.val;
        break;
      }
    }

    // Parabolic interpolation
    let betterTau = selectedTau;
    if (selectedTau > 0 && selectedTau < halfLen - 1) {
      const a = nsdf[selectedTau - 1];
      const b = nsdf[selectedTau];
      const c = nsdf[selectedTau + 1];
      const denom = 2 * (a - 2 * b + c);
      if (Math.abs(denom) > 1e-10) {
        betterTau = selectedTau - (a - c) / denom;
      }
    }

    return {
      pitch: sampleRate / betterTau,
      confidence: Math.max(0, Math.min(1, selectedVal))
    };
  }

  // ===== Harmonic Product Spectrum (HPS) =====
  // Multiply downsampled spectra to find fundamental
  function hps(fftMagnitudes, sampleRate, fftSize, harmonics = 5) {
    const len = Math.floor(fftMagnitudes.length / harmonics);
    const productSpectrum = new Float32Array(len);

    for (let i = 0; i < len; i++) {
      let product = 1;
      for (let h = 1; h <= harmonics; h++) {
        product *= (fftMagnitudes[i * h] + 1e-10);
      }
      productSpectrum[i] = product;
    }

    // Find peak (skip DC and very low frequencies)
    const minBin = Math.floor(60 * fftSize / sampleRate); // 60 Hz minimum
    const maxBin = Math.floor(2000 * fftSize / sampleRate); // 2000 Hz maximum
    let maxVal = -Infinity;
    let maxBinIdx = minBin;

    for (let i = minBin; i < Math.min(maxBin, len); i++) {
      if (productSpectrum[i] > maxVal) {
        maxVal = productSpectrum[i];
        maxBinIdx = i;
      }
    }

    // Parabolic interpolation on log magnitude
    let betterBin = maxBinIdx;
    if (maxBinIdx > 0 && maxBinIdx < len - 1) {
      const a = Math.log(productSpectrum[maxBinIdx - 1] + 1e-20);
      const b = Math.log(productSpectrum[maxBinIdx] + 1e-20);
      const c = Math.log(productSpectrum[maxBinIdx + 1] + 1e-20);
      const denom = 2 * (a - 2 * b + c);
      if (Math.abs(denom) > 1e-10) {
        betterBin = maxBinIdx - (a - c) / denom;
      }
    }

    const pitch = betterBin * sampleRate / fftSize;
    // Confidence based on how prominent the peak is
    const mean = productSpectrum.reduce((a, b) => a + b, 0) / len;
    const confidence = mean > 0 ? Math.min(1, (maxVal / mean - 1) / 20) : 0;

    return { pitch, confidence };
  }

  // ===== Ensemble Pitch Detection =====
  function detectPitch(buffer, sampleRate, fftMagnitudes, fftSize) {
    const yinResult = yin(buffer, sampleRate);
    const mpmResult = mcleod(buffer, sampleRate);
    const hpsResult = fftMagnitudes ? hps(fftMagnitudes, sampleRate, fftSize) : { pitch: -1, confidence: 0 };

    const candidates = [
      { ...yinResult, weight: 0.45, name: 'YIN' },
      { ...mpmResult, weight: 0.40, name: 'MPM' },
      { ...hpsResult, weight: 0.15, name: 'HPS' }
    ].filter(c => c.pitch > 50 && c.pitch < 2000 && c.confidence > 0.1);

    if (candidates.length === 0) {
      return { pitch: -1, confidence: 0, method: 'none' };
    }

    // Check agreement — if algorithms agree within 3%, use weighted average
    // If disagreement, trust the one with highest confidence
    if (candidates.length >= 2) {
      const sorted = candidates.sort((a, b) => b.confidence * b.weight - a.confidence * a.weight);
      const primary = sorted[0];

      // Find agreeing candidates (within 3% of primary pitch)
      const agreeing = sorted.filter(c =>
        Math.abs(c.pitch - primary.pitch) / primary.pitch < 0.03
      );

      if (agreeing.length >= 2) {
        // Weighted average of agreeing candidates
        let totalWeight = 0;
        let weightedPitch = 0;
        let maxConfidence = 0;
        for (const c of agreeing) {
          const w = c.weight * c.confidence;
          weightedPitch += c.pitch * w;
          totalWeight += w;
          maxConfidence = Math.max(maxConfidence, c.confidence);
        }

        return {
          pitch: weightedPitch / totalWeight,
          confidence: Math.min(1, maxConfidence * 1.1), // Boost confidence for agreement
          method: 'ensemble',
          details: agreeing.map(c => `${c.name}:${c.pitch.toFixed(1)}Hz`)
        };
      }

      // No agreement — trust highest weighted confidence
      return {
        pitch: primary.pitch,
        confidence: primary.confidence * 0.8, // Penalize for disagreement
        method: primary.name,
        details: candidates.map(c => `${c.name}:${c.pitch.toFixed(1)}Hz`)
      };
    }

    // Single candidate
    return {
      pitch: candidates[0].pitch,
      confidence: candidates[0].confidence * 0.7,
      method: candidates[0].name,
      details: [candidates[0].name + ':' + candidates[0].pitch.toFixed(1) + 'Hz']
    };
  }

  // ===== Note & Frequency Utilities =====
  const NOTE_NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
  const FLAT_NAMES = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];

  function freqToNote(freq, refA4 = 440) {
    if (freq <= 0) return null;
    const semitones = 12 * Math.log2(freq / refA4);
    const midiNote = Math.round(semitones) + 69;
    const cents = (semitones - Math.round(semitones)) * 100;
    const noteIndex = ((midiNote % 12) + 12) % 12;
    const octave = Math.floor(midiNote / 12) - 1;
    const exactFreq = refA4 * Math.pow(2, (midiNote - 69) / 12);

    return {
      note: NOTE_NAMES[noteIndex],
      flatName: FLAT_NAMES[noteIndex],
      octave,
      midi: midiNote,
      cents: Math.round(cents * 10) / 10,
      exactFreq,
      freq
    };
  }

  function noteToFreq(note, octave, refA4 = 440) {
    const noteIndex = NOTE_NAMES.indexOf(note);
    if (noteIndex === -1) return -1;
    const midi = (octave + 1) * 12 + noteIndex;
    return refA4 * Math.pow(2, (midi - 69) / 12);
  }

  // Generate all note frequencies in a range
  function generateNoteRange(lowMidi = 36, highMidi = 84, refA4 = 440) {
    const notes = [];
    for (let midi = lowMidi; midi <= highMidi; midi++) {
      const noteIndex = ((midi % 12) + 12) % 12;
      const octave = Math.floor(midi / 12) - 1;
      notes.push({
        note: NOTE_NAMES[noteIndex],
        octave,
        midi,
        freq: refA4 * Math.pow(2, (midi - 69) / 12),
        label: NOTE_NAMES[noteIndex] + octave
      });
    }
    return notes;
  }

  return {
    detectPitch,
    yin,
    mcleod,
    hps,
    freqToNote,
    noteToFreq,
    generateNoteRange,
    NOTE_NAMES,
    FLAT_NAMES
  };

})();
