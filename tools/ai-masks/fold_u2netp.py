"""Fold u2netp's shape subgraphs (Shape/Gather/Unsqueeze/Slice/Cast/Concat feeding Resize)
into constants for a fixed 320x320 input, keep only the fused output d0, and save an ONNX
graph made of Conv/Relu/MaxPool/Resize/Concat/Add/Sigmoid only.
Usage: lipat_u2netp.py in.onnx out.onnx
"""
import collections
import sys

import numpy as np
import onnx
import onnxruntime as ort
from onnx import helper, numpy_helper

src, dst = sys.argv[1], sys.argv[2]
m = onnx.load(src)
g = m.graph
want = g.output[0].name  # d0, the fused side output

# every Resize's non-data inputs, computed for the fixed input
resizes = [n for n in g.node if n.op_type == "Resize"]
extra = sorted({i for n in resizes for i in n.input[1:] if i})
probe = onnx.ModelProto()
probe.CopyFrom(m)
inits = {t.name for t in g.initializer}
for name in extra:
    if name not in inits:
        probe.graph.output.append(helper.make_empty_tensor_value_info(name))
sess = ort.InferenceSession(probe.SerializeToString(), providers=["CPUExecutionProvider"])
x = np.zeros((1, 3, 320, 320), np.float32)
names = [o.name for o in sess.get_outputs()]
vals = dict(zip(names, sess.run(names, {g.input[0].name: x})))
for t in g.initializer:
    vals.setdefault(t.name, numpy_helper.to_array(t))
consts = {n.output[0]: numpy_helper.to_array(n.attribute[0].t) for n in g.node if n.op_type == "Constant"}
vals.update({k: v for k, v in consts.items() if k not in vals})

new_nodes, new_inits = [], []
for n in g.node:
    if n.op_type != "Resize":
        new_nodes.append(n)
        continue
    attrs = {a.name: helper.get_attribute_value(a) for a in n.attribute}
    data = n.input[0]
    sizes_name = n.name + "_sizes" if n.name else n.output[0] + "_sizes"
    roi = n.input[1] if len(n.input) > 1 else ""
    scales = n.input[2] if len(n.input) > 2 else ""
    sizes = n.input[3] if len(n.input) > 3 else ""
    if sizes:
        sz = np.asarray(vals[sizes], np.int64)
    else:
        raise SystemExit(f"{n.name}: Resize by scales")
    new_inits.append(numpy_helper.from_array(sz, sizes_name))
    keep = {k: v for k, v in attrs.items() if k in ("mode", "coordinate_transformation_mode", "nearest_mode")}
    keep = {k: (v.decode() if isinstance(v, bytes) else v) for k, v in keep.items()}
    new_nodes.append(helper.make_node("Resize", [data, "", "", sizes_name], list(n.output), name=n.name, **keep))

# prune everything that does not feed d0
needed, kept = {want}, []
for n in reversed(new_nodes):
    if any(o in needed for o in n.output):
        kept.append(n)
        needed.update(i for i in n.input if i)
kept.reverse()
all_inits = list(g.initializer) + new_inits
used = {i for n in kept for i in n.input}
graph = helper.make_graph(kept, "u2netp", [g.input[0]], [g.output[0]], [t for t in all_inits if t.name in used])
out = helper.make_model(graph, opset_imports=[helper.make_opsetid("", 13)], producer_name="lipat_u2netp")
out.ir_version = 7
onnx.checker.check_model(out)
onnx.save(out, dst)
print("ok", dst, collections.Counter(n.op_type for n in kept))
print("resize modes", {tuple(sorted((a.name, helper.get_attribute_value(a)) for a in n.attribute)) for n in kept if n.op_type == "Resize"})

# the folded graph must agree with the original on a real-looking input
rng = np.random.default_rng(1)
x = rng.standard_normal((1, 3, 320, 320)).astype(np.float32)
a = ort.InferenceSession(src, providers=["CPUExecutionProvider"]).run([want], {g.input[0].name: x})[0]
b = ort.InferenceSession(dst, providers=["CPUExecutionProvider"]).run([want], {g.input[0].name: x})[0]
print("max diff", float(np.abs(a - b).max()))
