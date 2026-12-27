#!/usr/bin/env python3
"""Kim2091's PBRify models (CC0, PyTorch) as the ONNX files the PBR map generator runs.

    pip install torch==2.9.1 spandrel==0.4.2 onnx==1.19.1 onnxruntime==1.23.2
    python scripts/pbr-models.py <PBRify_Remix checkout> <folder to write to> [--fine]

Each model is run once in both forms and must give the same picture. --fine: the slow upscaler
(`--pbr-fine`) as well, which no release brings. See docs/PBR.md.
"""
import sys
from pathlib import Path

import numpy as np
import onnxruntime
import torch
from spandrel import ModelLoader

MODELS = [
    "Models/1x-PBRify_NormalV3.pth",
    "Models/1x-PBRify_RoughnessV2.pth",
    "Models/1x-PBRify_Height.pth",
    "Extras/Alternate_Models/4x-PBRify_UpscalerSPAN_Neutral.pth",
]
FINE = "Models/4x-PBRify-UpscalerV4.safetensors"


def convert(source: Path, to: Path, side: int | None) -> None:
    """`side`: the only picture size the model takes (none: any)."""
    model = ModelLoader().load_from_file(source).model.eval()
    any_size = {2: "h", 3: "w"}
    axes = None if side else {"input": any_size, "output": any_size}
    n = side or 64
    torch.onnx.export(model, torch.rand(1, 3, n, n), str(to), input_names=["input"],
                      output_names=["output"], opset_version=17, dynamic_axes=axes, dynamo=False)
    x = torch.rand(1, 3, side or 96, side or 80)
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
    for m in MODELS:
        convert(source / m, out / (Path(m).stem + ".onnx"), None)
    if "--fine" in sys.argv[3:]:
        convert(source / FINE, out / (Path(FINE).stem + ".onnx"), 128)


if __name__ == "__main__":
    main()
