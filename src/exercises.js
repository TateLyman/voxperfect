/**
 * VoxPerfect — AI-Powered Vocal Exercise System
 *
 * Adaptive exercise selection based on detected weaknesses.
 * Real-time scoring and feedback during exercises.
 */

const Exercises = (() => {

  // ===== Exercise Definitions =====
  const EXERCISES = [
    // --- PITCH ACCURACY ---
    {
      id: 'single-note',
      name: 'Single Note Hold',
      category: 'Pitch Accuracy',
      level: 'beginner',
      description: 'Hold a single note as steadily as possible. Focus on keeping the pitch meter centered.',
      targetSkill: 'pitch',
      generator: (key, bpm) => {
        const notes = [key];
        return { notes, durations: [4], restAfter: [1] };
      }
    },
    {
      id: 'major-scale-up',
      name: 'Major Scale (Ascending)',
      category: 'Pitch Accuracy',
      level: 'beginner',
      description: 'Sing up a major scale. Match each note precisely before moving to the next.',
      targetSkill: 'pitch',
      generator: (key, bpm) => {
        const intervals = [0, 2, 4, 5, 7, 9, 11, 12];
        return { notes: intervals.map(i => key + i), durations: Array(8).fill(1), restAfter: Array(8).fill(0.25) };
      }
    },
    {
      id: 'major-scale-down',
      name: 'Major Scale (Descending)',
      category: 'Pitch Accuracy',
      level: 'beginner',
      description: 'Sing down a major scale. Focus on pitch accuracy on the way down.',
      targetSkill: 'pitch',
      generator: (key, bpm) => {
        const intervals = [12, 11, 9, 7, 5, 4, 2, 0];
        return { notes: intervals.map(i => key + i), durations: Array(8).fill(1), restAfter: Array(8).fill(0.25) };
      }
    },
    {
      id: 'chromatic',
      name: 'Chromatic Scale',
      category: 'Pitch Accuracy',
      level: 'intermediate',
      description: 'Sing every semitone up and back down. Tests fine pitch discrimination.',
      targetSkill: 'pitch',
      generator: (key, bpm) => {
        const up = [0,1,2,3,4,5,6,7,8,9,10,11,12];
        const down = [11,10,9,8,7,6,5,4,3,2,1,0];
        const intervals = [...up, ...down];
        return { notes: intervals.map(i => key + i), durations: Array(intervals.length).fill(0.5), restAfter: Array(intervals.length).fill(0.1) };
      }
    },
    {
      id: 'interval-thirds',
      name: 'Interval Training: Thirds',
      category: 'Pitch Accuracy',
      level: 'intermediate',
      description: 'Sing major and minor thirds. Builds interval recognition.',
      targetSkill: 'pitch',
      generator: (key, bpm) => {
        const pattern = [0, 4, 0, 3, 2, 5, 2, 6, 4, 7, 4, 8];
        return { notes: pattern.map(i => key + i), durations: Array(pattern.length).fill(1), restAfter: Array(pattern.length).fill(0.2) };
      }
    },
    {
      id: 'interval-fifths',
      name: 'Interval Training: Fifths',
      category: 'Pitch Accuracy',
      level: 'intermediate',
      description: 'Sing perfect fifths up and down. Strengthens interval accuracy.',
      targetSkill: 'pitch',
      generator: (key, bpm) => {
        const pattern = [0, 7, 2, 9, 4, 11, 5, 12, 7, 14, 5, 12, 4, 11, 2, 9, 0, 7];
        return { notes: pattern.map(i => key + i), durations: Array(pattern.length).fill(0.75), restAfter: Array(pattern.length).fill(0.15) };
      }
    },
    {
      id: 'arpeggios',
      name: 'Major Arpeggios',
      category: 'Pitch Accuracy',
      level: 'intermediate',
      description: 'Sing broken major chords up and down.',
      targetSkill: 'pitch',
      generator: (key, bpm) => {
        const pattern = [0, 4, 7, 12, 7, 4, 0];
        return { notes: pattern.map(i => key + i), durations: Array(pattern.length).fill(1), restAfter: Array(pattern.length).fill(0.2) };
      }
    },
    {
      id: 'octave-leap',
      name: 'Octave Leaps',
      category: 'Pitch Accuracy',
      level: 'advanced',
      description: 'Jump a full octave up and back. Tests large interval accuracy.',
      targetSkill: 'pitch',
      generator: (key, bpm) => {
        const pattern = [0, 12, 0, 12, 2, 14, 2, 14, 4, 16, 4, 16];
        return { notes: pattern.map(i => key + i), durations: Array(pattern.length).fill(1), restAfter: Array(pattern.length).fill(0.3) };
      }
    },

    // --- VIBRATO CONTROL ---
    {
      id: 'straight-tone',
      name: 'Straight Tone Hold',
      category: 'Vibrato Control',
      level: 'beginner',
      description: 'Hold a note with zero vibrato. Train pitch stability and breath control.',
      targetSkill: 'vibrato',
      generator: (key, bpm) => {
        return { notes: [key], durations: [8], restAfter: [2], vibrato: false };
      }
    },
    {
      id: 'add-vibrato',
      name: 'Straight to Vibrato',
      category: 'Vibrato Control',
      level: 'intermediate',
      description: 'Start straight, then gradually add vibrato. Develops controlled vibrato onset.',
      targetSkill: 'vibrato',
      generator: (key, bpm) => {
        return { notes: [key, key], durations: [4, 4], restAfter: [0, 2], vibratoMarkers: [false, true] };
      }
    },
    {
      id: 'vibrato-speed',
      name: 'Vibrato Speed Control',
      category: 'Vibrato Control',
      level: 'advanced',
      description: 'Practice varying vibrato speed from slow to fast.',
      targetSkill: 'vibrato',
      generator: (key, bpm) => {
        return { notes: [key, key, key], durations: [3, 3, 3], restAfter: [0.5, 0.5, 2], vibratoTargets: [4, 5.5, 7] };
      }
    },

    // --- BREATH CONTROL ---
    {
      id: 'sustained-note',
      name: 'Sustained Note (Long)',
      category: 'Breath Control',
      level: 'beginner',
      description: 'Hold a note as long as possible with steady volume. Builds breath capacity.',
      targetSkill: 'breath',
      generator: (key, bpm) => {
        return { notes: [key], durations: [16], restAfter: [4] };
      }
    },
    {
      id: 'messa-di-voce',
      name: 'Messa di Voce',
      category: 'Breath Control',
      level: 'advanced',
      description: 'Start soft, crescendo to loud, diminuendo back to soft on one note. The ultimate breath control exercise.',
      targetSkill: 'breath',
      generator: (key, bpm) => {
        return { notes: [key], durations: [12], restAfter: [4], dynamics: [{ start: 'pp', mid: 'ff', end: 'pp' }] };
      }
    },
    {
      id: 'staccato',
      name: 'Staccato Scale',
      category: 'Breath Control',
      level: 'intermediate',
      description: 'Short, detached notes up a scale. Trains diaphragm engagement.',
      targetSkill: 'breath',
      generator: (key, bpm) => {
        const intervals = [0, 2, 4, 5, 7, 9, 11, 12];
        return { notes: intervals.map(i => key + i), durations: Array(8).fill(0.25), restAfter: Array(8).fill(0.5) };
      }
    },

    // --- AGILITY ---
    {
      id: 'five-note-run',
      name: '5-Note Run (1-2-3-4-5-4-3-2-1)',
      category: 'Agility',
      level: 'beginner',
      description: 'Classic vocal warmup pattern moving up in half steps.',
      targetSkill: 'agility',
      generator: (key, bpm) => {
        const patterns = [];
        for (let shift = 0; shift < 5; shift++) {
          patterns.push(...[0, 2, 4, 5, 7, 5, 4, 2, 0].map(i => key + shift + i));
        }
        return { notes: patterns, durations: Array(patterns.length).fill(0.5), restAfter: patterns.map((_, i) => i % 9 === 8 ? 1 : 0.05) };
      }
    },
    {
      id: 'trill',
      name: 'Trill Exercise',
      category: 'Agility',
      level: 'advanced',
      description: 'Rapid alternation between two adjacent notes. Builds vocal agility.',
      targetSkill: 'agility',
      generator: (key, bpm) => {
        const pattern = [];
        for (let i = 0; i < 16; i++) {
          pattern.push(key + (i % 2 === 0 ? 0 : 2));
        }
        return { notes: pattern, durations: Array(pattern.length).fill(0.25), restAfter: Array(pattern.length).fill(0) };
      }
    },

    // --- RANGE EXTENSION ---
    {
      id: 'sirens',
      name: 'Vocal Sirens',
      category: 'Range Extension',
      level: 'beginner',
      description: 'Glide smoothly from your lowest to highest note and back. Discovers and extends range.',
      targetSkill: 'range',
      generator: (key, bpm) => {
        const notes = [];
        for (let i = 0; i <= 24; i++) notes.push(key + i);
        for (let i = 23; i >= 0; i--) notes.push(key + i);
        return { notes, durations: Array(notes.length).fill(0.2), restAfter: Array(notes.length).fill(0), glide: true };
      }
    },
    {
      id: 'passaggio-smooth',
      name: 'Passaggio Smoothing',
      category: 'Range Extension',
      level: 'advanced',
      description: 'Navigate the vocal break area with smooth transitions between registers.',
      targetSkill: 'range',
      generator: (key, bpm) => {
        // Focus on the typical passaggio area
        const pattern = [0, 2, 4, 5, 7, 9, 11, 12, 14, 16, 14, 12, 11, 9, 7, 5, 4, 2, 0];
        return { notes: pattern.map(i => key + i), durations: Array(pattern.length).fill(1), restAfter: Array(pattern.length).fill(0.1) };
      }
    },

    // --- TONE QUALITY ---
    {
      id: 'vowel-modification',
      name: 'Vowel Modification',
      category: 'Tone Quality',
      level: 'intermediate',
      description: 'Sing through all vowels (Ah-Eh-Ee-Oh-Oo) on one note. Improves resonance and placement.',
      targetSkill: 'tone',
      generator: (key, bpm) => {
        return {
          notes: [key, key, key, key, key],
          durations: [2, 2, 2, 2, 2],
          restAfter: [0.5, 0.5, 0.5, 0.5, 1],
          vowels: ['Ah', 'Eh', 'Ee', 'Oh', 'Oo']
        };
      }
    },
    {
      id: 'lip-trills',
      name: 'Lip Trill Scale',
      category: 'Tone Quality',
      level: 'beginner',
      description: 'Lip trill (bubble) up and down a scale. Balances airflow and cord closure.',
      targetSkill: 'tone',
      generator: (key, bpm) => {
        const intervals = [0, 2, 4, 5, 7, 9, 11, 12, 11, 9, 7, 5, 4, 2, 0];
        return { notes: intervals.map(i => key + i), durations: Array(intervals.length).fill(0.75), restAfter: Array(intervals.length).fill(0.1) };
      }
    }
  ];

  // ===== Category Grouping =====
  function getCategories() {
    const cats = {};
    for (const ex of EXERCISES) {
      if (!cats[ex.category]) cats[ex.category] = [];
      cats[ex.category].push(ex);
    }
    return cats;
  }

  // ===== AI Exercise Selection =====
  // Recommends exercises based on user's detected weaknesses
  function recommendExercises(userStats) {
    const scores = {
      pitch: userStats.pitchAccuracy || 50,
      vibrato: userStats.vibratoControl || 50,
      breath: userStats.breathSupport || 50,
      agility: userStats.agility || 50,
      range: userStats.rangeExtent || 50,
      tone: userStats.toneQuality || 50
    };

    // Find weakest areas
    const sorted = Object.entries(scores).sort((a, b) => a[1] - b[1]);
    const weakest = sorted.slice(0, 3).map(s => s[0]);

    // Get exercises targeting weak areas, prioritized by level
    const recommended = [];
    for (const skill of weakest) {
      const matching = EXERCISES.filter(ex => ex.targetSkill === skill);
      // Select appropriate difficulty
      const avgScore = scores[skill];
      let targetLevel;
      if (avgScore < 40) targetLevel = 'beginner';
      else if (avgScore < 70) targetLevel = 'intermediate';
      else targetLevel = 'advanced';

      const levelExercises = matching.filter(ex => ex.level === targetLevel);
      if (levelExercises.length > 0) {
        recommended.push(...levelExercises);
      } else {
        recommended.push(matching[0]); // Fallback
      }
    }

    return recommended;
  }

  // ===== Exercise Runner =====
  class ExerciseRunner {
    constructor() {
      this.currentExercise = null;
      this.exerciseData = null;
      this.noteIndex = 0;
      this.noteStartTime = 0;
      this.isRunning = false;
      this.scores = [];
      this.audioCtx = null;
      this.oscillator = null;
    }

    start(exercise, startingMidi, bpm, audioCtx) {
      this.currentExercise = exercise;
      this.exerciseData = exercise.generator(startingMidi, bpm);
      this.noteIndex = 0;
      this.noteStartTime = performance.now();
      this.isRunning = true;
      this.scores = [];
      this.audioCtx = audioCtx;
      this.bpm = bpm;
      this.pitchSamples = [];
    }

    stop() {
      this.isRunning = false;
      this.stopReferenceTone();
      return this.getResults();
    }

    // Get current target note and timing info
    getCurrentTarget() {
      if (!this.isRunning || !this.exerciseData) return null;

      const data = this.exerciseData;
      if (this.noteIndex >= data.notes.length) {
        this.isRunning = false;
        return null;
      }

      const beatDuration = 60000 / this.bpm; // ms per beat
      const noteDuration = data.durations[this.noteIndex] * beatDuration;
      const restDuration = (data.restAfter[this.noteIndex] || 0) * beatDuration;
      const elapsed = performance.now() - this.noteStartTime;

      if (elapsed > noteDuration + restDuration) {
        // Move to next note
        this._finalizeNoteScore();
        this.noteIndex++;
        this.noteStartTime = performance.now();
        this.pitchSamples = [];

        if (this.noteIndex >= data.notes.length) {
          this.isRunning = false;
          return null;
        }
      }

      const isResting = elapsed > noteDuration;
      const targetMidi = data.notes[this.noteIndex];
      const targetFreq = 440 * Math.pow(2, (targetMidi - 69) / 12);
      const progress = Math.min(1, elapsed / noteDuration);

      return {
        midi: targetMidi,
        freq: targetFreq,
        note: PitchDetector.NOTE_NAMES[((targetMidi % 12) + 12) % 12],
        octave: Math.floor(targetMidi / 12) - 1,
        progress,
        isResting,
        noteIndex: this.noteIndex,
        totalNotes: data.notes.length,
        vowel: data.vowels ? data.vowels[this.noteIndex] : null,
        glide: data.glide || false
      };
    }

    // Score current pitch against target
    scorePitch(detectedFreq, targetFreq) {
      if (detectedFreq <= 0 || targetFreq <= 0) return;
      const cents = 1200 * Math.log2(detectedFreq / targetFreq);
      this.pitchSamples.push(cents);
    }

    _finalizeNoteScore() {
      if (this.pitchSamples.length < 5) {
        this.scores.push({ noteIndex: this.noteIndex, accuracy: 0, avgCents: 0, missed: true });
        return;
      }

      const absCents = this.pitchSamples.map(c => Math.abs(c));
      const avgCents = absCents.reduce((a, b) => a + b) / absCents.length;
      // Score: 100% at 0 cents, 0% at 50+ cents
      const accuracy = Math.max(0, Math.min(100, 100 - avgCents * 2));

      this.scores.push({
        noteIndex: this.noteIndex,
        accuracy: Math.round(accuracy),
        avgCents: Math.round(avgCents * 10) / 10,
        missed: false
      });
    }

    getResults() {
      if (this.scores.length === 0) return null;

      const completed = this.scores.filter(s => !s.missed);
      if (completed.length === 0) return { overallAccuracy: 0, noteScores: this.scores, grade: 'F' };

      const avgAccuracy = completed.reduce((sum, s) => sum + s.accuracy, 0) / completed.length;
      const avgCents = completed.reduce((sum, s) => sum + s.avgCents, 0) / completed.length;

      let grade;
      if (avgAccuracy >= 95) grade = 'A+';
      else if (avgAccuracy >= 90) grade = 'A';
      else if (avgAccuracy >= 85) grade = 'A-';
      else if (avgAccuracy >= 80) grade = 'B+';
      else if (avgAccuracy >= 75) grade = 'B';
      else if (avgAccuracy >= 70) grade = 'B-';
      else if (avgAccuracy >= 65) grade = 'C+';
      else if (avgAccuracy >= 60) grade = 'C';
      else if (avgAccuracy >= 55) grade = 'C-';
      else if (avgAccuracy >= 50) grade = 'D';
      else grade = 'F';

      const feedback = this._generateFeedback(avgAccuracy, avgCents, completed);

      return {
        overallAccuracy: Math.round(avgAccuracy),
        avgCentsDeviation: Math.round(avgCents * 10) / 10,
        noteScores: this.scores,
        grade,
        feedback,
        completedNotes: completed.length,
        totalNotes: this.scores.length
      };
    }

    _generateFeedback(accuracy, cents, scores) {
      const tips = [];

      if (accuracy >= 90) {
        tips.push('Excellent pitch accuracy! You are hitting notes with precision.');
      } else if (accuracy >= 75) {
        tips.push('Good work! Your pitch is solid but could be tighter.');
      } else if (accuracy >= 60) {
        tips.push('You are getting the right notes, but need more precision.');
      } else {
        tips.push('Focus on hearing each note before singing it. Try slowing down.');
      }

      // Check if consistently sharp or flat
      const signedCents = this.pitchSamples || [];
      if (signedCents.length > 10) {
        const avgSigned = signedCents.reduce((a, b) => a + b, 0) / signedCents.length;
        if (avgSigned > 10) {
          tips.push('You tend to sing SHARP. Try relaxing your throat and using more breath support.');
        } else if (avgSigned < -10) {
          tips.push('You tend to sing FLAT. Engage your diaphragm more and think of the pitch slightly higher.');
        }
      }

      // Check consistency
      const accuracies = scores.map(s => s.accuracy);
      const variance = accuracies.reduce((sum, a) => sum + (a - accuracy) ** 2, 0) / accuracies.length;
      if (Math.sqrt(variance) > 20) {
        tips.push('Your accuracy varies a lot between notes. Work on consistency.');
      }

      return tips;
    }

    // Play reference tone
    playReferenceTone(freq) {
      if (!this.audioCtx) return;
      this.stopReferenceTone();

      this.oscillator = this.audioCtx.createOscillator();
      const gain = this.audioCtx.createGain();
      this.oscillator.type = 'sine';
      this.oscillator.frequency.value = freq;
      gain.gain.value = 0.15;
      this.oscillator.connect(gain);
      gain.connect(this.audioCtx.destination);
      this.oscillator.start();
    }

    stopReferenceTone() {
      if (this.oscillator) {
        try { this.oscillator.stop(); } catch (e) {}
        this.oscillator = null;
      }
    }
  }

  // ===== Daily Tips =====
  const DAILY_TIPS = [
    { title: 'Warm Up First', text: 'Always warm up with lip trills or humming before singing. Start with the 5-Note Run exercise.' },
    { title: 'Breath Support', text: 'Sing from your diaphragm, not your throat. Place your hand on your belly and feel it expand as you breathe in.' },
    { title: 'Listen Before Singing', text: 'Play the reference tone and hear the note in your mind before you sing it. This mental rehearsal dramatically improves accuracy.' },
    { title: 'Stay Hydrated', text: 'Drink plenty of water before and during practice. Your vocal cords need moisture to function optimally.' },
    { title: 'Record Yourself', text: 'Use the recording feature to listen back to your practice. You will hear things you miss in real-time.' },
    { title: 'Posture Matters', text: 'Stand tall with shoulders relaxed. Good posture allows your diaphragm to work properly and improves resonance.' },
    { title: 'Vowel Shapes', text: 'Practice open vowels (Ah, Oh) to develop resonance. The shape of your mouth directly affects your tone quality.' },
    { title: 'The 20-Minute Rule', text: 'Short, focused practice sessions (15-20 min) are more effective than long, unfocused ones. Quality over quantity.' },
    { title: 'Pitch Visualization', text: 'Watch the pitch meter as you sing. Your brain will learn to make micro-corrections automatically.' },
    { title: 'Vibrato Tip', text: 'Natural vibrato comes from relaxed, supported singing — never force it. If you are tense, practice straight tones first.' },
    { title: 'Range Extension', text: 'To extend your range, work at the edges gradually. Vocal sirens are the best exercise for this.' },
    { title: 'Rest Days', text: 'Give your voice rest days, especially if you feel any strain. Vocal health is more important than daily streaks.' },
    { title: 'Consonant Clarity', text: 'Sharp consonants help with pitch accuracy on note onsets. Try using "Nah" or "Mah" for exercises.' },
    { title: 'Mix Voice', text: 'To find your mix voice, try the "Nay Nay" sound (like a bratty kid). This bridges chest and head voice.' }
  ];

  function getDailyTip() {
    const dayOfYear = Math.floor((Date.now() - new Date(new Date().getFullYear(), 0, 0)) / 86400000);
    return DAILY_TIPS[dayOfYear % DAILY_TIPS.length];
  }

  return {
    EXERCISES,
    getCategories,
    recommendExercises,
    ExerciseRunner,
    getDailyTip,
    DAILY_TIPS
  };

})();
