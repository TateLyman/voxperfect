/**
 * VoxPerfect — Main Application Controller
 *
 * Orchestrates all modules and integrates the guided experience.
 */

(async function() {
  'use strict';

  // ===== State =====
  const state = {
    micActive: false,
    currentView: 'dashboard',
    currentViz: 'waveform',
    refA4: 440,
    noiseGateDb: -45,
    targetNote: null,
    voiceType: 'auto',
    sessionActive: false,
    sessionStart: 0,
    pitchSamples: [],
    lowestMidi: Infinity,
    highestMidi: -Infinity,
    accuracySamples: [],
    lastFrameTime: 0,
    targetFPS: 60
  };

  // ===== Analyzers =====
  const vibratoAnalyzer = new VocalAnalysis.VibratoAnalyzer(60);
  const formantAnalyzer = new VocalAnalysis.FormantAnalyzer(44100);
  const harmonicsAnalyzer = new VocalAnalysis.HarmonicsAnalyzer();
  const breathAnalyzer = new VocalAnalysis.BreathAnalyzer();
  const exerciseRunner = new Exercises.ExerciseRunner();

  let spectrogramRenderer = null;
  let pitchHistoryRenderer = null;

  const $ = (id) => document.getElementById(id);
  const $$ = (sel) => document.querySelectorAll(sel);

  // ===== Initialize =====
  async function init() {
    await ProgressTracker.init();
    Guide.init();
    setupNavigation();
    setupControls();
    setupExercises();
    setupSettings();
    await updateDashboard();
    await Guide.updateCurriculum();
    populateTargetNotes();
    showDailyTip();
  }

  // ===== Navigation =====
  function setupNavigation() {
    $$('.nav-btn').forEach(btn => {
      btn.addEventListener('click', () => switchView(btn.dataset.view));
    });

    $('btn-start-session').addEventListener('click', () => {
      switchView('train');
      if (!state.micActive) toggleMic();
    });

    $('btn-next-lesson').addEventListener('click', async () => {
      const curriculum = await Guide.updateCurriculum();
      const lesson = Guide.CURRICULUM[Math.min(curriculum.lessonIdx, Guide.CURRICULUM.length - 1)];
      // Navigate to exercises and select the right one
      switchView('exercises');
      const exercise = Exercises.EXERCISES.find(e => e.id === lesson.exercise);
      if (exercise) selectExercise(exercise);
    });
  }

  function switchView(view) {
    state.currentView = view;
    $$('.nav-btn').forEach(b => b.classList.toggle('active', b.dataset.view === view));
    $$('.view').forEach(v => v.classList.toggle('active', v.id === `view-${view}`));

    if (view === 'progress') refreshProgress();
    if (view === 'dashboard') { updateDashboard(); Guide.updateCurriculum(); }
    if (view === 'train' && !state.micActive) {
      Guide.addCoachMessage("Click <strong>Start Microphone</strong> to begin. Once it's on, sing any note and watch the display come alive. I'll guide you from there.");
    }
  }

  // ===== Microphone Controls =====
  function setupControls() {
    $('btn-mic-toggle').addEventListener('click', toggleMic);
    $('btn-record').addEventListener('click', toggleRecording);
    $('btn-play-ref').addEventListener('click', toggleReferenceTone);

    $('target-note').addEventListener('change', (e) => {
      state.targetNote = e.target.value ? parseInt(e.target.value) : null;
    });

    $('ref-pitch').addEventListener('change', (e) => {
      state.refA4 = parseInt(e.target.value) || 440;
    });

    $$('.viz-tab').forEach(tab => {
      tab.addEventListener('click', () => {
        $$('.viz-tab').forEach(t => t.classList.remove('active'));
        tab.classList.add('active');
        state.currentViz = tab.dataset.viz;
      });
    });
  }

  async function toggleMic() {
    const btn = $('btn-mic-toggle');

    if (state.micActive) {
      AudioProcessor.destroy();
      state.micActive = false;
      btn.textContent = 'Start Microphone';
      btn.classList.remove('recording');
      btn.classList.add('pulse-glow');
      $('btn-record').disabled = true;
      endSession();
    } else {
      try {
        btn.textContent = 'Connecting...';
        btn.classList.remove('pulse-glow');
        const info = await AudioProcessor.init();
        state.micActive = true;
        btn.textContent = 'Stop Microphone';
        btn.classList.add('recording');
        $('btn-record').disabled = false;

        const canvas = $('viz-canvas');
        spectrogramRenderer = new Visualizations.SpectrogramRenderer(canvas.width, canvas.height);
        spectrogramRenderer.init(canvas.getContext('2d'));
        pitchHistoryRenderer = new Visualizations.PitchHistoryRenderer(300);

        formantAnalyzer.sampleRate = info.sampleRate;
        Guide.resetCoachState();

        startSession();
        startAnalysisLoop();

        Guide.addCoachMessage("Microphone is live! Now sing a comfortable note — try a medium-pitch \"Ahhh\". Watch the note name, pitch meter, and accuracy ring respond to your voice.");
      } catch (err) {
        btn.textContent = 'Start Microphone';
        btn.classList.add('pulse-glow');
        console.error('Microphone error:', err);
        Guide.addCoachMessage("I couldn't access your microphone. Please click the microphone/camera icon in your browser's address bar, allow access, and try again.");
      }
    }
  }

  async function toggleRecording() {
    const btn = $('btn-record');
    if (AudioProcessor.getRecordingState()) {
      const blob = await AudioProcessor.stopRecording();
      btn.textContent = 'Record Session';
      btn.classList.remove('recording');
      if (blob) {
        const url = URL.createObjectURL(blob);
        const a = document.createElement('a');
        a.href = url;
        a.download = `voxperfect-recording-${Date.now()}.webm`;
        a.click();
        URL.revokeObjectURL(url);
        Guide.addCoachMessage("Recording saved! Listen back to hear how you sound. Tip: you'll notice things in playback that you miss while singing.");
      }
    } else {
      AudioProcessor.startRecording();
      btn.textContent = 'Stop Recording';
      btn.classList.add('recording');
      Guide.addCoachMessage("Recording started. Sing your best — you can download and listen back when you stop recording.");
    }
  }

  let refTonePlaying = false;
  function toggleReferenceTone() {
    if (refTonePlaying) {
      AudioProcessor.stopReferenceTone();
      refTonePlaying = false;
      $('btn-play-ref').textContent = 'Play Reference Tone';
    } else {
      const targetMidi = state.targetNote || 69;
      const freq = state.refA4 * Math.pow(2, (targetMidi - 69) / 12);
      AudioProcessor.playReferenceTone(freq);
      refTonePlaying = true;
      $('btn-play-ref').textContent = 'Stop Tone';
    }
  }

  // ===== Session =====
  function startSession() {
    state.sessionActive = true;
    state.sessionStart = Date.now();
    state.pitchSamples = [];
    state.lowestMidi = Infinity;
    state.highestMidi = -Infinity;
    state.accuracySamples = [];
    vibratoAnalyzer.reset();
    breathAnalyzer.reset();
  }

  async function endSession() {
    if (!state.sessionActive) return;
    state.sessionActive = false;

    const duration = (Date.now() - state.sessionStart) / 1000;
    if (duration < 10) return;

    const validAccuracies = state.accuracySamples.filter(a => a >= 0);
    const avgAccuracy = validAccuracies.length > 0
      ? validAccuracies.reduce((a, b) => a + b) / validAccuracies.length : 0;
    const avgCents = state.pitchSamples.length > 0
      ? state.pitchSamples.reduce((sum, s) => sum + Math.abs(s.cents), 0) / state.pitchSamples.length : 0;

    await ProgressTracker.saveSession({
      duration,
      avgAccuracy: Math.round(avgAccuracy * 10) / 10,
      avgCentsDeviation: Math.round(avgCents * 10) / 10,
      lowestMidi: state.lowestMidi < Infinity ? state.lowestMidi : null,
      highestMidi: state.highestMidi > -Infinity ? state.highestMidi : null,
      lowestNote: state.lowestMidi < Infinity ? PitchDetector.freqToNote(440 * Math.pow(2, (state.lowestMidi - 69) / 12))?.note : null,
      highestNote: state.highestMidi > -Infinity ? PitchDetector.freqToNote(440 * Math.pow(2, (state.highestMidi - 69) / 12))?.note : null
    });

    // Award XP for session
    const sessionXP = Math.round(Math.min(50, duration / 60 * 5 + avgAccuracy / 10));
    if (sessionXP > 0) {
      let xp = await ProgressTracker.getSetting('xp', 0);
      xp += sessionXP;
      await ProgressTracker.saveSetting('xp', xp);
    }

    const durationMin = Math.round(duration / 60);
    if (durationMin >= 1) {
      Guide.addCoachMessage(`Session complete! <strong>${durationMin} minute${durationMin !== 1 ? 's' : ''}</strong> practiced. Average accuracy: <strong>${Math.round(avgAccuracy)}%</strong>. You earned <strong>${sessionXP} XP</strong>. Keep it up!`);
    }
  }

  // ===== Analysis Loop =====
  function startAnalysisLoop() {
    const frameInterval = 1000 / state.targetFPS;
    function loop(timestamp) {
      if (!state.micActive) return;
      if (timestamp - state.lastFrameTime >= frameInterval) {
        state.lastFrameTime = timestamp;
        analyzeFrame();
      }
      requestAnimationFrame(loop);
    }
    requestAnimationFrame(loop);
  }

  function analyzeFrame() {
    const timeDomain = AudioProcessor.getTimeDomainData();
    const freqData = AudioProcessor.getFrequencyData();
    const freqMagnitudes = AudioProcessor.getFrequencyMagnitudes();
    const waveformData = AudioProcessor.getByteTimeDomainData();

    if (!timeDomain) return;

    const sampleRate = AudioProcessor.getSampleRate();
    const fftSize = AudioProcessor.getFFTSize();

    const rms = VocalAnalysis.calculateRMS(timeDomain);
    const dbLevel = VocalAnalysis.rmsToDb(rms);
    const aboveGate = dbLevel > state.noiseGateDb;

    const volumePercent = Math.max(0, Math.min(100, (dbLevel + 80) / 60 * 100));
    $('meter-volume').style.width = volumePercent + '%';
    $('val-volume').textContent = Math.round(dbLevel) + ' dB';

    let pitchResult = { pitch: -1, confidence: 0 };
    let noteInfo = null;

    if (aboveGate) {
      pitchResult = PitchDetector.detectPitch(timeDomain, sampleRate, freqMagnitudes, fftSize);

      if (pitchResult.pitch > 0 && pitchResult.confidence > 0.5) {
        noteInfo = PitchDetector.freqToNote(pitchResult.pitch, state.refA4);

        $('current-note').textContent = noteInfo.note;
        $('current-octave').textContent = noteInfo.octave;
        $('freq-display').textContent = pitchResult.pitch.toFixed(1) + ' Hz';

        const centsVal = $('cents-value');
        centsVal.textContent = (noteInfo.cents >= 0 ? '+' : '') + noteInfo.cents.toFixed(1);
        if (Math.abs(noteInfo.cents) < 10) centsVal.style.color = '#00e676';
        else if (noteInfo.cents > 0) centsVal.style.color = '#ff6b6b';
        else centsVal.style.color = '#4ecdc4';

        const needlePos = 50 + noteInfo.cents;
        $('pitch-needle').style.left = Math.max(0, Math.min(100, needlePos)) + '%';

        state.pitchSamples.push({ freq: pitchResult.pitch, cents: noteInfo.cents, midi: noteInfo.midi });
        if (noteInfo.midi < state.lowestMidi) state.lowestMidi = noteInfo.midi;
        if (noteInfo.midi > state.highestMidi) state.highestMidi = noteInfo.midi;

        let accuracy;
        if (state.targetNote) {
          const targetFreq = state.refA4 * Math.pow(2, (state.targetNote - 69) / 12);
          const targetCents = 1200 * Math.log2(pitchResult.pitch / targetFreq);
          accuracy = Math.max(0, 100 - Math.abs(targetCents) * 2);
        } else {
          accuracy = Math.max(0, 100 - Math.abs(noteInfo.cents) * 2);
        }
        state.accuracySamples.push(accuracy);

        const recentAccuracy = state.accuracySamples.slice(-60);
        const avgAccuracy = recentAccuracy.reduce((a, b) => a + b) / recentAccuracy.length;
        $('accuracy-percent').textContent = Math.round(avgAccuracy) + '%';

        const ringCanvas = $('accuracy-ring');
        const ringCtx = ringCanvas.getContext('2d');
        Visualizations.drawAccuracyRing(ringCtx, avgAccuracy, ringCanvas.width, ringCanvas.height);

        // Vibrato
        vibratoAnalyzer.addPitch(pitchResult.pitch);
        const vibrato = vibratoAnalyzer.analyze();
        $('val-vibrato-rate').textContent = vibrato.rate.toFixed(1) + ' Hz';
        $('val-vibrato-extent').textContent = vibrato.extent.toFixed(0) + ' cents';
        $('meter-vibrato-rate').style.width = Math.min(100, vibrato.rate / 8 * 100) + '%';
        $('meter-vibrato-extent').style.width = Math.min(100, vibrato.extent / 100 * 100) + '%';

        // Formants
        const formants = formantAnalyzer.analyze(timeDomain);

        // Harmonics
        const harmonics = harmonicsAnalyzer.analyze(freqMagnitudes, pitchResult.pitch, sampleRate, fftSize);
        $('val-harmonics').textContent = Math.round(harmonics.richness * 100) + '%';
        $('meter-harmonics').style.width = (harmonics.richness * 100) + '%';

        const clarity = Math.min(100, Math.max(0, (harmonics.hnr / 30) * 100));
        $('val-clarity').textContent = Math.round(clarity) + '%';
        $('meter-clarity').style.width = clarity + '%';

        // Breath
        breathAnalyzer.addAmplitude(rms);
        const breath = breathAnalyzer.analyze();
        $('val-breath').textContent = breath.rating;
        $('meter-breath').style.width = (breath.overall * 100) + '%';

        // AI Coach analysis
        Guide.coachAnalyze(
          { pitch: pitchResult.pitch, cents: noteInfo.cents },
          vibrato, breath, harmonics, avgAccuracy
        );

        // Exercise scoring
        if (exerciseRunner.isRunning) {
          const target = exerciseRunner.getCurrentTarget();
          if (target) exerciseRunner.scorePitch(pitchResult.pitch, target.freq);
        }

        updateVisualizations(waveformData, freqData, freqMagnitudes, pitchResult, noteInfo, formants, harmonics, sampleRate, fftSize);
      } else {
        updateVisualizationsNoVoice(waveformData, freqData, freqMagnitudes, sampleRate, fftSize);
      }
    } else {
      $('current-note').textContent = '--';
      $('current-octave').textContent = '';
      $('freq-display').textContent = '-- Hz';
      $('cents-value').textContent = '0';
      $('cents-value').style.color = '#8b8ba3';
      $('pitch-needle').style.left = '50%';
      breathAnalyzer.addAmplitude(0);
      updateVisualizationsNoVoice(waveformData, freqData, freqMagnitudes, sampleRate, fftSize);
    }
  }

  function updateVisualizations(waveform, freqData, freqMagnitudes, pitch, noteInfo, formants, harmonics, sampleRate, fftSize) {
    const canvas = $('viz-canvas');
    const ctx = canvas.getContext('2d');
    const w = canvas.width;
    const h = canvas.height;

    let targetFreq = null;
    if (exerciseRunner.isRunning) {
      const target = exerciseRunner.getCurrentTarget();
      if (target) targetFreq = target.freq;
    } else if (state.targetNote) {
      targetFreq = state.refA4 * Math.pow(2, (state.targetNote - 69) / 12);
    }

    switch (state.currentViz) {
      case 'waveform': Visualizations.drawWaveform(ctx, waveform, w, h); break;
      case 'spectrogram':
        if (spectrogramRenderer) {
          spectrogramRenderer.addColumn(freqData, formants, pitch.pitch, sampleRate);
          spectrogramRenderer.draw(ctx);
        }
        break;
      case 'pitch-history':
        if (pitchHistoryRenderer) {
          pitchHistoryRenderer.addPoint(pitch.pitch, targetFreq);
          pitchHistoryRenderer.draw(ctx, w, h, state.refA4);
        }
        break;
      case 'harmonics': Visualizations.drawHarmonics(ctx, harmonics, w, h); break;
      case 'formants': Visualizations.drawFormants(ctx, formants, w, h); break;
    }
  }

  function updateVisualizationsNoVoice(waveform, freqData, freqMagnitudes, sampleRate, fftSize) {
    const canvas = $('viz-canvas');
    const ctx = canvas.getContext('2d');
    const w = canvas.width;
    const h = canvas.height;

    switch (state.currentViz) {
      case 'waveform': Visualizations.drawWaveform(ctx, waveform, w, h); break;
      case 'spectrogram':
        if (spectrogramRenderer) {
          spectrogramRenderer.addColumn(freqData, null, -1, sampleRate);
          spectrogramRenderer.draw(ctx);
        }
        break;
      case 'pitch-history':
        if (pitchHistoryRenderer) {
          pitchHistoryRenderer.addPoint(-1, null);
          pitchHistoryRenderer.draw(ctx, w, h, state.refA4);
        }
        break;
      case 'harmonics': Visualizations.drawHarmonics(ctx, null, w, h); break;
      case 'formants': Visualizations.drawFormants(ctx, null, w, h); break;
    }
  }

  function populateTargetNotes() {
    const select = $('target-note');
    const notes = PitchDetector.generateNoteRange(36, 84, state.refA4);
    for (const n of notes) {
      const opt = document.createElement('option');
      opt.value = n.midi;
      opt.textContent = `${n.label} (${n.freq.toFixed(1)} Hz)`;
      select.appendChild(opt);
    }
  }

  // ===== Exercises =====
  function setupExercises() {
    const categories = Exercises.getCategories();
    const container = $('exercise-categories');

    for (const [catName, exercises] of Object.entries(categories)) {
      const catDiv = document.createElement('div');
      catDiv.className = 'exercise-category';
      catDiv.innerHTML = `<h4>${catName}</h4>`;

      for (const ex of exercises) {
        const item = document.createElement('div');
        item.className = 'exercise-item';
        item.innerHTML = `
          <span class="exercise-name">${ex.name}</span>
          <span class="exercise-level ${ex.level}">${ex.level}</span>
        `;
        item.addEventListener('click', () => selectExercise(ex));
        catDiv.appendChild(item);
      }

      container.appendChild(catDiv);
    }

    $('btn-exercise-start').addEventListener('click', startExercise);
    $('btn-exercise-stop').addEventListener('click', stopExercise);
    $('exercise-bpm').addEventListener('input', (e) => {
      $('exercise-bpm-val').textContent = e.target.value;
    });
  }

  let selectedExercise = null;

  function selectExercise(exercise) {
    selectedExercise = exercise;

    $$('.exercise-item').forEach(item => item.classList.remove('active'));
    const items = $$('.exercise-item');
    const allExercises = Exercises.EXERCISES;
    const idx = allExercises.indexOf(exercise);
    if (idx >= 0 && items[idx]) items[idx].classList.add('active');

    $('exercise-player').style.display = 'block';
    $('exercise-title').textContent = exercise.name;
    $('exercise-description').textContent = exercise.description;

    // Show how-to instructions
    const howToEl = $('exercise-how-to');
    if (howToEl) howToEl.innerHTML = Guide.getHowTo(exercise.id);

    $('exercise-feedback').innerHTML = '<p class="feedback-placeholder">Click "Begin Exercise" to start. Make sure your microphone is on first!</p>';

    const bpm = parseInt($('exercise-bpm').value);
    const startMidi = getStartingMidi();
    const data = exercise.generator(startMidi, bpm);

    const canvas = $('exercise-canvas');
    const ctx = canvas.getContext('2d');
    Visualizations.drawExerciseStaff(ctx, data, -1, canvas.width, canvas.height, state.refA4);
  }

  function getStartingMidi() {
    const voiceStarts = {
      soprano: 60, mezzo: 57, alto: 55, countertenor: 57,
      tenor: 53, baritone: 50, bass: 45, auto: 53
    };
    return voiceStarts[state.voiceType] || 53;
  }

  function startExercise() {
    if (!selectedExercise) return;
    if (!state.micActive) {
      Guide.addCoachMessage("You need to <strong>start the microphone first</strong> before doing exercises. Head to Train and click the microphone button, then come back.");
      return;
    }

    const bpm = parseInt($('exercise-bpm').value);
    const startMidi = getStartingMidi();

    exerciseRunner.start(selectedExercise, startMidi, bpm, AudioProcessor.getAudioContext());

    $('btn-exercise-start').disabled = true;
    $('btn-exercise-stop').disabled = false;
    $('exercise-feedback').innerHTML = '<p>Listen for the reference tone and try to match each note. The highlighted note on the staff is your current target. Watch the pitch meter — keep that needle centered!</p>';

    Guide.addCoachMessage(`Starting exercise: <strong>${selectedExercise.name}</strong>. A reference tone will play for each note. Match it with your voice. Take your time!`);

    updateExerciseDisplay();
  }

  function updateExerciseDisplay() {
    if (!exerciseRunner.isRunning) return;

    const target = exerciseRunner.getCurrentTarget();
    if (!target) {
      stopExercise();
      return;
    }

    const canvas = $('exercise-canvas');
    const ctx = canvas.getContext('2d');
    const bpm = parseInt($('exercise-bpm').value);
    const startMidi = getStartingMidi();
    const data = selectedExercise.generator(startMidi, bpm);
    Visualizations.drawExerciseStaff(ctx, data, target.noteIndex, canvas.width, canvas.height, state.refA4);

    if (!target.isResting) {
      exerciseRunner.playReferenceTone(target.freq);
    } else {
      exerciseRunner.stopReferenceTone();
    }

    requestAnimationFrame(updateExerciseDisplay);
  }

  async function stopExercise() {
    const results = exerciseRunner.stop();

    $('btn-exercise-start').disabled = false;
    $('btn-exercise-stop').disabled = true;

    if (results) {
      let feedbackHTML = `
        <div style="margin-bottom: 14px;">
          <strong style="font-size:1.2rem;">Grade: ${results.grade}</strong>
          <span style="margin-left:16px;">Accuracy: <strong>${results.overallAccuracy}%</strong></span>
          <span style="margin-left:16px;">Avg Deviation: <strong>${results.avgCentsDeviation} cents</strong></span>
        </div>
        <div style="margin-bottom: 10px; color: var(--text-muted);">Completed: ${results.completedNotes}/${results.totalNotes} notes</div>
      `;

      if (results.feedback) {
        feedbackHTML += '<div>';
        for (const tip of results.feedback) {
          feedbackHTML += `<p style="margin: 6px 0; color: var(--accent-light);">&#8226; ${tip}</p>`;
        }
        feedbackHTML += '</div>';
      }

      $('exercise-feedback').innerHTML = feedbackHTML;

      if (selectedExercise) {
        await ProgressTracker.saveExerciseScore(selectedExercise.id, results);
      }

      // Check if this completes a curriculum lesson
      const curriculum = await Guide.updateCurriculum();
      const currentLesson = Guide.CURRICULUM[Math.min(curriculum.lessonIdx, Guide.CURRICULUM.length - 1)];
      if (currentLesson && selectedExercise.id === currentLesson.exercise && results.overallAccuracy >= 50) {
        await Guide.completeLesson();
      }
    }
  }

  // ===== Settings =====
  function setupSettings() {
    loadInputDevices();

    $('setting-ref-pitch').addEventListener('change', (e) => {
      state.refA4 = parseInt(e.target.value) || 440;
      $('ref-pitch').value = state.refA4;
      ProgressTracker.saveSetting('refA4', state.refA4);
    });

    $('setting-noise-gate').addEventListener('input', (e) => {
      state.noiseGateDb = parseInt(e.target.value);
      $('noise-gate-val').textContent = state.noiseGateDb + ' dB';
    });

    $$('.voice-btn').forEach(btn => {
      btn.addEventListener('click', () => {
        $$('.voice-btn').forEach(b => b.classList.remove('active'));
        btn.classList.add('active');
        state.voiceType = btn.dataset.type;
        ProgressTracker.saveSetting('voiceType', state.voiceType);
      });
    });

    $('btn-export-data').addEventListener('click', () => ProgressTracker.exportData());
    $('btn-clear-data').addEventListener('click', async () => {
      if (confirm('Are you sure you want to clear all progress data? This cannot be undone.')) {
        await ProgressTracker.clearAllData();
        await ProgressTracker.saveSetting('xp', 0);
        await ProgressTracker.saveSetting('currentLesson', 0);
        await updateDashboard();
        await Guide.updateCurriculum();
        Guide.addCoachMessage("All data has been cleared. Starting fresh!");
      }
    });

    loadSettings();
  }

  async function loadInputDevices() {
    try {
      const devices = await AudioProcessor.getInputDevices();
      const select = $('setting-input-device');
      select.innerHTML = '';
      for (const device of devices) {
        const opt = document.createElement('option');
        opt.value = device.deviceId;
        opt.textContent = device.label || `Microphone ${select.options.length + 1}`;
        select.appendChild(opt);
      }
    } catch (e) {}
  }

  async function loadSettings() {
    const refA4 = await ProgressTracker.getSetting('refA4', 440);
    state.refA4 = refA4;
    $('ref-pitch').value = refA4;
    $('setting-ref-pitch').value = refA4;

    const voiceType = await ProgressTracker.getSetting('voiceType', 'auto');
    state.voiceType = voiceType;
    $$('.voice-btn').forEach(btn => {
      btn.classList.toggle('active', btn.dataset.type === voiceType);
    });
  }

  // ===== Dashboard =====
  async function updateDashboard() {
    const stats = await ProgressTracker.getStats();

    $('stat-sessions').textContent = stats.totalSessions;
    $('stat-streak').textContent = stats.streak + ' days';

    if (stats.rangeLabel !== '--') {
      $('stat-range').textContent = stats.rangeLabel;
      $('stat-range-notes').textContent =
        stats.highestMidi && stats.lowestMidi
          ? `${stats.highestMidi - stats.lowestMidi} semitones`
          : '';
    }

    if (stats.avgAccuracy > 0) {
      $('stat-accuracy').textContent = stats.avgAccuracy + '%';
    }
  }

  function showDailyTip() {
    const tip = Exercises.getDailyTip();
    $('daily-tip').innerHTML = `<strong>${tip.title}</strong><p style="margin-top:8px;color:var(--text-secondary);line-height:1.6;">${tip.text}</p>`;
  }

  // ===== Progress =====
  async function refreshProgress() {
    const chartType = document.querySelector('.prog-tab.active')?.dataset.prog || 'accuracy';
    const data = await ProgressTracker.getProgressData(chartType);
    const canvas = $('progress-chart');
    const ctx = canvas.getContext('2d');

    const labels = {
      accuracy: 'Pitch Accuracy Over Time (%)',
      range: 'Vocal Range Over Time (semitones)',
      tone: 'Tone Quality Over Time (%)',
      sessions: 'Sessions Per Week'
    };

    Visualizations.drawProgressChart(ctx, data, canvas.width, canvas.height, labels[chartType]);
    await drawRangeMap();
    await drawSessionHistory();

    $$('.prog-tab').forEach(tab => {
      tab.onclick = async () => {
        $$('.prog-tab').forEach(t => t.classList.remove('active'));
        tab.classList.add('active');
        await refreshProgress();
      };
    });
  }

  async function drawRangeMap() {
    const stats = await ProgressTracker.getStats();
    const container = $('range-map');
    container.innerHTML = '';

    if (!stats.lowestMidi || !stats.highestMidi) {
      container.innerHTML = '<p style="color:var(--text-muted);text-align:center;padding:24px;">Complete a vocal session to map your range. Try the Vocal Sirens exercise!</p>';
      return;
    }

    const lo = stats.lowestMidi - 2;
    const hi = stats.highestMidi + 2;
    const notes = PitchDetector.generateNoteRange(lo, hi, state.refA4);

    for (const note of notes) {
      const bar = document.createElement('div');
      bar.className = 'range-bar';
      const inRange = note.midi >= stats.lowestMidi && note.midi <= stats.highestMidi;
      if (inRange) bar.classList.add('active');
      bar.style.height = (inRange ? 80 : 20) + '%';

      const label = document.createElement('span');
      label.className = 'range-label';
      label.textContent = note.label;
      bar.appendChild(label);
      container.appendChild(bar);
    }
  }

  async function drawSessionHistory() {
    const sessions = await ProgressTracker.getSessions(20);
    const container = $('session-history');
    container.innerHTML = '';

    if (sessions.length === 0) {
      container.innerHTML = '<p style="color:var(--text-muted);text-align:center;padding:24px;">No sessions yet. Start your first training session from the Dashboard!</p>';
      return;
    }

    for (const s of sessions) {
      const entry = document.createElement('div');
      entry.className = 'session-entry';
      const date = new Date(s.date);
      const durationMin = Math.round(s.duration / 60);

      entry.innerHTML = `
        <span class="session-date">${date.toLocaleDateString()} ${date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</span>
        <div class="session-stats">
          <span class="session-stat"><strong>${durationMin}m</strong> duration</span>
          <span class="session-stat"><strong>${s.avgAccuracy || '--'}%</strong> accuracy</span>
          ${s.lowestNote && s.highestNote ? `<span class="session-stat"><strong>${s.lowestNote}-${s.highestNote}</strong> range</span>` : ''}
        </div>
      `;
      container.appendChild(entry);
    }
  }

  // ===== Start =====
  init();

})();
