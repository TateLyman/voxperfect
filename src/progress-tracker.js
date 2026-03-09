/**
 * VoxPerfect — Progress Tracking with IndexedDB
 *
 * Persistent storage for:
 * - Session history with detailed metrics
 * - Vocal range discoveries
 * - Pitch accuracy trends
 * - Exercise scores
 * - Streak tracking
 */

const ProgressTracker = (() => {

  const DB_NAME = 'voxperfect';
  const DB_VERSION = 1;
  let db = null;

  // ===== IndexedDB Setup =====
  function init() {
    return new Promise((resolve, reject) => {
      const request = indexedDB.open(DB_NAME, DB_VERSION);

      request.onupgradeneeded = (event) => {
        const database = event.target.result;

        if (!database.objectStoreNames.contains('sessions')) {
          const sessions = database.createObjectStore('sessions', { keyPath: 'id', autoIncrement: true });
          sessions.createIndex('date', 'date');
        }

        if (!database.objectStoreNames.contains('pitchSamples')) {
          const samples = database.createObjectStore('pitchSamples', { keyPath: 'id', autoIncrement: true });
          samples.createIndex('sessionId', 'sessionId');
        }

        if (!database.objectStoreNames.contains('exerciseScores')) {
          const exercises = database.createObjectStore('exerciseScores', { keyPath: 'id', autoIncrement: true });
          exercises.createIndex('exerciseId', 'exerciseId');
          exercises.createIndex('date', 'date');
        }

        if (!database.objectStoreNames.contains('settings')) {
          database.createObjectStore('settings', { keyPath: 'key' });
        }
      };

      request.onsuccess = (event) => {
        db = event.target.result;
        resolve(db);
      };

      request.onerror = (event) => {
        console.error('IndexedDB error:', event.target.error);
        reject(event.target.error);
      };
    });
  }

  // ===== Session Management =====
  function saveSession(sessionData) {
    return new Promise((resolve, reject) => {
      if (!db) { resolve(null); return; }
      const tx = db.transaction('sessions', 'readwrite');
      const store = tx.objectStore('sessions');
      const record = {
        date: new Date().toISOString(),
        duration: sessionData.duration || 0,
        avgAccuracy: sessionData.avgAccuracy || 0,
        avgCentsDeviation: sessionData.avgCentsDeviation || 0,
        lowestNote: sessionData.lowestNote || null,
        highestNote: sessionData.highestNote || null,
        lowestMidi: sessionData.lowestMidi || null,
        highestMidi: sessionData.highestMidi || null,
        vibratoRate: sessionData.vibratoRate || 0,
        vibratoExtent: sessionData.vibratoExtent || 0,
        toneQuality: sessionData.toneQuality || 0,
        breathSupport: sessionData.breathSupport || 0,
        harmonicsRichness: sessionData.harmonicsRichness || 0,
        exercisesCompleted: sessionData.exercisesCompleted || 0,
        notes: sessionData.notes || {}
      };
      const req = store.add(record);
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => reject(req.error);
    });
  }

  function getSessions(limit = 100) {
    return new Promise((resolve, reject) => {
      if (!db) { resolve([]); return; }
      const tx = db.transaction('sessions', 'readonly');
      const store = tx.objectStore('sessions');
      const index = store.index('date');
      const request = index.openCursor(null, 'prev');
      const results = [];

      request.onsuccess = (event) => {
        const cursor = event.target.result;
        if (cursor && results.length < limit) {
          results.push(cursor.value);
          cursor.continue();
        } else {
          resolve(results);
        }
      };
      request.onerror = () => reject(request.error);
    });
  }

  // ===== Exercise Scores =====
  function saveExerciseScore(exerciseId, score) {
    return new Promise((resolve, reject) => {
      if (!db) { resolve(null); return; }
      const tx = db.transaction('exerciseScores', 'readwrite');
      const store = tx.objectStore('exerciseScores');
      const record = {
        exerciseId,
        date: new Date().toISOString(),
        accuracy: score.overallAccuracy,
        grade: score.grade,
        avgCents: score.avgCentsDeviation,
        feedback: score.feedback
      };
      const req = store.add(record);
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => reject(req.error);
    });
  }

  function getExerciseScores(exerciseId) {
    return new Promise((resolve, reject) => {
      if (!db) { resolve([]); return; }
      const tx = db.transaction('exerciseScores', 'readonly');
      const store = tx.objectStore('exerciseScores');
      const index = store.index('exerciseId');
      const request = index.getAll(exerciseId);

      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
  }

  // ===== Settings =====
  function saveSetting(key, value) {
    return new Promise((resolve, reject) => {
      if (!db) { resolve(); return; }
      const tx = db.transaction('settings', 'readwrite');
      const store = tx.objectStore('settings');
      store.put({ key, value });
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
    });
  }

  function getSetting(key, defaultValue = null) {
    return new Promise((resolve, reject) => {
      if (!db) { resolve(defaultValue); return; }
      const tx = db.transaction('settings', 'readonly');
      const store = tx.objectStore('settings');
      const req = store.get(key);
      req.onsuccess = () => resolve(req.result ? req.result.value : defaultValue);
      req.onerror = () => reject(req.error);
    });
  }

  // ===== Statistics =====
  async function getStats() {
    const sessions = await getSessions(1000);

    if (sessions.length === 0) {
      return {
        totalSessions: 0,
        streak: 0,
        avgAccuracy: 0,
        bestAccuracy: 0,
        lowestMidi: null,
        highestMidi: null,
        rangeLabel: '--',
        recentTrend: 'none'
      };
    }

    // Calculate streak
    let streak = 0;
    const today = new Date();
    today.setHours(0, 0, 0, 0);

    const sessionDays = new Set(
      sessions.map(s => {
        const d = new Date(s.date);
        d.setHours(0, 0, 0, 0);
        return d.getTime();
      })
    );

    for (let i = 0; i < 365; i++) {
      const checkDate = new Date(today);
      checkDate.setDate(checkDate.getDate() - i);
      if (sessionDays.has(checkDate.getTime())) {
        streak++;
      } else if (i > 0) { // Don't break on today if no session yet
        break;
      }
    }

    // Vocal range
    let lowestMidi = Infinity;
    let highestMidi = -Infinity;
    for (const s of sessions) {
      if (s.lowestMidi && s.lowestMidi < lowestMidi) lowestMidi = s.lowestMidi;
      if (s.highestMidi && s.highestMidi > highestMidi) highestMidi = s.highestMidi;
    }

    let rangeLabel = '--';
    if (lowestMidi < Infinity && highestMidi > -Infinity) {
      const lowNote = PitchDetector.freqToNote(440 * Math.pow(2, (lowestMidi - 69) / 12));
      const highNote = PitchDetector.freqToNote(440 * Math.pow(2, (highestMidi - 69) / 12));
      if (lowNote && highNote) {
        rangeLabel = `${lowNote.note}${lowNote.octave} - ${highNote.note}${highNote.octave}`;
      }
    }

    // Accuracy
    const accuracies = sessions.filter(s => s.avgAccuracy > 0).map(s => s.avgAccuracy);
    const avgAccuracy = accuracies.length > 0 ? accuracies.reduce((a, b) => a + b) / accuracies.length : 0;
    const bestAccuracy = accuracies.length > 0 ? Math.max(...accuracies) : 0;

    // Trend (last 10 vs previous 10)
    let recentTrend = 'none';
    if (accuracies.length >= 10) {
      const recent = accuracies.slice(0, 5).reduce((a, b) => a + b) / 5;
      const earlier = accuracies.slice(5, 10).reduce((a, b) => a + b) / 5;
      if (recent > earlier + 2) recentTrend = 'improving';
      else if (recent < earlier - 2) recentTrend = 'declining';
      else recentTrend = 'stable';
    }

    return {
      totalSessions: sessions.length,
      streak,
      avgAccuracy: Math.round(avgAccuracy * 10) / 10,
      bestAccuracy: Math.round(bestAccuracy * 10) / 10,
      lowestMidi: lowestMidi < Infinity ? lowestMidi : null,
      highestMidi: highestMidi > -Infinity ? highestMidi : null,
      rangeLabel,
      recentTrend
    };
  }

  // Get data for progress charts
  async function getProgressData(type = 'accuracy') {
    const sessions = await getSessions(50);
    sessions.reverse(); // Chronological order

    switch (type) {
      case 'accuracy':
        return sessions
          .filter(s => s.avgAccuracy > 0)
          .map((s, i) => ({
            label: new Date(s.date).toLocaleDateString('en', { month: 'short', day: 'numeric' }),
            value: s.avgAccuracy
          }));

      case 'range':
        return sessions
          .filter(s => s.lowestMidi && s.highestMidi)
          .map(s => ({
            label: new Date(s.date).toLocaleDateString('en', { month: 'short', day: 'numeric' }),
            value: s.highestMidi - s.lowestMidi // Range in semitones
          }));

      case 'tone':
        return sessions
          .filter(s => s.toneQuality > 0)
          .map(s => ({
            label: new Date(s.date).toLocaleDateString('en', { month: 'short', day: 'numeric' }),
            value: s.toneQuality
          }));

      case 'sessions':
        // Sessions per week
        const weeks = {};
        for (const s of sessions) {
          const date = new Date(s.date);
          const weekStart = new Date(date);
          weekStart.setDate(weekStart.getDate() - weekStart.getDay());
          const key = weekStart.toLocaleDateString('en', { month: 'short', day: 'numeric' });
          weeks[key] = (weeks[key] || 0) + 1;
        }
        return Object.entries(weeks).map(([label, value]) => ({ label, value }));

      default:
        return [];
    }
  }

  // ===== Clear All Data =====
  function clearAllData() {
    return new Promise((resolve, reject) => {
      if (!db) { resolve(); return; }
      const storeNames = ['sessions', 'pitchSamples', 'exerciseScores', 'settings'];
      const tx = db.transaction(storeNames, 'readwrite');
      for (const name of storeNames) {
        tx.objectStore(name).clear();
      }
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
    });
  }

  // ===== Export Data =====
  async function exportData() {
    const sessions = await getSessions(10000);
    const data = {
      exportDate: new Date().toISOString(),
      app: 'VoxPerfect',
      sessions
    };
    const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `voxperfect-data-${new Date().toISOString().slice(0, 10)}.json`;
    a.click();
    URL.revokeObjectURL(url);
  }

  return {
    init,
    saveSession,
    getSessions,
    saveExerciseScore,
    getExerciseScores,
    saveSetting,
    getSetting,
    getStats,
    getProgressData,
    clearAllData,
    exportData
  };

})();
