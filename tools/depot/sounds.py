"""Makes the sounds of the depot's machines: python3 sounds.py <sound folder>"""
import math
import os
import random
import struct
import sys
import wave

RATE = 22050


def save(name, samples, gain=0.8):
    top = max(abs(s) for s in samples)
    data = b"".join(struct.pack("<h", int(32000 * gain * s / top)) for s in samples)
    with wave.open(os.path.join(sys.argv[1], name), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(data)


def noise(n, low, high=0.0, seed=1):
    """Noise through a low-pass (and a high-pass), each 0 to 1 per sample."""
    r, a, b, out = random.Random(seed), 0.0, 0.0, []
    for _ in range(n):
        a += low * (r.uniform(-1, 1) - a)
        b += high * (a - b)
        out.append(a - b if high else a)
    return out


def loop(samples, fade):
    """Lays the end over the start, so that it repeats without a click."""
    n = len(samples) - fade
    return [
        samples[i] * math.sqrt(i / fade) + samples[n + i] * math.sqrt(1 - i / fade) if i < fade else samples[i]
        for i in range(n)
    ]


def hum(n, freqs):
    return [sum(a * math.sin(2 * math.pi * f * i / RATE + k) for k, (f, a) in enumerate(freqs)) for i in range(n)]


def mix(*parts):
    return [sum(p) for p in zip(*parts)]


def knocks(n, times, freqs, decay, seed=3):
    out = noise(n, 0.5, seed=seed)
    env = [0.0] * n
    for t, a in times:
        s = int(t * RATE)
        for i in range(s, min(n, s + int(decay * 6 * RATE))):
            env[i] += a * math.exp(-(i - s) / (decay * RATE))
    ring = hum(n, freqs)
    return [e * (0.5 * o + r) for e, o, r in zip(env, out, ring)]


def main():
    os.makedirs(sys.argv[1], exist_ok=True)
    s = RATE
    n = int(2.2 * s)
    rattle = knocks(n, [(0.02 + k * 0.183, 0.5 + 0.3 * (k % 3)) for k in range(12)], [(410, 0.3), (930, 0.2)], 0.014)
    save("door_run.wav", loop(mix(hum(n, [(100, 0.5), (200, 0.3), (350, 0.16), (703, 0.07)]), noise(n, 0.25, 0.02), rattle), s // 5))
    save("door_stop.wav", knocks(int(0.9 * s), [(0.01, 1), (0.07, 0.5), (0.16, 0.2)], [(74, 0.9), (168, 0.5), (390, 0.2)], 0.07))
    n = int(1.1 * s)
    swell = [math.sin(math.pi * min(i / n, 1)) ** 0.7 for i in range(n)]
    save("glass.wav", [a * b for a, b in zip(mix(noise(n, 0.35, 0.05), hum(n, [(180, 0.06), (361, 0.03)])), swell)], 0.5)
    save("latch.wav", knocks(int(0.4 * s), [(0.01, 0.7), (0.09, 1)], [(620, 0.35), (1450, 0.25), (210, 0.4)], 0.016))
    n = int(1.9 * s)
    swell = [min(1, i / (0.1 * s), (n - i) / (0.2 * s)) for i in range(n)]
    save("barrier.wav", [a * b for a, b in zip(mix(hum(n, [(140, 0.5), (281, 0.3), (560, 0.12)]), noise(n, 0.2, 0.02)), swell)], 0.6)
    n = int(2.4 * s)
    save("crane.wav", loop(mix(hum(n, [(75, 0.6), (150, 0.4), (302, 0.2), (452, 0.1)]), noise(n, 0.12, 0.01)), s // 4))
    n = int(3.2 * s)
    beat = [0.75 + 0.25 * math.sin(2 * math.pi * 4.5 * i / s) for i in range(n)]
    water = mix(noise(n, 0.75, 0.12), noise(n, 0.18, 0.01, seed=9))
    save("wash.wav", loop(mix([a * b for a, b in zip(water, beat)], hum(n, [(98, 0.08), (196, 0.05)])), s // 4))
    n = int(4.2 * s)
    swell = [min(1, i / (0.3 * s), (n - i) / (0.4 * s)) for i in range(n)]
    pour = [a * (0 if i < 1.2 * s else 1) for i, a in enumerate(noise(n, 0.5, 0.1, seed=5))]
    save("coffee.wav", [a * b for a, b in zip(mix(hum(n, [(100, 0.5), (201, 0.3), (402, 0.1)]), pour), swell)], 0.5)


main()
