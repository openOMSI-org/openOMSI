#!/usr/bin/env python3
"""Kim2091's PBRify models (CC0, PyTorch) as the ONNX files the PBR map generator runs.

    pip install torch==2.9.1 spandrel==0.4.2 onnx==1.19.1 onnxruntime==1.23.2
    python scripts/pbr-models.py <PBRify_Remix checkout> <folder to write to>

The inputs must be the files of the commit below. Each model is run once in both forms and must
give the same picture. Writes the .onnx files and `pbrify-onnx.zip`, the archive release.yml
takes, the same bytes on every run, and prints their SHA-256. See docs/PBR.md.
"""
import hashlib
import sys
import zipfile
from pathlib import Path

import numpy as np
import onnxruntime
import torch
from spandrel import ModelLoader

# https://github.com/Kim2091/PBRify_Remix/tree/190db5378909749bdbad0f951b5724ba066ea32d
# (each file's git blob there: `git ls-tree -r HEAD`)
MODELS = {
    "Models/1x-PBRify_NormalV3.pth": "48bc8d5f99ee0cfa57379cbec542921bbb813a5d",
    "Models/1x-PBRify_RoughnessV2.pth": "036cea6ade9e5945f43da4559840c61251ad6e76",
    "Models/1x-PBRify_Height.pth": "bf82bb1783feeecf3dbac0c0a8a08a23eeeb52c8",
}
LICENSE = "0e259d42c996742e9e3cba14c677129b2c1b6311"


def checked(path: Path, blob: str) -> bytes:
    data = path.read_bytes()
    if hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest() != blob:
        raise SystemExit(f"{path} is not the file of the pinned commit")
    return data


def convert(source: Path, to: Path) -> None:
    model = ModelLoader().load_from_file(source).model.eval()
    any_size = {2: "h", 3: "w"}
    axes = {"input": any_size, "output": any_size}
    torch.onnx.export(model, torch.rand(1, 3, 64, 64), str(to), input_names=["input"],
                      output_names=["output"], opset_version=17, dynamic_axes=axes, dynamo=False)
    x = torch.rand(1, 3, 96, 80)
    with torch.no_grad():
        want = model(x).numpy()
    run = onnxruntime.InferenceSession(str(to), providers=["CPUExecutionProvider"])
    off = float(np.abs(want - run.run(None, {"input": x.numpy()})[0]).max())
    if off > 1e-2:
        raise SystemExit(f"{to.name}: differs from {source.name} by {off:.3g}")
    print(f"{to.name}: {to.stat().st_size} bytes, off by at most {off:.2g}")


def main() -> None:
    source, out = Path(sys.argv[1]), Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    files = {"LICENSE-PBRify.txt": checked(source / "LICENSE", LICENSE)}
    for m, blob in MODELS.items():
        checked(source / m, blob)
        onnx = out / (Path(m).stem + ".onnx")
        convert(source / m, onnx)
        files[onnx.name] = onnx.read_bytes()
    archive = out / "pbrify-onnx.zip"
    with zipfile.ZipFile(archive, "w") as z:  # (stored: the same bytes with any zlib)
        for name, data in sorted(files.items()):
            entry = zipfile.ZipInfo(name)
            entry.create_system = 3
            z.writestr(entry, data)
            print(hashlib.sha256(data).hexdigest(), name)
    print(hashlib.sha256(archive.read_bytes()).hexdigest(), archive.name)


if __name__ == "__main__":
    main()
