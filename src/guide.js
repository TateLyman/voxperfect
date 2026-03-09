/**
 * VoxPerfect — Guided Experience System
 *
 * Handles onboarding, real-time coaching messages, tooltips,
 * curriculum/leveling, and contextual help throughout the app.
 */

const Guide = (() => {

  // ===== Onboarding =====
  let onboardingComplete = false;
  let micTestInterval = null;

  function initOnboarding() {
    const overlay = document.getElementById('onboarding-overlay');
    if (!overlay) return;

    // Check if already completed
    ProgressTracker.getSetting('onboardingDone', false).then(done => {
      if (done) {
        overlay.classList.add('hidden');
        onboardingComplete = true;
      }
    });

    // Step navigation
    document.querySelectorAll('.onboard-next').forEach(btn => {
      btn.addEventListener('click', () => {
        const next = btn.dataset.next;
        goToStep(parseInt(next));
      });
    });

    document.querySelectorAll('.onboard-back').forEach(btn => {
      btn.addEventListener('click', () => {
        const back = btn.dataset.back;
        goToStep(parseInt(back));
      });
    });

    // Mic test button
    const micBtn = document.getElementById('onboard-mic-btn');
    if (micBtn) {
      micBtn.addEventListener('click', async () => {
        try {
          micBtn.textContent = 'Connecting...';
          micBtn.disabled = true;
          await AudioProcessor.init();

          const status = document.getElementById('onboard-mic-status');
          status.textContent = 'Microphone connected! Sing or speak to see the level meter move.';
          status.classList.add('success');
          micBtn.textContent = 'Microphone Connected';

          // Show live level
          micTestInterval = setInterval(() => {
            const data = AudioProcessor.getTimeDomainData();
            if (data) {
              const rms = VocalAnalysis.calculateRMS(data);
              const db = VocalAnalysis.rmsToDb(rms);
              const pct = Math.max(0, Math.min(100, (db + 70) / 50 * 100));
              const fill = document.getElementById('onboard-mic-level');
              if (fill) fill.style.width = pct + '%';
            }
          }, 50);

          // Auto-advance after 2 seconds
          setTimeout(() => {
            goToStep(3);
            if (micTestInterval) clearInterval(micTestInterval);
          }, 2500);

        } catch (err) {
          micBtn.textContent = 'Try Again';
          micBtn.disabled = false;
          const status = document.getElementById('onboard-mic-status');
          status.textContent = 'Could not access microphone. Please allow access in your browser settings and try again.';
        }
      });
    }

    // Voice type selection
    document.querySelectorAll('.voice-choice').forEach(btn => {
      btn.addEventListener('click', () => {
        document.querySelectorAll('.voice-choice').forEach(b => b.classList.remove('selected'));
        btn.classList.add('selected');
      });
    });

    // Finish button
    const finishBtn = document.getElementById('onboard-finish');
    if (finishBtn) {
      finishBtn.addEventListener('click', () => {
        // Save voice type
        const selected = document.querySelector('.voice-choice.selected');
        if (selected) {
          const vtype = selected.dataset.type;
          ProgressTracker.saveSetting('voiceType', vtype);
          // Update settings UI
          document.querySelectorAll('.voice-btn').forEach(b => {
            b.classList.toggle('active', b.dataset.type === vtype);
          });
        }

        // Mark complete
        ProgressTracker.saveSetting('onboardingDone', true);
        onboardingComplete = true;
        overlay.classList.add('hidden');

        // Clean up mic test
        if (micTestInterval) clearInterval(micTestInterval);
        AudioProcessor.destroy();

        // Show training guide on first visit
        showTrainGuide();

        // Send first coach message
        addCoachMessage("Great setup! Let's start with a quick warm-up. Head to the <strong>Train</strong> tab and click <strong>Start Microphone</strong>. Then just sing any comfortable note — I'll analyze your voice and tell you what to work on first.");
      });
    }

    // Reset onboarding button
    const resetBtn = document.getElementById('btn-reset-onboarding');
    if (resetBtn) {
      resetBtn.addEventListener('click', () => {
        ProgressTracker.saveSetting('onboardingDone', false);
        overlay.classList.remove('hidden');
        goToStep(1);
      });
    }
  }

  function goToStep(num) {
    document.querySelectorAll('.onboard-step').forEach(step => {
      step.classList.toggle('active', parseInt(step.dataset.step) === num);
    });
  }

  // ===== Training Guide =====
  function showTrainGuide() {
    ProgressTracker.getSetting('trainGuideSeen', false).then(seen => {
      if (seen) return;
      const guide = document.getElementById('train-guide');
      if (guide) guide.style.display = 'block';
    });

    const dismissBtn = document.getElementById('dismiss-train-guide');
    if (dismissBtn) {
      dismissBtn.addEventListener('click', () => {
        const guide = document.getElementById('train-guide');
        if (guide) guide.style.display = 'none';
        ProgressTracker.saveSetting('trainGuideSeen', true);
      });
    }
  }

  // ===== AI Coach Messages =====
  const MAX_MESSAGES = 5;
  let lastCoachTime = 0;
  let coachCooldown = 8000; // Minimum ms between messages

  function initCoach() {
    const toggle = document.getElementById('coach-toggle');
    const panel = document.getElementById('coach-panel');
    if (toggle && panel) {
      toggle.addEventListener('click', (e) => {
        e.stopPropagation();
        panel.classList.toggle('minimized');
        toggle.textContent = panel.classList.contains('minimized') ? '+' : '\u2212';
      });

      // Click header to toggle too
      const header = panel.querySelector('.coach-header');
      header.addEventListener('click', () => {
        panel.classList.toggle('minimized');
        toggle.textContent = panel.classList.contains('minimized') ? '+' : '\u2212';
      });
    }
  }

  function addCoachMessage(html) {
    const container = document.getElementById('coach-messages');
    if (!container) return;

    const msg = document.createElement('div');
    msg.className = 'coach-msg';
    msg.innerHTML = `<p>${html}</p>`;
    container.appendChild(msg);

    // Remove old messages
    while (container.children.length > MAX_MESSAGES) {
      container.removeChild(container.firstChild);
    }

    // Scroll to bottom
    container.scrollTop = container.scrollHeight;

    // Make sure panel is visible
    const panel = document.getElementById('coach-panel');
    if (panel) panel.classList.remove('minimized');
    const toggle = document.getElementById('coach-toggle');
    if (toggle) toggle.textContent = '\u2212';

    lastCoachTime = Date.now();
  }

  // Real-time coaching based on vocal analysis
  let coachState = {
    sharpCount: 0,
    flatCount: 0,
    goodCount: 0,
    lastPitchAdvice: 0,
    lastBreathAdvice: 0,
    lastVibratoAdvice: 0,
    lastClarityAdvice: 0,
    hasGivenFirstNote: false,
    hasGivenRangeAdvice: false,
    totalSamples: 0
  };

  function coachAnalyze(pitchInfo, vibrato, breath, harmonics, accuracy) {
    if (!pitchInfo || Date.now() - lastCoachTime < coachCooldown) return;

    coachState.totalSamples++;

    // First note detected
    if (!coachState.hasGivenFirstNote && pitchInfo.pitch > 0) {
      coachState.hasGivenFirstNote = true;
      const noteInfo = PitchDetector.freqToNote(pitchInfo.pitch);
      if (noteInfo) {
        addCoachMessage(`I can hear you! You're singing a <strong>${noteInfo.note}${noteInfo.octave}</strong> at ${pitchInfo.pitch.toFixed(0)} Hz. Try holding it steady and watch the pitch meter — aim to keep the needle centered on the white line.`);
      }
      return;
    }

    // Track sharp/flat tendency
    if (pitchInfo.cents !== undefined) {
      if (pitchInfo.cents > 15) coachState.sharpCount++;
      else if (pitchInfo.cents < -15) coachState.flatCount++;
      else coachState.goodCount++;
    }

    // Pitch tendency advice (every 15 seconds minimum)
    if (coachState.totalSamples > 120 && Date.now() - coachState.lastPitchAdvice > 15000) {
      const total = coachState.sharpCount + coachState.flatCount + coachState.goodCount;
      if (total > 50) {
        if (coachState.sharpCount > total * 0.4 && coachState.sharpCount > coachState.flatCount * 2) {
          addCoachMessage("You're trending <strong>sharp</strong> (too high). Try this: relax your jaw, lower your larynx slightly, and think of sending the sound downward into your chest. Also make sure you're not tensing your throat.");
          coachState.lastPitchAdvice = Date.now();
          coachState.sharpCount = 0;
          coachState.flatCount = 0;
          coachState.goodCount = 0;
          return;
        }
        if (coachState.flatCount > total * 0.4 && coachState.flatCount > coachState.sharpCount * 2) {
          addCoachMessage("You're trending <strong>flat</strong> (too low). Try engaging your diaphragm more — push from your belly, not your throat. Imagine the note is slightly higher than you think. Think of the pitch \"lifting\" upward.");
          coachState.lastPitchAdvice = Date.now();
          coachState.sharpCount = 0;
          coachState.flatCount = 0;
          coachState.goodCount = 0;
          return;
        }
        if (coachState.goodCount > total * 0.6) {
          addCoachMessage("Your pitch accuracy is looking <strong>great</strong>! You're staying centered. Keep it up — consistency is what builds muscle memory.");
          coachState.lastPitchAdvice = Date.now();
          coachState.sharpCount = 0;
          coachState.flatCount = 0;
          coachState.goodCount = 0;
          return;
        }
      }
    }

    // Breath support advice
    if (breath && breath.overall < 0.4 && Date.now() - coachState.lastBreathAdvice > 20000 && coachState.totalSamples > 180) {
      addCoachMessage("<strong>Breath support tip:</strong> Your volume is fluctuating. Place one hand on your belly. When you breathe in, your belly should push out (not your chest). When you sing, maintain that outward pressure — this creates steady airflow and stable tone.");
      coachState.lastBreathAdvice = Date.now();
      return;
    }

    // Vibrato advice
    if (vibrato && Date.now() - coachState.lastVibratoAdvice > 25000 && coachState.totalSamples > 300) {
      if (vibrato.detected && vibrato.rate > 8) {
        addCoachMessage("<strong>Vibrato tip:</strong> Your vibrato is a bit fast (>8 Hz), which can sound nervous. Try slowing it down by relaxing your throat and jaw. Practice holding a straight tone first, then gradually let vibrato happen naturally.");
        coachState.lastVibratoAdvice = Date.now();
        return;
      }
      if (vibrato.detected && vibrato.extent > 100) {
        addCoachMessage("<strong>Vibrato tip:</strong> Your vibrato is quite wide. Try narrowing it for more control. Start with a straight tone, then add just a slight wobble. Think of it as a gentle shimmer, not a wide swing.");
        coachState.lastVibratoAdvice = Date.now();
        return;
      }
      if (vibrato.detected && vibrato.rate >= 4.5 && vibrato.rate <= 7 && vibrato.extent >= 25 && vibrato.extent <= 80) {
        addCoachMessage("Your <strong>vibrato</strong> sounds healthy! Rate of " + vibrato.rate.toFixed(1) + " Hz with " + vibrato.extent.toFixed(0) + " cents of swing is right in the sweet spot.");
        coachState.lastVibratoAdvice = Date.now();
        return;
      }
    }

    // Tone clarity advice
    if (harmonics && Date.now() - coachState.lastClarityAdvice > 25000 && coachState.totalSamples > 240) {
      if (harmonics.hnr < 8) {
        addCoachMessage("<strong>Tone tip:</strong> Your voice sounds quite breathy. Try bringing your vocal cords closer together (not squeezing — just firmer). Say \"Hmm\" and feel the buzz, then open into \"Hmm-aah\". That buzz is cord closure.");
        coachState.lastClarityAdvice = Date.now();
        return;
      }
      if (harmonics.richness < 0.2) {
        addCoachMessage("<strong>Resonance tip:</strong> Your tone could use more richness. Try opening the back of your throat more (like a yawn) while keeping your mouth shape focused. This creates more space for overtones to resonate.");
        coachState.lastClarityAdvice = Date.now();
        return;
      }
    }
  }

  function resetCoachState() {
    coachState = {
      sharpCount: 0, flatCount: 0, goodCount: 0,
      lastPitchAdvice: 0, lastBreathAdvice: 0,
      lastVibratoAdvice: 0, lastClarityAdvice: 0,
      hasGivenFirstNote: false, hasGivenRangeAdvice: false,
      totalSamples: 0
    };
  }

  // ===== Tooltip System =====
  function initTooltips() {
    const tooltip = document.getElementById('tooltip');
    if (!tooltip) return;

    const content = tooltip.querySelector('.tooltip-content');

    document.querySelectorAll('[data-tip]').forEach(el => {
      el.addEventListener('mouseenter', (e) => {
        const tip = el.dataset.tip;
        if (!tip) return;

        content.textContent = tip;
        tooltip.style.display = 'block';

        const rect = el.getBoundingClientRect();
        const tipRect = tooltip.getBoundingClientRect();

        let left = rect.left + rect.width / 2 - tipRect.width / 2;
        let top = rect.top - tipRect.height - 10;

        // Keep on screen
        if (left < 10) left = 10;
        if (left + tipRect.width > window.innerWidth - 10) left = window.innerWidth - tipRect.width - 10;
        if (top < 10) top = rect.bottom + 10; // Show below if no room above

        tooltip.style.left = left + 'px';
        tooltip.style.top = top + 'px';
      });

      el.addEventListener('mouseleave', () => {
        tooltip.style.display = 'none';
      });
    });
  }

  // ===== Curriculum / Leveling =====
  const LEVELS = [
    { name: 'Beginner', xpRequired: 0 },
    { name: 'Novice', xpRequired: 100 },
    { name: 'Developing', xpRequired: 300 },
    { name: 'Intermediate', xpRequired: 600 },
    { name: 'Skilled', xpRequired: 1000 },
    { name: 'Advanced', xpRequired: 1600 },
    { name: 'Expert', xpRequired: 2500 },
    { name: 'Master', xpRequired: 4000 },
    { name: 'Virtuoso', xpRequired: 6000 },
    { name: 'Perfect Voice', xpRequired: 10000 }
  ];

  const CURRICULUM = [
    { title: 'Vocal Range Discovery', desc: 'Sing from your lowest to highest note so we can map your range', exercise: 'sirens', xp: 20 },
    { title: 'Pitch Accuracy Basics', desc: 'Hold a single note steady — focus on keeping the needle centered', exercise: 'single-note', xp: 15 },
    { title: 'Major Scale Warm-Up', desc: 'Sing up a major scale, matching each note as precisely as you can', exercise: 'major-scale-up', xp: 20 },
    { title: 'Descending Scale Control', desc: 'Maintain pitch accuracy on the way down — don\'t let gravity pull you flat', exercise: 'major-scale-down', xp: 20 },
    { title: 'Breath Capacity Builder', desc: 'Hold a single note as long as possible with steady volume', exercise: 'sustained-note', xp: 25 },
    { title: 'Staccato Precision', desc: 'Short, detached notes up a scale — trains diaphragm engagement', exercise: 'staccato', xp: 25 },
    { title: 'Lip Trill Warm-Up', desc: 'Lip trill up and down a scale — balances airflow and cord closure', exercise: 'lip-trills', xp: 20 },
    { title: 'Interval Training: Thirds', desc: 'Sing major and minor thirds to build your interval recognition', exercise: 'interval-thirds', xp: 30 },
    { title: 'Five-Note Agility Run', desc: 'The classic 1-2-3-4-5-4-3-2-1 pattern, moving up in half steps', exercise: 'five-note-run', xp: 30 },
    { title: 'Straight Tone Mastery', desc: 'Hold a note with zero vibrato — pure pitch stability training', exercise: 'straight-tone', xp: 25 },
    { title: 'Chromatic Challenge', desc: 'Sing every semitone up and back down — tests fine pitch discrimination', exercise: 'chromatic', xp: 35 },
    { title: 'Arpeggio Flow', desc: 'Sing broken major chords smoothly up and down', exercise: 'arpeggios', xp: 30 },
    { title: 'Interval Training: Fifths', desc: 'Perfect fifths strengthen your harmonic awareness', exercise: 'interval-fifths', xp: 35 },
    { title: 'Vowel Resonance Work', desc: 'Cycle through all vowels on one note to develop resonance and placement', exercise: 'vowel-modification', xp: 30 },
    { title: 'Straight to Vibrato', desc: 'Start with a straight tone, then add controlled vibrato', exercise: 'add-vibrato', xp: 35 },
    { title: 'Octave Leap Challenge', desc: 'Jump a full octave accurately — tests large interval control', exercise: 'octave-leap', xp: 40 },
    { title: 'Messa di Voce', desc: 'The ultimate breath control: soft to loud to soft on one note', exercise: 'messa-di-voce', xp: 45 },
    { title: 'Passaggio Navigation', desc: 'Smooth transitions through your vocal break area', exercise: 'passaggio-smooth', xp: 45 },
    { title: 'Trill Mastery', desc: 'Rapid alternation between adjacent notes — peak vocal agility', exercise: 'trill', xp: 50 },
    { title: 'Vibrato Speed Control', desc: 'Vary your vibrato speed from slow to fast with precision', exercise: 'vibrato-speed', xp: 50 }
  ];

  // Exercise how-to instructions
  const HOW_TO = {
    'single-note': '<strong>How to do this:</strong> Pick any comfortable note. Sing "Ahh" and hold it for the full duration. Watch the pitch meter above — your goal is to keep the needle perfectly centered on the white line. Don\'t worry about which note, just keep it steady.',
    'major-scale-up': '<strong>How to do this:</strong> You\'ll hear a reference tone for each note. Match it with "La" or "Ah". Go up the scale one note at a time: Do-Re-Mi-Fa-Sol-La-Ti-Do. Listen to each tone before you sing it.',
    'major-scale-down': '<strong>How to do this:</strong> Same as ascending, but in reverse. Coming down is trickier — you tend to go flat. Think of each note as being slightly higher than you think it is.',
    'chromatic': '<strong>How to do this:</strong> Sing every half-step up, then back down. Use "Nah" for each note. This is hard! Go slowly at first. Each note is just a tiny bit higher/lower than the last.',
    'interval-thirds': '<strong>How to do this:</strong> Sing pairs of notes a third apart. Listen to the reference tone, match the lower note, then jump up to the higher one. Thirds are the backbone of harmony.',
    'interval-fifths': '<strong>How to do this:</strong> Sing pairs of notes a fifth apart (like the first two notes of "Twinkle Twinkle"). The fifth is a strong, stable interval — it should feel natural.',
    'arpeggios': '<strong>How to do this:</strong> Sing the notes of a chord one at a time: root, third, fifth, octave, then back down. Use "Ah" and keep each note clear and connected.',
    'octave-leap': '<strong>How to do this:</strong> Sing a note, then jump a full octave higher and back. The trick is to not scoop — hit the high note cleanly. Use good breath support for the jump.',
    'straight-tone': '<strong>How to do this:</strong> Sing one note and hold it as steady as possible with NO vibrato. This is harder than it sounds! Focus on steady breath pressure and a relaxed throat.',
    'add-vibrato': '<strong>How to do this:</strong> Start with a straight tone (no vibrato) for the first half, then gradually let vibrato come in naturally for the second half. Don\'t force it — let it happen.',
    'vibrato-speed': '<strong>How to do this:</strong> You\'ll hold three notes. On the first, use slow vibrato (~4 Hz). On the second, medium (~5.5 Hz). On the third, faster (~7 Hz). This develops vibrato control.',
    'sustained-note': '<strong>How to do this:</strong> Take a deep belly breath and hold a comfortable note for as long as you can. Focus on keeping the volume and pitch steady. Time yourself — try to beat your record!',
    'messa-di-voce': '<strong>How to do this:</strong> Start singing very softly (pianissimo). Gradually get louder until you\'re at full volume (fortissimo). Then gradually get softer again back to a whisper. All on one note. This is the hardest breath exercise there is.',
    'staccato': '<strong>How to do this:</strong> Sing short, detached notes going up a scale. Each note should be a quick "Ha!" with space between. Feel your diaphragm bounce with each note.',
    'five-note-run': '<strong>How to do this:</strong> Sing 1-2-3-4-5-4-3-2-1 on "Mah" or "Nah". After each round, the pattern moves up a half step. This is the most common vocal warm-up in the world.',
    'trill': '<strong>How to do this:</strong> Alternate rapidly between two adjacent notes. Start slow and gradually speed up. Use "Ah" and keep your jaw relaxed. This builds serious vocal agility.',
    'sirens': '<strong>How to do this:</strong> Glide from your lowest possible note to your highest, then back down. Don\'t worry about specific notes — just slide smoothly like a siren. Use "Woo" or "Ee".',
    'passaggio-smooth': '<strong>How to do this:</strong> Sing slowly through the middle of your range where your voice wants to "break" between chest and head voice. Use "Mum" and try to make the transition invisible.',
    'vowel-modification': '<strong>How to do this:</strong> Hold one comfortable note and cycle through: "Ah" → "Eh" → "Ee" → "Oh" → "Oo". Keep the pitch steady while changing only the vowel shape. This develops resonance.',
    'lip-trills': '<strong>How to do this:</strong> Press your lips loosely together and blow air to make them vibrate (like a motorboat). While doing this lip trill, go up and down the scale. If your lips stop buzzing, you need more airflow.'
  };

  async function updateCurriculum() {
    const xp = await ProgressTracker.getSetting('xp', 0);
    const lessonIdx = await ProgressTracker.getSetting('currentLesson', 0);

    // Update level
    let currentLevel = LEVELS[0];
    let nextLevel = LEVELS[1];
    for (let i = LEVELS.length - 1; i >= 0; i--) {
      if (xp >= LEVELS[i].xpRequired) {
        currentLevel = LEVELS[i];
        nextLevel = LEVELS[Math.min(i + 1, LEVELS.length - 1)];
        break;
      }
    }

    const levelEl = document.getElementById('user-level');
    if (levelEl) levelEl.textContent = currentLevel.name;

    const xpFill = document.getElementById('xp-fill');
    const xpLabel = document.getElementById('xp-label');
    if (xpFill && xpLabel) {
      const progress = nextLevel.xpRequired > currentLevel.xpRequired
        ? (xp - currentLevel.xpRequired) / (nextLevel.xpRequired - currentLevel.xpRequired) * 100
        : 100;
      xpFill.style.width = Math.min(100, progress) + '%';
      xpLabel.textContent = `${xp} / ${nextLevel.xpRequired} XP`;
    }

    // Update next lesson
    const lesson = CURRICULUM[Math.min(lessonIdx, CURRICULUM.length - 1)];
    const titleEl = document.getElementById('next-lesson-title');
    const descEl = document.getElementById('next-lesson-desc');
    if (titleEl) titleEl.textContent = lesson.title;
    if (descEl) descEl.textContent = lesson.desc;

    return { xp, lessonIdx, currentLevel, lesson };
  }

  async function completeLesson() {
    let xp = await ProgressTracker.getSetting('xp', 0);
    let lessonIdx = await ProgressTracker.getSetting('currentLesson', 0);

    const lesson = CURRICULUM[Math.min(lessonIdx, CURRICULUM.length - 1)];
    xp += lesson.xp;
    lessonIdx = Math.min(lessonIdx + 1, CURRICULUM.length - 1);

    await ProgressTracker.saveSetting('xp', xp);
    await ProgressTracker.saveSetting('currentLesson', lessonIdx);

    const nextLesson = CURRICULUM[lessonIdx];
    addCoachMessage(`Lesson complete! You earned <strong>${lesson.xp} XP</strong>. Next up: <strong>${nextLesson.title}</strong> — ${nextLesson.desc}`);

    await updateCurriculum();
  }

  function getHowTo(exerciseId) {
    return HOW_TO[exerciseId] || '<strong>How to do this:</strong> Follow the notes shown on the staff above. The highlighted note is the one you should be singing. A reference tone will play to help you match the pitch. Focus on accuracy over speed.';
  }

  // ===== Init All =====
  function init() {
    initOnboarding();
    initCoach();
    initTooltips();
    showTrainGuide();
  }

  return {
    init,
    addCoachMessage,
    coachAnalyze,
    resetCoachState,
    updateCurriculum,
    completeLesson,
    getHowTo,
    showTrainGuide,
    CURRICULUM,
    LEVELS
  };

})();
