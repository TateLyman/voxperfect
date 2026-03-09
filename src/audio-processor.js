/**
 * VoxPerfect — Audio Processing Pipeline
 *
 * Manages microphone input, FFT analysis, and audio routing.
 * Uses AnalyserNode for real-time frequency domain data.
 */

const AudioProcessor = (() => {

  let audioCtx = null;
  let stream = null;
  let sourceNode = null;
  let analyserNode = null;
  let analyserFreq = null;
  let gainNode = null;
  let mediaRecorder = null;
  let recordedChunks = [];
  let isRecording = false;

  const FFT_SIZE = 4096; // High resolution for pitch detection
  const SMOOTHING = 0.3;

  async function init(deviceId = null) {
    // Create audio context
    audioCtx = new (window.AudioContext || window.webkitAudioContext)({
      sampleRate: 44100
    });

    // Get microphone
    const constraints = {
      audio: {
        echoCancellation: false,  // We want raw audio
        noiseSuppression: false,
        autoGainControl: false,
        channelCount: 1,
        sampleRate: 44100
      }
    };

    if (deviceId) {
      constraints.audio.deviceId = { exact: deviceId };
    }

    stream = await navigator.mediaDevices.getUserMedia(constraints);

    // Create nodes
    sourceNode = audioCtx.createMediaStreamSource(stream);

    // Time-domain analyser (for waveform and pitch detection)
    analyserNode = audioCtx.createAnalyser();
    analyserNode.fftSize = FFT_SIZE;
    analyserNode.smoothingTimeConstant = SMOOTHING;

    // Frequency-domain analyser (for spectrogram and harmonics)
    analyserFreq = audioCtx.createAnalyser();
    analyserFreq.fftSize = FFT_SIZE;
    analyserFreq.smoothingTimeConstant = 0.5;

    // Gain for reference tone
    gainNode = audioCtx.createGain();
    gainNode.gain.value = 0.15;
    gainNode.connect(audioCtx.destination);

    // Connect: mic -> analysers (no output to speakers to prevent feedback)
    sourceNode.connect(analyserNode);
    sourceNode.connect(analyserFreq);

    return {
      sampleRate: audioCtx.sampleRate,
      fftSize: FFT_SIZE,
      frequencyBinCount: analyserNode.frequencyBinCount
    };
  }

  function getTimeDomainData() {
    if (!analyserNode) return null;
    const buffer = new Float32Array(analyserNode.fftSize);
    analyserNode.getFloatTimeDomainData(buffer);
    return buffer;
  }

  function getByteTimeDomainData() {
    if (!analyserNode) return null;
    const buffer = new Uint8Array(analyserNode.fftSize);
    analyserNode.getByteTimeDomainData(buffer);
    // Convert to -1..1 float range for waveform display
    const floatBuf = new Float32Array(buffer.length);
    for (let i = 0; i < buffer.length; i++) {
      floatBuf[i] = (buffer[i] - 128) / 128;
    }
    return floatBuf;
  }

  function getFrequencyData() {
    if (!analyserFreq) return null;
    const buffer = new Float32Array(analyserFreq.frequencyBinCount);
    analyserFreq.getFloatFrequencyData(buffer);
    return buffer;
  }

  function getFrequencyMagnitudes() {
    if (!analyserFreq) return null;
    const buffer = new Uint8Array(analyserFreq.frequencyBinCount);
    analyserFreq.getByteFrequencyData(buffer);
    // Convert to float magnitudes
    const magnitudes = new Float32Array(buffer.length);
    for (let i = 0; i < buffer.length; i++) {
      magnitudes[i] = buffer[i] / 255;
    }
    return magnitudes;
  }

  function getSampleRate() {
    return audioCtx ? audioCtx.sampleRate : 44100;
  }

  function getFFTSize() {
    return FFT_SIZE;
  }

  function getAudioContext() {
    return audioCtx;
  }

  // Reference tone generation
  let refOscillator = null;
  function playReferenceTone(frequency) {
    stopReferenceTone();
    if (!audioCtx) return;

    refOscillator = audioCtx.createOscillator();
    refOscillator.type = 'sine';
    refOscillator.frequency.value = frequency;

    const refGain = audioCtx.createGain();
    refGain.gain.value = 0;
    // Fade in
    refGain.gain.linearRampToValueAtTime(0.12, audioCtx.currentTime + 0.1);

    refOscillator.connect(refGain);
    refGain.connect(audioCtx.destination);
    refOscillator.start();

    // Store gain for fade out
    refOscillator._gainNode = refGain;
  }

  function stopReferenceTone() {
    if (refOscillator) {
      try {
        if (refOscillator._gainNode) {
          refOscillator._gainNode.gain.linearRampToValueAtTime(0, audioCtx.currentTime + 0.05);
        }
        setTimeout(() => {
          try { refOscillator.stop(); } catch (e) {}
          refOscillator = null;
        }, 60);
      } catch (e) {
        refOscillator = null;
      }
    }
  }

  // Recording
  function startRecording() {
    if (!stream) return false;
    recordedChunks = [];
    mediaRecorder = new MediaRecorder(stream, { mimeType: 'audio/webm;codecs=opus' });

    mediaRecorder.ondataavailable = (e) => {
      if (e.data.size > 0) recordedChunks.push(e.data);
    };

    mediaRecorder.start(100); // Collect data every 100ms
    isRecording = true;
    return true;
  }

  function stopRecording() {
    return new Promise((resolve) => {
      if (!mediaRecorder || mediaRecorder.state === 'inactive') {
        isRecording = false;
        resolve(null);
        return;
      }

      mediaRecorder.onstop = () => {
        const blob = new Blob(recordedChunks, { type: 'audio/webm' });
        isRecording = false;
        resolve(blob);
      };

      mediaRecorder.stop();
    });
  }

  function getRecordingState() {
    return isRecording;
  }

  // Get available input devices
  async function getInputDevices() {
    const devices = await navigator.mediaDevices.enumerateDevices();
    return devices.filter(d => d.kind === 'audioinput');
  }

  // Cleanup
  function destroy() {
    stopReferenceTone();
    if (stream) {
      stream.getTracks().forEach(t => t.stop());
      stream = null;
    }
    if (audioCtx) {
      audioCtx.close();
      audioCtx = null;
    }
    sourceNode = null;
    analyserNode = null;
    analyserFreq = null;
  }

  return {
    init,
    getTimeDomainData,
    getByteTimeDomainData,
    getFrequencyData,
    getFrequencyMagnitudes,
    getSampleRate,
    getFFTSize,
    getAudioContext,
    playReferenceTone,
    stopReferenceTone,
    startRecording,
    stopRecording,
    getRecordingState,
    getInputDevices,
    destroy
  };

})();
