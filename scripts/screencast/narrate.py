#!/usr/bin/env python3
"""Add spoken narration and WebVTT captions to an already recorded film.

    python3 scripts/screencast/narrate.py scripts/screencast/films/sheprd-vm.json

The film file names the video, and lists each line with the second it starts
at. The picture is copied untouched and any earlier sound replaced, so a film
can be narrated again. Needs ffmpeg and ELEVENLABS_API_KEY.
"""

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

import tts

ROOT = Path(__file__).resolve().parents[2]
CACHE = ROOT / "target/screencasts/tts-cache"


def duration(path):
    return float(subprocess.check_output(
        ["ffprobe", "-v", "error", "-show_entries", "format=duration",
         "-of", "csv=p=0", str(path)], text=True))


def check_fit(lines, lengths, end):
    """Refuse lines that would talk over the next one or past the end."""
    starts = [line["at"] for line in lines]
    for line, length, limit in zip(lines, lengths, starts[1:] + [end]):
        if line["at"] + length > limit:
            raise SystemExit(f"{line['say']!r} takes {length:.2f}s from {line['at']}s, "
                             f"past {limit:.2f}s: shorten it")


def stamp(seconds):
    minutes, millis = divmod(round(seconds * 1000), 60000)
    return f"{minutes:02}:{millis // 1000:02}.{millis % 1000:03}"


def captions(lines, lengths):
    cues = [f"{stamp(line['at'])} --> {stamp(line['at'] + length)}\n{line['say']}\n"
            for line, length in zip(lines, lengths)]
    return "WEBVTT\n\n" + "\n".join(cues)


def main(film_path):
    film = json.loads(Path(film_path).read_text())
    video, lines = ROOT / film["video"], film["lines"]
    provider, lang = film.get("voice", "elevenlabs"), film.get("lang", "en")
    with tempfile.TemporaryDirectory() as tmp:
        takes = []
        for i, line in enumerate(lines):
            take = Path(tmp) / f"{i}.{tts.extension(provider)}"
            tts.synthesize(provider, line["say"], lang, take, CACHE)
            takes.append(take)
        lengths = [duration(take) for take in takes]
        for line, length in zip(lines, lengths):
            print(f"{line['at']:6.2f} +{length:.2f}  {line['say']}")
        end = duration(video)
        check_fit(lines, lengths, end)
        filters, labels = [], ""
        for i, line in enumerate(lines):
            ms = round(line["at"] * 1000)
            filters.append(f"[{i + 1}:a]aresample=48000,adelay={ms}:all=1[a{i}]")
            labels += f"[a{i}]"
        filters.append(f"{labels}amix=inputs={len(lines)}:normalize=0,"
                       "loudnorm=I=-16:TP=-1.5,aresample=48000,apad[out]")
        inputs = [arg for take in takes for arg in ("-i", str(take))]
        out = Path(tmp) / "film.mp4"
        subprocess.run(
            ["ffmpeg", "-v", "error", "-y", "-i", str(video), *inputs,
             "-filter_complex", ";".join(filters), "-map", "0:v", "-map", "[out]",
             "-c:v", "copy", "-c:a", "aac", "-b:a", "128k", "-t", str(end),
             "-movflags", "+faststart", str(out)], check=True)
        video.write_bytes(out.read_bytes())
    video.with_suffix(f".{lang}.vtt").write_text(captions(lines, lengths))
    print(os.path.relpath(video))


if __name__ == "__main__":
    main(sys.argv[1])
