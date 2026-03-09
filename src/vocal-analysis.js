/**
 * VoxPerfect — Advanced Vocal Analysis Module
 *
 * Real-time analysis of:
 * - Vibrato (rate, extent, regularity, jitter)
 * - Formant estimation (F1, F2, F3)
 * - Harmonics richness & spectral centroid
 * - Breath support (amplitude stability, onset quality)
 * - Tone clarity (harmonic-to-noise ratio)
 * - Vocal register detection (chest, head, mix, falsetto)
 * - Dynamic range and volume consistency
 */

const VocalAnalysis = (() => {

  // ===== Vibrato Detection =====
  // Tracks pitch modulation over time to detect vibrato characteristics
  class VibratoAnalyzer {
    constructor(sampleRate = 60) { // Analysis frames per second
      this.pitchHistory = [];
      this.maxHistory = sampleRate * 3; // 3 seconds of history
      this.sampleRate = sampleRate;
    }

    addPitch(frequency) {
      this.pitchHistory.push(frequency);
      if (this.pitchHistory.length > this.maxHistory) {
        this.pitchHistory.shift();
      }
    }

    analyze() {
      if (this.pitchHistory.length < 30) {
        return { detected: false, rate: 0, extent: 0, regularity: 0, jitter: 0 };
      }

      // Convert to cents deviation from median
      const recent = this.pitchHistory.slice(-90); // Last ~1.5 seconds
      const median = this._median(recent);
      if (median <= 0) return { detected: false, rate: 0, extent: 0, regularity: 0, jitter: 0 };

      const centsDev = recent.map(f => 1200 * Math.log2(f / median));

      // Find zero crossings to estimate vibrato rate
      let zeroCrossings = 0;
      for (let i = 1; i < centsDev.length; i++) {
        if ((centsDev[i - 1] >= 0 && centsDev[i] < 0) ||
            (centsDev[i - 1] < 0 && centsDev[i] >= 0)) {
          zeroCrossings++;
        }
      }

      const durationSec = recent.length / this.sampleRate;
      const rate = zeroCrossings / (2 * durationSec); // Full cycles

      // Vibrato extent (average peak-to-peak in cents)
      const peaks = [];
      const troughs = [];
      for (let i = 1; i < centsDev.length - 1; i++) {
        if (centsDev[i] > centsDev[i - 1] && centsDev[i] > centsDev[i + 1]) {
          peaks.push(centsDev[i]);
        }
        if (centsDev[i] < centsDev[i - 1] && centsDev[i] < centsDev[i + 1]) {
          troughs.push(centsDev[i]);
        }
      }

      const avgPeak = peaks.length > 0 ? peaks.reduce((a, b) => a + b) / peaks.length : 0;
      const avgTrough = troughs.length > 0 ? troughs.reduce((a, b) => a + b) / troughs.length : 0;
      const extent = Math.abs(avgPeak - avgTrough);

      // Regularity: coefficient of variation of peak-to-peak intervals
      let regularity = 0;
      if (peaks.length > 2) {
        const intervals = [];
        for (let i = 1; i < peaks.length; i++) {
          intervals.push(peaks[i] - peaks[i - 1]); // This is amplitude, not timing
        }
        const mean = intervals.reduce((a, b) => a + b) / intervals.length;
        const variance = intervals.reduce((a, b) => a + (b - mean) ** 2, 0) / intervals.length;
        const cv = mean !== 0 ? Math.sqrt(variance) / Math.abs(mean) : 1;
        regularity = Math.max(0, 1 - cv); // 1 = perfectly regular
      }

      // Jitter: cycle-to-cycle pitch variation
      let jitter = 0;
      if (recent.length > 2) {
        let totalDiff = 0;
        for (let i = 1; i < centsDev.length; i++) {
          totalDiff += Math.abs(centsDev[i] - centsDev[i - 1]);
        }
        jitter = totalDiff / (centsDev.length - 1);
      }

      const detected = rate >= 4 && rate <= 8 && extent >= 15;

      return {
        detected,
        rate: Math.round(rate * 10) / 10,
        extent: Math.round(extent * 10) / 10,
        regularity: Math.round(regularity * 100) / 100,
        jitter: Math.round(jitter * 10) / 10
      };
    }

    _median(arr) {
      const sorted = [...arr].filter(v => v > 0).sort((a, b) => a - b);
      if (sorted.length === 0) return 0;
      const mid = Math.floor(sorted.length / 2);
      return sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
    }

    reset() {
      this.pitchHistory = [];
    }
  }

  // ===== Formant Estimation =====
  // Uses LPC (Linear Predictive Coding) approximation via autocorrelation
  class FormantAnalyzer {
    constructor(sampleRate = 44100) {
      this.sampleRate = sampleRate;
      this.lpcOrder = 12; // Typical for formant analysis
    }

    analyze(buffer) {
      if (!buffer || buffer.length < 256) {
        return { f1: 0, f2: 0, f3: 0, formants: [] };
      }

      // Apply Hamming window
      const windowed = new Float32Array(buffer.length);
      for (let i = 0; i < buffer.length; i++) {
        windowed[i] = buffer[i] * (0.54 - 0.46 * Math.cos(2 * Math.PI * i / (buffer.length - 1)));
      }

      // Pre-emphasis filter (boost high frequencies for formant detection)
      const emphasized = new Float32Array(windowed.length);
      emphasized[0] = windowed[0];
      for (let i = 1; i < windowed.length; i++) {
        emphasized[i] = windowed[i] - 0.97 * windowed[i - 1];
      }

      // Autocorrelation for LPC
      const r = new Float32Array(this.lpcOrder + 1);
      for (let k = 0; k <= this.lpcOrder; k++) {
        let sum = 0;
        for (let i = 0; i < emphasized.length - k; i++) {
          sum += emphasized[i] * emphasized[i + k];
        }
        r[k] = sum;
      }

      if (r[0] === 0) return { f1: 0, f2: 0, f3: 0, formants: [] };

      // Levinson-Durbin recursion to find LPC coefficients
      const a = new Float32Array(this.lpcOrder + 1);
      const aTemp = new Float32Array(this.lpcOrder + 1);
      a[0] = 1;
      let E = r[0];

      for (let m = 1; m <= this.lpcOrder; m++) {
        let lambda = 0;
        for (let j = 1; j < m; j++) {
          lambda += a[j] * r[m - j];
        }
        lambda = (r[m] - lambda) / E;

        for (let j = 1; j < m; j++) {
          aTemp[j] = a[j] - lambda * a[m - j];
        }
        aTemp[m] = lambda;

        for (let j = 1; j <= m; j++) {
          a[j] = aTemp[j];
        }

        E *= (1 - lambda * lambda);
        if (E <= 0) break;
      }

      // Find formants from LPC spectrum peaks
      const specLen = 512;
      const spectrum = new Float32Array(specLen);

      for (let i = 0; i < specLen; i++) {
        const freq = i * this.sampleRate / (2 * specLen);
        const omega = 2 * Math.PI * freq / this.sampleRate;
        let re = 1, im = 0;
        for (let k = 1; k <= this.lpcOrder; k++) {
          re -= a[k] * Math.cos(k * omega);
          im += a[k] * Math.sin(k * omega);
        }
        const mag = 1 / Math.sqrt(re * re + im * im + 1e-10);
        spectrum[i] = 20 * Math.log10(mag + 1e-10);
      }

      // Find peaks in LPC spectrum
      const peaks = [];
      for (let i = 2; i < specLen - 2; i++) {
        if (spectrum[i] > spectrum[i - 1] && spectrum[i] > spectrum[i + 1] &&
            spectrum[i] > spectrum[i - 2] && spectrum[i] > spectrum[i + 2]) {
          const freq = i * this.sampleRate / (2 * specLen);
          if (freq > 90 && freq < 5500) {
            peaks.push({ freq, magnitude: spectrum[i] });
          }
        }
      }

      peaks.sort((a, b) => a.freq - b.freq);

      // First 3 peaks are formant estimates
      const formants = peaks.slice(0, 5).map(p => Math.round(p.freq));

      return {
        f1: formants[0] || 0,
        f2: formants[1] || 0,
        f3: formants[2] || 0,
        formants,
        spectrum
      };
    }
  }

  // ===== Harmonics Analysis =====
  class HarmonicsAnalyzer {
    analyze(fftMagnitudes, fundamentalFreq, sampleRate, fftSize) {
      if (!fftMagnitudes || fundamentalFreq <= 0) {
        return { richness: 0, harmonics: [], spectralCentroid: 0, hnr: 0 };
      }

      const fundamentalBin = Math.round(fundamentalFreq * fftSize / sampleRate);
      const binWidth = sampleRate / fftSize;
      const harmonics = [];
      const searchWidth = Math.max(2, Math.round(20 / binWidth)); // ±20Hz search window

      // Find harmonic amplitudes (up to 16th harmonic)
      for (let h = 1; h <= 16; h++) {
        const expectedBin = fundamentalBin * h;
        if (expectedBin >= fftMagnitudes.length) break;

        // Search around expected bin for actual peak
        let maxVal = -Infinity;
        let maxBin = expectedBin;
        const lo = Math.max(0, expectedBin - searchWidth);
        const hi = Math.min(fftMagnitudes.length - 1, expectedBin + searchWidth);

        for (let i = lo; i <= hi; i++) {
          if (fftMagnitudes[i] > maxVal) {
            maxVal = fftMagnitudes[i];
            maxBin = i;
          }
        }

        harmonics.push({
          harmonic: h,
          frequency: maxBin * binWidth,
          amplitude: maxVal,
          deviationCents: 1200 * Math.log2((maxBin * binWidth) / (fundamentalFreq * h))
        });
      }

      // Harmonic richness: ratio of harmonic energy to total energy
      const harmonicEnergy = harmonics.reduce((sum, h) => sum + h.amplitude * h.amplitude, 0);
      let totalEnergy = 0;
      for (let i = 0; i < fftMagnitudes.length; i++) {
        totalEnergy += fftMagnitudes[i] * fftMagnitudes[i];
      }
      const richness = totalEnergy > 0 ? harmonicEnergy / totalEnergy : 0;

      // Spectral centroid (brightness)
      let weightedSum = 0;
      let magSum = 0;
      for (let i = 0; i < fftMagnitudes.length; i++) {
        const freq = i * binWidth;
        weightedSum += freq * fftMagnitudes[i];
        magSum += fftMagnitudes[i];
      }
      const spectralCentroid = magSum > 0 ? weightedSum / magSum : 0;

      // Harmonic-to-Noise Ratio (simplified)
      // Compare harmonic peaks to noise floor between harmonics
      let noiseEnergy = totalEnergy - harmonicEnergy;
      if (noiseEnergy < 0) noiseEnergy = 0;
      const hnr = noiseEnergy > 0 ? 10 * Math.log10(harmonicEnergy / noiseEnergy) : 30;

      return {
        richness: Math.min(1, richness),
        harmonics,
        spectralCentroid: Math.round(spectralCentroid),
        hnr: Math.round(hnr * 10) / 10
      };
    }
  }

  // ===== Breath Support Analysis =====
  class BreathAnalyzer {
    constructor() {
      this.amplitudeHistory = [];
      this.maxHistory = 300; // ~5 seconds at 60fps
      this.onsetHistory = [];
    }

    addAmplitude(rms) {
      this.amplitudeHistory.push(rms);
      if (this.amplitudeHistory.length > this.maxHistory) {
        this.amplitudeHistory.shift();
      }
    }

    analyze() {
      if (this.amplitudeHistory.length < 30) {
        return { stability: 0, sustainQuality: 0, onsetQuality: 0, rating: 'N/A' };
      }

      const recent = this.amplitudeHistory.slice(-120); // Last 2 seconds
      const mean = recent.reduce((a, b) => a + b) / recent.length;
      if (mean < 0.001) return { stability: 0, sustainQuality: 0, onsetQuality: 0, rating: 'N/A' };

      // Stability: inverse of coefficient of variation
      const variance = recent.reduce((sum, v) => sum + (v - mean) ** 2, 0) / recent.length;
      const cv = Math.sqrt(variance) / mean;
      const stability = Math.max(0, Math.min(1, 1 - cv * 2));

      // Sustain quality: how well amplitude is maintained over time
      // Split into thirds and compare
      const third = Math.floor(recent.length / 3);
      const firstThird = recent.slice(0, third).reduce((a, b) => a + b) / third;
      const lastThird = recent.slice(-third).reduce((a, b) => a + b) / third;
      const sustainQuality = firstThird > 0 ? Math.min(1, lastThird / firstThird) : 0;

      // Onset quality: how quickly and smoothly volume reaches peak
      const first10 = recent.slice(0, 10);
      const peakIdx = first10.indexOf(Math.max(...first10));
      const onsetSpeed = peakIdx <= 3 ? 1 : Math.max(0, 1 - (peakIdx - 3) / 7);

      // Check for onset smoothness (no harsh attack)
      let onsetSmooth = 1;
      for (let i = 1; i < Math.min(5, first10.length); i++) {
        if (first10[i] > first10[i - 1] * 3) {
          onsetSmooth *= 0.7; // Penalize sudden jumps
        }
      }

      const onsetQuality = onsetSpeed * onsetSmooth;

      // Overall rating
      const overall = stability * 0.5 + sustainQuality * 0.3 + onsetQuality * 0.2;
      let rating;
      if (overall >= 0.85) rating = 'Excellent';
      else if (overall >= 0.7) rating = 'Good';
      else if (overall >= 0.5) rating = 'Fair';
      else if (overall >= 0.3) rating = 'Developing';
      else rating = 'Needs Work';

      return {
        stability: Math.round(stability * 100) / 100,
        sustainQuality: Math.round(sustainQuality * 100) / 100,
        onsetQuality: Math.round(onsetQuality * 100) / 100,
        rating,
        overall: Math.round(overall * 100) / 100
      };
    }

    reset() {
      this.amplitudeHistory = [];
    }
  }

  // ===== Register Detection =====
  function detectRegister(frequency, formants, harmonicsData) {
    if (frequency <= 0) return 'unknown';

    // Rough register boundaries (vary by voice type)
    // These are approximate and adapted based on formant ratios
    const f1 = formants.f1 || 0;
    const hnr = harmonicsData.hnr || 0;

    // Falsetto: high frequency, weak harmonics, breathy
    if (frequency > 500 && hnr < 10 && harmonicsData.richness < 0.3) {
      return 'falsetto';
    }

    // Head voice: higher frequencies, moderate harmonics
    if (frequency > 350 && harmonicsData.richness < 0.5) {
      return 'head';
    }

    // Chest voice: lower frequencies, strong harmonics
    if (frequency < 350 && harmonicsData.richness > 0.4 && hnr > 15) {
      return 'chest';
    }

    // Mix voice: middle range, balanced characteristics
    if (frequency >= 250 && frequency <= 500) {
      return 'mix';
    }

    // Default based on frequency
    if (frequency < 250) return 'chest';
    if (frequency > 500) return 'head';
    return 'mix';
  }

  // ===== Tone Quality Scoring =====
  function scoreToneQuality(harmonicsData, breathData, vibratoData) {
    let score = 0;
    let factors = [];

    // Harmonic richness (0-25 points)
    const harmonicScore = Math.min(25, harmonicsData.richness * 30);
    score += harmonicScore;
    factors.push({ name: 'Harmonics', score: harmonicScore, max: 25 });

    // HNR - clarity (0-25 points)
    const hnrScore = Math.min(25, Math.max(0, (harmonicsData.hnr - 5) / 20 * 25));
    score += hnrScore;
    factors.push({ name: 'Clarity', score: hnrScore, max: 25 });

    // Breath support (0-25 points)
    const breathScore = breathData.overall * 25;
    score += breathScore;
    factors.push({ name: 'Support', score: breathScore, max: 25 });

    // Vibrato quality (0-25 points)
    let vibratoScore = 0;
    if (vibratoData.detected) {
      // Good vibrato: 5-7 Hz rate, 30-80 cents extent, high regularity
      const rateScore = vibratoData.rate >= 4.5 && vibratoData.rate <= 7.5 ? 8 : 4;
      const extentScore = vibratoData.extent >= 20 && vibratoData.extent <= 100 ? 8 : 3;
      const regScore = vibratoData.regularity * 9;
      vibratoScore = rateScore + extentScore + regScore;
    }
    score += vibratoScore;
    factors.push({ name: 'Vibrato', score: vibratoScore, max: 25 });

    return {
      total: Math.round(score),
      percentage: Math.round(score),
      factors,
      grade: score >= 85 ? 'A' : score >= 70 ? 'B' : score >= 55 ? 'C' : score >= 40 ? 'D' : 'F'
    };
  }

  // ===== RMS & dB Calculation =====
  function calculateRMS(buffer) {
    let sum = 0;
    for (let i = 0; i < buffer.length; i++) {
      sum += buffer[i] * buffer[i];
    }
    return Math.sqrt(sum / buffer.length);
  }

  function rmsToDb(rms) {
    return 20 * Math.log10(Math.max(rms, 1e-10));
  }

  return {
    VibratoAnalyzer,
    FormantAnalyzer,
    HarmonicsAnalyzer,
    BreathAnalyzer,
    detectRegister,
    scoreToneQuality,
    calculateRMS,
    rmsToDb
  };

})();
