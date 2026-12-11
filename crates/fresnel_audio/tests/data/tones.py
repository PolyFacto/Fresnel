"""Writes tones.wav: the test music of fresnel_audio, a seamless 4-second loop of arpeggiated chords made by code.

Encoded into tones.ogg, the Ogg Vorbis file the tests and the audio demo read (no game audio lives in the engine's
repository):

    python tones.py
    ffmpeg -y -i tones.wav -c:a libvorbis -q:a 2 tones.ogg
"""

import math
import struct
import wave

SAMPLE_RATE = 48_000
LOOP_SECS = 4.0
# A minor, F major, C major, G major: one second each, eight notes of the chord per second.
CHORDS = [
    [57, 60, 64, 69],
    [53, 57, 60, 65],
    [48, 55, 60, 64],
    [55, 59, 62, 67],
]
NOTES_PER_CHORD = 8
NOTE_DECAY_SECS = 0.35
BASS_DECAY_SECS = 0.9
NOTE_VOLUME = 0.22
BASS_VOLUME = 0.25
ATTACK_SECS = 0.004


def frequency(midi_note):
    return 440.0 * 2.0 ** ((midi_note - 69) / 12.0)


def add_note(left, right, start, midi_note, volume, decay, pan):
    """Adds a plucked note to the loop, its tail wrapping around its end so that the loop is seamless."""
    length = len(left)
    f = frequency(midi_note)
    duration = int(decay * 6 * SAMPLE_RATE)
    for i in range(duration):
        t = i / SAMPLE_RATE
        envelope = min(1.0, t / ATTACK_SECS) * math.exp(-t / decay)
        phase = 2.0 * math.pi * f * t
        sample = volume * envelope * (math.sin(phase) + 0.3 * math.sin(2 * phase) + 0.1 * math.sin(3 * phase))
        index = (start + i) % length
        left[index] += sample * (1.0 - pan)
        right[index] += sample * pan


def main():
    length = int(LOOP_SECS * SAMPLE_RATE)
    left = [0.0] * length
    right = [0.0] * length
    chord_frames = length // len(CHORDS)
    note_frames = chord_frames // NOTES_PER_CHORD
    for chord_index, chord in enumerate(CHORDS):
        chord_start = chord_index * chord_frames
        add_note(left, right, chord_start, chord[0] - 12, BASS_VOLUME, BASS_DECAY_SECS, 0.5)
        pattern = [0, 1, 2, 3, 2, 1, 2, 3]
        for note_index, step in enumerate(pattern):
            pan = 0.3 if note_index % 2 == 0 else 0.7
            add_note(left, right, chord_start + note_index * note_frames, chord[step] + 12, NOTE_VOLUME,
                     NOTE_DECAY_SECS, pan)
    peak = max(max(abs(s) for s in left), max(abs(s) for s in right))
    scale = 0.8 / peak
    with wave.open("tones.wav", "wb") as file:
        file.setnchannels(2)
        file.setsampwidth(2)
        file.setframerate(SAMPLE_RATE)
        frames = bytearray()
        for l, r in zip(left, right):
            frames += struct.pack("<hh", int(l * scale * 32767), int(r * scale * 32767))
        file.writeframes(bytes(frames))


if __name__ == "__main__":
    main()
