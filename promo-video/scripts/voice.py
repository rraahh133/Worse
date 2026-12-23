import json
import sys
from pathlib import Path

import soundfile
from kokoro_onnx import Kokoro

root = Path(__file__).resolve().parent.parent
models = Path(sys.argv[1])
narration = json.loads((root / "src/narration.json").read_text(encoding="utf-8"))
timeline = json.loads((root / "src/timeline.json").read_text(encoding="utf-8"))

starts, at = {}, 0.0
for name, frames in timeline["scenes"]:
    starts[name] = (at, frames / timeline["fps"])
    at += frames / timeline["fps"]

out = root / "public/voice"
out.mkdir(parents=True, exist_ok=True)
kokoro = Kokoro(str(models / "kokoro-v1.0.onnx"), str(models / "voices-v1.0.bin"))
previous = 0.0
for index, (scene, offset, text) in enumerate(narration["lines"]):
    samples, rate = kokoro.create(text, voice=narration["voice"], speed=narration["speed"], lang="en-us")
    soundfile.write(out / f"{index:02}.wav", samples, rate, subtype="PCM_16")
    begin, length = starts[scene]
    start = begin + offset
    end = start + len(samples) / rate
    notes = []
    if start < previous:
        notes.append("OVERLAPS previous")
    if end > begin + length + 0.2:
        notes.append("PAST scene end")
    print(f"{index:02} {scene:10} {start:6.2f}-{end:6.2f} (scene ends {begin + length:6.2f}) {' '.join(notes)}")
    previous = end
