/**
 * VoxPerfect — Advanced Visualization Engine
 *
 * High-performance canvas-based visualizations:
 * - Waveform (oscilloscope)
 * - Scrolling spectrogram with formant overlay
 * - Pitch history timeline
 * - Harmonics bar chart
 * - Formant vowel space plot
 * - Progress charts
 * - Exercise staff notation
 */

const Visualizations = (() => {

  const COLORS = {
    bg: '#0a0a0f',
    grid: '#1a1a2e',
    gridLine: '#2a2a4a',
    text: '#8888aa',
    accent: '#6c5ce7',
    waveform: '#6c5ce7',
    waveformGlow: 'rgba(108, 92, 231, 0.3)',
    pitchLine: '#00e676',
    targetLine: '#ff9800',
    sharp: '#ff6b6b',
    flat: '#4ecdc4',
    perfect: '#00e676',
    harmonicBar: '#6c5ce7',
    formantDot: '#ff6b6b',
    specHot: [
      [0, 0, 0],       // Black
      [20, 10, 60],     // Dark purple
      [60, 20, 120],    // Purple
      [108, 92, 231],   // Accent
      [100, 200, 255],  // Light blue
      [0, 230, 118],    // Green
      [255, 235, 59],   // Yellow
      [255, 152, 0],    // Orange
      [255, 82, 82],    // Red
      [255, 255, 255]   // White
    ]
  };

  // Generate spectrogram color from magnitude
  function spectrogramColor(value, min = -100, max = -20) {
    const normalized = Math.max(0, Math.min(1, (value - min) / (max - min)));
    const colorIdx = normalized * (COLORS.specHot.length - 1);
    const lo = Math.floor(colorIdx);
    const hi = Math.min(lo + 1, COLORS.specHot.length - 1);
    const t = colorIdx - lo;
    const r = Math.round(COLORS.specHot[lo][0] * (1 - t) + COLORS.specHot[hi][0] * t);
    const g = Math.round(COLORS.specHot[lo][1] * (1 - t) + COLORS.specHot[hi][1] * t);
    const b = Math.round(COLORS.specHot[lo][2] * (1 - t) + COLORS.specHot[hi][2] * t);
    return `rgb(${r},${g},${b})`;
  }

  // ===== Waveform Visualization =====
  function drawWaveform(ctx, buffer, width, height) {
    ctx.fillStyle = COLORS.bg;
    ctx.fillRect(0, 0, width, height);

    if (!buffer || buffer.length === 0) return;

    // Grid lines
    ctx.strokeStyle = COLORS.gridLine;
    ctx.lineWidth = 0.5;
    for (let y = 0; y < height; y += height / 4) {
      ctx.beginPath();
      ctx.moveTo(0, y);
      ctx.lineTo(width, y);
      ctx.stroke();
    }

    // Waveform glow
    ctx.strokeStyle = COLORS.waveformGlow;
    ctx.lineWidth = 6;
    ctx.beginPath();
    const step = width / buffer.length;
    for (let i = 0; i < buffer.length; i++) {
      const x = i * step;
      const y = (1 - buffer[i]) * height / 2;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    // Waveform line
    ctx.strokeStyle = COLORS.waveform;
    ctx.lineWidth = 2;
    ctx.beginPath();
    for (let i = 0; i < buffer.length; i++) {
      const x = i * step;
      const y = (1 - buffer[i]) * height / 2;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    // Center line
    ctx.strokeStyle = COLORS.gridLine;
    ctx.lineWidth = 1;
    ctx.setLineDash([4, 4]);
    ctx.beginPath();
    ctx.moveTo(0, height / 2);
    ctx.lineTo(width, height / 2);
    ctx.stroke();
    ctx.setLineDash([]);
  }

  // ===== Spectrogram Visualization =====
  class SpectrogramRenderer {
    constructor(width, height) {
      this.width = width;
      this.height = height;
      this.imageData = null;
      this.column = 0;
      this.offCanvas = null;
      this.offCtx = null;
    }

    init(ctx) {
      this.offCanvas = document.createElement('canvas');
      this.offCanvas.width = this.width;
      this.offCanvas.height = this.height;
      this.offCtx = this.offCanvas.getContext('2d');
      this.offCtx.fillStyle = COLORS.bg;
      this.offCtx.fillRect(0, 0, this.width, this.height);
      this.column = 0;
    }

    addColumn(fftData, formants, fundamentalFreq, sampleRate) {
      if (!this.offCtx) return;

      // Scroll left
      const imgData = this.offCtx.getImageData(1, 0, this.width - 1, this.height);
      this.offCtx.putImageData(imgData, 0, 0);

      // Draw new column on right edge
      const x = this.width - 1;
      const binsToShow = Math.min(fftData.length, Math.floor(fftData.length * 4000 / (sampleRate / 2))); // Up to ~4kHz
      const binHeight = this.height / binsToShow;

      for (let i = 0; i < binsToShow; i++) {
        const value = fftData[i]; // Already in dB from analyzer
        const y = this.height - (i * binHeight) - binHeight;
        const color = spectrogramColor(value, -100, -20);
        this.offCtx.fillStyle = color;
        this.offCtx.fillRect(x, y, 1, Math.ceil(binHeight));
      }

      // Overlay formant markers
      if (formants && sampleRate) {
        const formantFreqs = [formants.f1, formants.f2, formants.f3].filter(f => f > 0);
        for (const freq of formantFreqs) {
          const bin = freq / (sampleRate / 2) * binsToShow;
          const y = this.height - bin * binHeight;
          if (y > 0 && y < this.height) {
            this.offCtx.fillStyle = 'rgba(255, 107, 107, 0.8)';
            this.offCtx.fillRect(x, y - 1, 1, 3);
          }
        }
      }

      // Overlay pitch line
      if (fundamentalFreq > 0 && sampleRate) {
        const bin = fundamentalFreq / (sampleRate / 2) * binsToShow;
        const y = this.height - bin * binHeight;
        if (y > 0 && y < this.height) {
          this.offCtx.fillStyle = 'rgba(0, 230, 118, 0.9)';
          this.offCtx.fillRect(x, y - 1, 1, 3);
        }
      }
    }

    draw(ctx) {
      if (this.offCanvas) {
        ctx.drawImage(this.offCanvas, 0, 0, this.width, this.height);
      }

      // Frequency labels
      ctx.fillStyle = COLORS.text;
      ctx.font = '10px monospace';
      const freqs = [100, 500, 1000, 2000, 3000, 4000];
      for (const f of freqs) {
        const y = this.height - (f / 4000) * this.height;
        if (y > 10 && y < this.height - 5) {
          ctx.fillText(`${f >= 1000 ? (f/1000) + 'k' : f}`, 4, y + 3);
        }
      }
    }

    reset() {
      if (this.offCtx) {
        this.offCtx.fillStyle = COLORS.bg;
        this.offCtx.fillRect(0, 0, this.width, this.height);
      }
      this.column = 0;
    }
  }

  // ===== Pitch History =====
  class PitchHistoryRenderer {
    constructor(maxPoints = 300) {
      this.maxPoints = maxPoints;
      this.history = [];
      this.targetHistory = [];
    }

    addPoint(freq, targetFreq = null) {
      this.history.push(freq);
      this.targetHistory.push(targetFreq);
      if (this.history.length > this.maxPoints) {
        this.history.shift();
        this.targetHistory.shift();
      }
    }

    draw(ctx, width, height, refA4 = 440) {
      ctx.fillStyle = COLORS.bg;
      ctx.fillRect(0, 0, width, height);

      if (this.history.length < 2) return;

      // Determine pitch range from recent data
      const validPitches = this.history.filter(f => f > 0);
      if (validPitches.length === 0) return;

      const minFreq = Math.min(...validPitches) * 0.8;
      const maxFreq = Math.max(...validPitches) * 1.2;
      const minMidi = 12 * Math.log2(minFreq / refA4) + 69;
      const maxMidi = 12 * Math.log2(maxFreq / refA4) + 69;
      const midiRange = maxMidi - minMidi || 12;

      // Draw note grid lines
      ctx.strokeStyle = COLORS.gridLine;
      ctx.fillStyle = COLORS.text;
      ctx.font = '10px monospace';
      ctx.lineWidth = 0.5;

      const lowNote = Math.floor(minMidi);
      const highNote = Math.ceil(maxMidi);
      for (let midi = lowNote; midi <= highNote; midi++) {
        const y = height - ((midi - minMidi) / midiRange) * height;
        if (y < 0 || y > height) continue;

        const noteIdx = ((midi % 12) + 12) % 12;
        const isNatural = [0, 2, 4, 5, 7, 9, 11].includes(noteIdx);

        if (isNatural) {
          ctx.setLineDash([]);
          ctx.strokeStyle = COLORS.gridLine;
        } else {
          ctx.setLineDash([2, 4]);
          ctx.strokeStyle = '#151530';
        }
        ctx.beginPath();
        ctx.moveTo(40, y);
        ctx.lineTo(width, y);
        ctx.stroke();

        if (isNatural) {
          const octave = Math.floor(midi / 12) - 1;
          ctx.fillText(PitchDetector.NOTE_NAMES[noteIdx] + octave, 4, y + 3);
        }
      }
      ctx.setLineDash([]);

      const step = width / this.maxPoints;

      // Draw target pitch line
      ctx.strokeStyle = COLORS.targetLine;
      ctx.lineWidth = 2;
      ctx.setLineDash([6, 3]);
      ctx.beginPath();
      let started = false;
      for (let i = 0; i < this.targetHistory.length; i++) {
        const freq = this.targetHistory[i];
        if (freq && freq > 0) {
          const midi = 12 * Math.log2(freq / refA4) + 69;
          const x = (i + this.maxPoints - this.history.length) * step + 40;
          const y = height - ((midi - minMidi) / midiRange) * height;
          if (!started) { ctx.moveTo(x, y); started = true; }
          else ctx.lineTo(x, y);
        }
      }
      if (started) ctx.stroke();
      ctx.setLineDash([]);

      // Draw pitch line with color based on accuracy
      ctx.lineWidth = 2.5;
      for (let i = 1; i < this.history.length; i++) {
        const freq = this.history[i];
        const prevFreq = this.history[i - 1];
        if (freq <= 0 || prevFreq <= 0) continue;

        const midi = 12 * Math.log2(freq / refA4) + 69;
        const prevMidi = 12 * Math.log2(prevFreq / refA4) + 69;
        const x = (i + this.maxPoints - this.history.length) * step + 40;
        const px = (i - 1 + this.maxPoints - this.history.length) * step + 40;
        const y = height - ((midi - minMidi) / midiRange) * height;
        const py = height - ((prevMidi - minMidi) / midiRange) * height;

        // Color based on deviation from target or nearest note
        const targetFreq = this.targetHistory[i];
        let cents = 0;
        if (targetFreq && targetFreq > 0) {
          cents = 1200 * Math.log2(freq / targetFreq);
        } else {
          const nearestMidi = Math.round(midi);
          cents = (midi - nearestMidi) * 100;
        }

        if (Math.abs(cents) < 10) ctx.strokeStyle = COLORS.perfect;
        else if (cents > 0) ctx.strokeStyle = COLORS.sharp;
        else ctx.strokeStyle = COLORS.flat;

        ctx.beginPath();
        ctx.moveTo(px, py);
        ctx.lineTo(x, y);
        ctx.stroke();
      }

      // Current pitch dot
      const lastValid = [...this.history].reverse().find(f => f > 0);
      if (lastValid) {
        const midi = 12 * Math.log2(lastValid / refA4) + 69;
        const y = height - ((midi - minMidi) / midiRange) * height;
        const x = width - 10;

        ctx.beginPath();
        ctx.arc(x, y, 6, 0, Math.PI * 2);
        ctx.fillStyle = COLORS.pitchLine;
        ctx.fill();
        ctx.strokeStyle = '#fff';
        ctx.lineWidth = 2;
        ctx.stroke();
      }
    }

    reset() {
      this.history = [];
      this.targetHistory = [];
    }
  }

  // ===== Harmonics Visualization =====
  function drawHarmonics(ctx, harmonicsData, width, height) {
    ctx.fillStyle = COLORS.bg;
    ctx.fillRect(0, 0, width, height);

    if (!harmonicsData || !harmonicsData.harmonics || harmonicsData.harmonics.length === 0) {
      ctx.fillStyle = COLORS.text;
      ctx.font = '14px sans-serif';
      ctx.fillText('Start singing to see harmonics analysis', width / 2 - 150, height / 2);
      return;
    }

    const harmonics = harmonicsData.harmonics;
    const maxAmp = Math.max(...harmonics.map(h => h.amplitude), 1);
    const barWidth = Math.min(40, (width - 80) / harmonics.length - 4);
    const startX = 50;

    // Labels
    ctx.fillStyle = COLORS.text;
    ctx.font = '11px monospace';
    ctx.fillText('Harmonics Spectrum', 10, 16);
    ctx.fillText(`HNR: ${harmonicsData.hnr} dB`, width - 120, 16);
    ctx.fillText(`Centroid: ${harmonicsData.spectralCentroid} Hz`, width - 120, 30);

    // Draw bars
    for (let i = 0; i < harmonics.length; i++) {
      const h = harmonics[i];
      const barHeight = (h.amplitude / maxAmp) * (height - 60);
      const x = startX + i * (barWidth + 4);
      const y = height - 30 - barHeight;

      // Gradient fill
      const gradient = ctx.createLinearGradient(x, y, x, height - 30);
      gradient.addColorStop(0, COLORS.accent);
      gradient.addColorStop(1, 'rgba(108, 92, 231, 0.2)');
      ctx.fillStyle = gradient;
      ctx.fillRect(x, y, barWidth, barHeight);

      // Border
      ctx.strokeStyle = COLORS.accent;
      ctx.lineWidth = 1;
      ctx.strokeRect(x, y, barWidth, barHeight);

      // Label
      ctx.fillStyle = COLORS.text;
      ctx.font = '9px monospace';
      ctx.textAlign = 'center';
      ctx.fillText(`H${h.harmonic}`, x + barWidth / 2, height - 16);
      ctx.fillText(`${Math.round(h.frequency)}`, x + barWidth / 2, height - 4);
      ctx.textAlign = 'left';
    }
  }

  // ===== Formant Vowel Space =====
  function drawFormants(ctx, formantData, width, height) {
    ctx.fillStyle = COLORS.bg;
    ctx.fillRect(0, 0, width, height);

    // Vowel space (F1 vs F2 plot)
    // F2 on X axis (reversed: high left, low right), F1 on Y axis (reversed: low top, high bottom)
    // This matches the standard IPA vowel chart orientation

    const margin = 50;
    const plotW = width - margin * 2;
    const plotH = height - margin * 2;

    // Axes
    ctx.strokeStyle = COLORS.gridLine;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(margin, margin);
    ctx.lineTo(margin, height - margin);
    ctx.lineTo(width - margin, height - margin);
    ctx.stroke();

    // Labels
    ctx.fillStyle = COLORS.text;
    ctx.font = '11px sans-serif';
    ctx.fillText('F2 (Hz) →', width / 2 - 30, height - 10);
    ctx.save();
    ctx.translate(14, height / 2);
    ctx.rotate(-Math.PI / 2);
    ctx.fillText('F1 (Hz) →', -30, 0);
    ctx.restore();

    // Reference vowel positions (approximate formant frequencies)
    const vowels = [
      { label: 'i (ee)', f1: 270, f2: 2290 },
      { label: 'e (ay)', f1: 390, f2: 2100 },
      { label: 'ɛ (eh)', f1: 530, f2: 1840 },
      { label: 'æ (at)', f1: 660, f2: 1720 },
      { label: 'a (ah)', f1: 730, f2: 1090 },
      { label: 'ɔ (aw)', f1: 570, f2: 840 },
      { label: 'o (oh)', f1: 440, f2: 1020 },
      { label: 'u (oo)', f1: 300, f2: 870 }
    ];

    const f1Min = 200, f1Max = 900;
    const f2Min = 600, f2Max = 2600;

    // Plot reference vowels
    ctx.font = '10px sans-serif';
    for (const v of vowels) {
      const x = margin + ((v.f2 - f2Min) / (f2Max - f2Min)) * plotW;
      const y = margin + ((v.f1 - f1Min) / (f1Max - f1Min)) * plotH;

      ctx.fillStyle = 'rgba(136, 136, 170, 0.3)';
      ctx.beginPath();
      ctx.arc(x, y, 16, 0, Math.PI * 2);
      ctx.fill();

      ctx.fillStyle = COLORS.text;
      ctx.textAlign = 'center';
      ctx.fillText(v.label, x, y + 4);
    }

    // Plot current formants
    if (formantData && formantData.f1 > 0 && formantData.f2 > 0) {
      const x = margin + ((formantData.f2 - f2Min) / (f2Max - f2Min)) * plotW;
      const y = margin + ((formantData.f1 - f1Min) / (f1Max - f1Min)) * plotH;

      // Glow
      ctx.fillStyle = 'rgba(255, 107, 107, 0.2)';
      ctx.beginPath();
      ctx.arc(x, y, 20, 0, Math.PI * 2);
      ctx.fill();

      // Dot
      ctx.fillStyle = COLORS.formantDot;
      ctx.beginPath();
      ctx.arc(x, y, 8, 0, Math.PI * 2);
      ctx.fill();

      // Label
      ctx.fillStyle = '#fff';
      ctx.font = '11px monospace';
      ctx.textAlign = 'center';
      ctx.fillText(`F1:${formantData.f1} F2:${formantData.f2}`, x, y - 14);

      if (formantData.f3 > 0) {
        ctx.fillText(`F3:${formantData.f3}`, x, y - 26);
      }
    }

    ctx.textAlign = 'left';
  }

  // ===== Progress Chart =====
  function drawProgressChart(ctx, data, width, height, label = 'Progress') {
    ctx.fillStyle = COLORS.bg;
    ctx.fillRect(0, 0, width, height);

    if (!data || data.length === 0) {
      ctx.fillStyle = COLORS.text;
      ctx.font = '14px sans-serif';
      ctx.fillText('Complete some sessions to see progress!', width / 2 - 150, height / 2);
      return;
    }

    const margin = { top: 40, right: 30, bottom: 50, left: 60 };
    const plotW = width - margin.left - margin.right;
    const plotH = height - margin.top - margin.bottom;

    // Title
    ctx.fillStyle = COLORS.text;
    ctx.font = 'bold 13px sans-serif';
    ctx.fillText(label, margin.left, 24);

    // Determine Y range
    const values = data.map(d => d.value);
    const minVal = Math.min(...values) * 0.9;
    const maxVal = Math.max(...values) * 1.1;
    const range = maxVal - minVal || 1;

    // Grid
    ctx.strokeStyle = COLORS.gridLine;
    ctx.lineWidth = 0.5;
    const ySteps = 5;
    for (let i = 0; i <= ySteps; i++) {
      const y = margin.top + (i / ySteps) * plotH;
      ctx.beginPath();
      ctx.moveTo(margin.left, y);
      ctx.lineTo(width - margin.right, y);
      ctx.stroke();

      const val = maxVal - (i / ySteps) * range;
      ctx.fillStyle = COLORS.text;
      ctx.font = '10px monospace';
      ctx.textAlign = 'right';
      ctx.fillText(val.toFixed(1), margin.left - 8, y + 3);
    }

    // Plot line
    const step = plotW / Math.max(1, data.length - 1);

    // Fill area under curve
    ctx.beginPath();
    ctx.moveTo(margin.left, margin.top + plotH);
    for (let i = 0; i < data.length; i++) {
      const x = margin.left + i * step;
      const y = margin.top + (1 - (data[i].value - minVal) / range) * plotH;
      ctx.lineTo(x, y);
    }
    ctx.lineTo(margin.left + (data.length - 1) * step, margin.top + plotH);
    ctx.closePath();
    ctx.fillStyle = 'rgba(108, 92, 231, 0.1)';
    ctx.fill();

    // Line
    ctx.strokeStyle = COLORS.accent;
    ctx.lineWidth = 2.5;
    ctx.beginPath();
    for (let i = 0; i < data.length; i++) {
      const x = margin.left + i * step;
      const y = margin.top + (1 - (data[i].value - minVal) / range) * plotH;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    // Dots
    for (let i = 0; i < data.length; i++) {
      const x = margin.left + i * step;
      const y = margin.top + (1 - (data[i].value - minVal) / range) * plotH;

      ctx.fillStyle = COLORS.accent;
      ctx.beginPath();
      ctx.arc(x, y, 4, 0, Math.PI * 2);
      ctx.fill();
    }

    // X-axis labels
    ctx.fillStyle = COLORS.text;
    ctx.font = '9px monospace';
    ctx.textAlign = 'center';
    const labelEvery = Math.max(1, Math.floor(data.length / 10));
    for (let i = 0; i < data.length; i += labelEvery) {
      const x = margin.left + i * step;
      ctx.fillText(data[i].label || `#${i + 1}`, x, height - margin.bottom + 16);
    }

    ctx.textAlign = 'left';
  }

  // ===== Exercise Staff Renderer =====
  function drawExerciseStaff(ctx, exerciseData, currentNoteIdx, width, height, refA4 = 440) {
    ctx.fillStyle = COLORS.bg;
    ctx.fillRect(0, 0, width, height);

    if (!exerciseData || !exerciseData.notes) return;

    const margin = 40;
    const staffTop = 60;
    const lineSpacing = 12;
    const staffHeight = lineSpacing * 4;

    // Draw staff lines
    ctx.strokeStyle = COLORS.gridLine;
    ctx.lineWidth = 1;
    for (let i = 0; i < 5; i++) {
      const y = staffTop + i * lineSpacing;
      ctx.beginPath();
      ctx.moveTo(margin, y);
      ctx.lineTo(width - margin, y);
      ctx.stroke();
    }

    // Draw notes
    const notes = exerciseData.notes;
    const noteWidth = Math.min(50, (width - margin * 2) / notes.length);

    for (let i = 0; i < notes.length; i++) {
      const midi = notes[i];
      const noteInfo = PitchDetector.freqToNote(refA4 * Math.pow(2, (midi - 69) / 12), refA4);
      if (!noteInfo) continue;

      const x = margin + i * noteWidth + noteWidth / 2;

      // Map MIDI to staff position (simplified)
      // Middle C (C4, MIDI 60) is on the first ledger line below treble staff
      const staffPos = (midi - 60) / 2; // Approximate
      const y = staffTop + staffHeight - staffPos * lineSpacing / 2;

      // Note head
      const isActive = i === currentNoteIdx;
      const isPast = i < currentNoteIdx;

      ctx.fillStyle = isActive ? COLORS.accent : isPast ? 'rgba(108, 92, 231, 0.4)' : COLORS.text;
      ctx.beginPath();
      ctx.ellipse(x, y, 7, 5, -0.2, 0, Math.PI * 2);
      ctx.fill();

      // Stem
      ctx.strokeStyle = ctx.fillStyle;
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      if (y > staffTop + staffHeight / 2) {
        ctx.moveTo(x + 6.5, y);
        ctx.lineTo(x + 6.5, y - 30);
      } else {
        ctx.moveTo(x - 6.5, y);
        ctx.lineTo(x - 6.5, y + 30);
      }
      ctx.stroke();

      // Ledger lines if needed
      if (y > staffTop + staffHeight + lineSpacing) {
        ctx.strokeStyle = COLORS.gridLine;
        ctx.lineWidth = 1;
        for (let ly = staffTop + staffHeight + lineSpacing; ly <= y + 2; ly += lineSpacing) {
          ctx.beginPath();
          ctx.moveTo(x - 10, ly);
          ctx.lineTo(x + 10, ly);
          ctx.stroke();
        }
      }

      // Note name below
      if (noteInfo) {
        ctx.fillStyle = isActive ? '#fff' : COLORS.text;
        ctx.font = '9px monospace';
        ctx.textAlign = 'center';
        ctx.fillText(noteInfo.note + noteInfo.octave, x, staffTop + staffHeight + 40);
        ctx.textAlign = 'left';
      }

      // Active indicator
      if (isActive) {
        ctx.fillStyle = 'rgba(108, 92, 231, 0.15)';
        ctx.fillRect(x - noteWidth / 2, staffTop - 10, noteWidth, staffHeight + 60);
      }
    }

    // Vowel labels if present
    if (exerciseData.vowels) {
      ctx.font = 'bold 12px sans-serif';
      for (let i = 0; i < exerciseData.vowels.length; i++) {
        const x = margin + i * noteWidth + noteWidth / 2;
        ctx.fillStyle = i === currentNoteIdx ? COLORS.accent : COLORS.text;
        ctx.textAlign = 'center';
        ctx.fillText(exerciseData.vowels[i], x, staffTop + staffHeight + 55);
      }
      ctx.textAlign = 'left';
    }
  }

  // ===== Accuracy Ring =====
  function drawAccuracyRing(ctx, percentage, width, height) {
    const cx = width / 2;
    const cy = height / 2;
    const radius = Math.min(width, height) / 2 - 10;

    ctx.clearRect(0, 0, width, height);

    // Background ring
    ctx.beginPath();
    ctx.arc(cx, cy, radius, 0, Math.PI * 2);
    ctx.strokeStyle = COLORS.gridLine;
    ctx.lineWidth = 8;
    ctx.stroke();

    if (percentage < 0) return;

    // Progress ring
    const startAngle = -Math.PI / 2;
    const endAngle = startAngle + (percentage / 100) * Math.PI * 2;

    let color;
    if (percentage >= 90) color = COLORS.perfect;
    else if (percentage >= 70) color = COLORS.accent;
    else if (percentage >= 50) color = '#ffab40';
    else color = COLORS.sharp;

    ctx.beginPath();
    ctx.arc(cx, cy, radius, startAngle, endAngle);
    ctx.strokeStyle = color;
    ctx.lineWidth = 8;
    ctx.lineCap = 'round';
    ctx.stroke();
    ctx.lineCap = 'butt';
  }

  return {
    drawWaveform,
    SpectrogramRenderer,
    PitchHistoryRenderer,
    drawHarmonics,
    drawFormants,
    drawProgressChart,
    drawExerciseStaff,
    drawAccuracyRing,
    COLORS
  };

})();
