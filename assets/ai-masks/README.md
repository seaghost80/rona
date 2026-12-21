# Built-in AI mask models

Small segmentation and detection models compiled into builds with the engine's `ai-masks`
feature (the Android app), run on the CPU by `lightcraft_faces::segnet` / `lightcraft_faces::yunet`.

| File | What | From | Licence |
|---|---|---|---|
| `sky-384.onnx` | Sky segmentation, U²-Net-small, 384×384 input, one sigmoid output | xiongzhu666/Sky-Segmentation-and-Post-processing, `skysegsmall_sim-opt-fp16.{param,bin}` (ncnn) | MIT (`LICENSE-sky-MIT.txt`) |
| `subject-320.onnx` | Salient object (subject) segmentation, U²-Net-p, 320×320 input, fused output d0 | `u2netp.onnx` from danielgatis/rembg release v0.0.0 (md5 8e83ca70e441ab06c318d82300c84806), weights of xuebinqin/U-2-Net | Apache-2.0 (`LICENSE-u2net-Apache-2.0.txt`) |
| `face-yunet-2023mar.onnx` | YuNet face detector (same file and SHA-256 as `lightcraft_faces::known::YUNET_SHA256`) | opencv/opencv_zoo `models/face_detection_yunet` | MIT (`LICENSE-yunet-MIT.txt`) |

Conversions (weights unchanged apart from fp16 → fp32):

- `sky-384.onnx`: `python tools/ai-masks/ncnn2onnx.py skysegsmall_sim-opt-fp16.param skysegsmall_sim-opt-fp16.bin sky-384.onnx 384 1959`
- `subject-320.onnx`: `python tools/ai-masks/fold_u2netp.py u2netp.onnx subject-320.onnx` (folds the shape
  sub-graphs feeding `Resize` into constants for the fixed input and keeps only output d0; checked to
  match the original exactly in ONNX Runtime).

Both were checked against ONNX Runtime with `segnet` on real photos: largest difference 6e-5.
Inputs are ImageNet-normalized RGB, the photo stretched to the square.
