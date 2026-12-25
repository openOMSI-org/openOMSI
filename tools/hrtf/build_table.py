#!/usr/bin/env python3
"""Make crates/omsi-audio/data/hrtf.bin from the SADIE II database's KU100 (subject D1).

usage: build_table.py <D1_HRIR_WAV/48K_24bit> <hrtf.bin>      (needs numpy)

The left ear only (the dummy head is symmetric: the right ear is the mirrored direction),
minimum phase - the mixer makes the delay between the ears itself, so that two directions can
be blended without combing - and equalised by the average over all directions, so that a sound
keeps its timbre and only its direction is added.
"""
import re, sys, wave
from pathlib import Path
import numpy as np

TAPS, FFT = 96, 1024
AZ = np.arange(0, 360, 10)          # clockwise from straight ahead
EL = np.arange(-45, 91, 15)


def read(path):
    with wave.open(str(path)) as w:
        raw = np.frombuffer(w.readframes(w.getnframes()), np.uint8).reshape(-1, w.getnchannels(), 3)
        assert w.getframerate() == 48000
    v = raw[..., 0].astype(np.int32) | raw[..., 1].astype(np.int32) << 8 | raw[..., 2].astype(np.int32) << 16
    return np.where(v >= 1 << 23, v - (1 << 24), v)[:, 0] / float(1 << 23)


def unit(az, el):
    az, el = np.radians(az), np.radians(el)
    return np.stack([np.sin(az) * np.cos(el), np.cos(az) * np.cos(el), np.sin(el)], -1)


def smooth(db):
    """A third of an octave: the ear hears no finer, and 96 taps hold no finer."""
    f = np.arange(len(db))
    c = np.concatenate([[0], np.cumsum(db)])
    lo = np.floor(f * 2 ** (-1 / 6)).astype(int)
    hi = np.minimum(np.ceil(f * 2 ** (1 / 6)).astype(int) + 1, len(db))
    return (c[hi] - c[lo]) / (hi - lo)


def minimum_phase(mag):
    full = np.concatenate([mag, mag[-2:0:-1]])
    cep = np.fft.ifft(np.log(np.maximum(full, 1e-5))).real
    fold = np.zeros(FFT)
    fold[0] = fold[FFT // 2] = 1
    fold[1 : FFT // 2] = 2
    return np.fft.ifft(np.exp(np.fft.fft(cep * fold))).real


def main(src, out):
    dirs, mags = [], []
    for f in Path(src).glob("azi_*.wav"):
        az, el = (float(x.replace(",", ".")) for x in re.match(r"azi_([\d,]+)_ele_(-?[\d,]+)\.wav", f.name).groups())
        dirs.append(unit(-az, el))   # (theirs runs anticlockwise)
        mags.append(np.abs(np.fft.rfft(read(f), FFT)))
    dirs, mags = np.array(dirs), np.array(mags)
    # each direction weighted by the area it stands for: the grid is denser in places
    cos = dirs @ dirs.T
    weight = 1.0 / (cos > np.cos(np.radians(10))).sum(1)
    average = np.sqrt((weight[:, None] * mags**2).sum(0) / weight.sum())
    table = np.zeros((len(EL), len(AZ), TAPS))
    fade = np.ones(TAPS)
    fade[-16:] = np.cos(np.linspace(0, np.pi / 2, 16)) ** 2
    bins = np.fft.rfftfreq(FFT, 1 / 48000)
    for i, el in enumerate(EL):
        for j, az in enumerate(AZ):
            near = np.argmax(dirs @ unit(az, el))
            db = smooth(20 * np.log10(np.maximum(mags[near] / average, 1e-4)))
            # (under 200 Hz the measurement is the loudspeaker's: the head does nothing there)
            low = np.interp(bins, [100, 300], [0, 1])
            table[i, j] = minimum_phase(10 ** (db * low / 20))[:TAPS] * fade
    peak = np.abs(table).max()
    with open(out, "wb") as o:
        o.write(b"HRTF" + np.array([len(EL), len(AZ), TAPS], "<u2").tobytes() + np.array([peak], "<f4").tobytes())
        o.write(np.round(table / peak * 32767).astype("<i2").tobytes())
    print(f"{len(dirs)} directions read, peak {peak:.3f}")
    for name, az in (("ahead", 0), ("right", 90), ("behind", 180), ("left", 270)):
        h = np.abs(np.fft.rfft(table[3, AZ.tolist().index(az)], FFT))
        print(name, " ".join(f"{f}:{20 * np.log10(h[int(f * FFT / 48000)]):+.1f}" for f in (150, 500, 1000, 2000, 4000, 8000, 12000)))


if __name__ == "__main__":
    main(*sys.argv[1:])
