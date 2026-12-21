"""Convert the skysegsmall ncnn model (fp16 weights) to a plain fp32 ONNX graph.

Only the layer types this model uses: Input, Convolution (+fused ReLU), Pooling (max),
Interp (bilinear, fixed size), Concat, BinaryOp (add), Sigmoid, Split.
Usage: ncnn2onnx.py model.param model.bin out.onnx SIZE OUTPUT_BLOB
"""
import struct
import sys

import numpy as np
import onnx
from onnx import helper, numpy_helper, TensorProto

param, binf, out, size, want = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4]), sys.argv[5]
lines = open(param).read().split("\n")
assert lines[0].strip() == "7767517"
data = open(binf, "rb").read()
pos = 0


def read_tagged(n):
    global pos
    tag = struct.unpack_from("<I", data, pos)[0]
    pos += 4
    if tag == 0x01306B47:  # fp16
        a = np.frombuffer(data, dtype="<f2", count=n, offset=pos).astype(np.float32)
        pos += (n * 2 + 3) // 4 * 4
    elif tag == 0:  # raw fp32
        a = np.frombuffer(data, dtype="<f4", count=n, offset=pos).copy()
        pos += n * 4
    else:
        raise SystemExit(f"unknown tag {tag:#x} at {pos - 4}")
    return a


def read_raw(n):
    global pos
    a = np.frombuffer(data, dtype="<f4", count=n, offset=pos).copy()
    pos += n * 4
    return a


nodes, inits, alias = [], [], {}
shape = {}  # blob -> (c, h, w)


def name(b):
    return alias.get(b, b)


for ln in lines[2:]:
    if not ln.strip():
        continue
    t = ln.split()
    typ, lname, nin, nout = t[0], t[1], int(t[2]), int(t[3])
    ins, outs = t[4 : 4 + nin], t[4 + nin : 4 + nin + nout]
    kv = {}
    for p in t[4 + nin + nout :]:
        k, v = p.split("=")
        kv[int(k)] = v
    g = lambda k, d: int(kv.get(k, d))
    if typ == "Input":
        shape[outs[0]] = (3, size, size)
    elif typ == "Split":
        for o in outs:
            alias[o] = name(ins[0])
            shape[o] = shape[ins[0]]
    elif typ == "Convolution":
        co, k, dil, pad, bias, wsz = g(0, 0), g(1, 1), g(2, 1), g(4, 0), g(5, 0), g(6, 0)
        stride = g(3, 1)
        ci = shape[ins[0]][0]
        assert wsz == co * ci * k * k, (lname, wsz, co, ci, k)
        w = read_tagged(wsz).reshape(co, ci, k, k)
        inits.append(numpy_helper.from_array(w, lname + "_w"))
        inputs = [name(ins[0]), lname + "_w"]
        if bias:
            inits.append(numpy_helper.from_array(read_raw(co), lname + "_b"))
            inputs.append(lname + "_b")
        act = g(9, 0)
        conv_out = outs[0] + ("_pre" if act else "")
        nodes.append(helper.make_node("Conv", inputs, [conv_out], name=lname, kernel_shape=[k, k], dilations=[dil, dil], pads=[pad] * 4, strides=[stride, stride]))
        if act == 1:
            nodes.append(helper.make_node("Relu", [conv_out], [outs[0]], name=lname + "_relu"))
        elif act == 4:
            nodes.append(helper.make_node("Sigmoid", [conv_out], [outs[0]], name=lname + "_sigmoid"))
        elif act:
            raise SystemExit(f"{lname}: activation {act}")
        c, h, w_ = shape[ins[0]]
        oh = (h + 2 * pad - dil * (k - 1) - 1) // stride + 1
        shape[outs[0]] = (co, oh, (w_ + 2 * pad - dil * (k - 1) - 1) // stride + 1)
    elif typ == "Pooling":
        assert g(0, 0) == 0 and g(1, 1) == 2 and g(2, 1) == 2, ln
        c, h, w_ = shape[ins[0]]
        # ncnn's default pad_mode 0 (full padding) rounds up, as PyTorch ceil_mode
        nodes.append(helper.make_node("MaxPool", [name(ins[0])], outs, name=lname, kernel_shape=[2, 2], strides=[2, 2], ceil_mode=1))
        shape[outs[0]] = (c, -(-h // 2), -(-w_ // 2))
    elif typ == "Interp":
        assert g(0, 0) == 2 and g(6, 0) == 0, ln
        oh, ow = g(3, 0), g(4, 0)
        c = shape[ins[0]][0]
        sz = lname + "_sizes"
        inits.append(numpy_helper.from_array(np.array([1, c, oh, ow], dtype=np.int64), sz))
        nodes.append(helper.make_node("Resize", [name(ins[0]), "", "", sz], outs, name=lname, mode="linear", coordinate_transformation_mode="half_pixel"))
        shape[outs[0]] = (c, oh, ow)
    elif typ == "Concat":
        assert g(0, 0) == 0
        nodes.append(helper.make_node("Concat", [name(i) for i in ins], outs, name=lname, axis=1))
        s = [shape[i] for i in ins]
        shape[outs[0]] = (sum(x[0] for x in s), s[0][1], s[0][2])
    elif typ == "BinaryOp":
        assert g(0, 0) == 0
        nodes.append(helper.make_node("Add", [name(i) for i in ins], outs, name=lname))
        shape[outs[0]] = shape[ins[0]]
    elif typ == "Sigmoid":
        nodes.append(helper.make_node("Sigmoid", [name(ins[0])], outs, name=lname))
        shape[outs[0]] = shape[ins[0]]
    else:
        raise SystemExit("unsupported " + typ)

if pos != len(data):
    raise SystemExit(f"weights not fully consumed: {pos} of {len(data)}")
inp = helper.make_tensor_value_info("input.1", TensorProto.FLOAT, [1, 3, size, size])
c, h, w_ = shape[want]
outv = helper.make_tensor_value_info(want, TensorProto.FLOAT, [1, c, h, w_])
graph = helper.make_graph(nodes, "skyseg", [inp], [outv], inits)
m = helper.make_model(graph, opset_imports=[helper.make_opsetid("", 13)], producer_name="ncnn2onnx")
m.ir_version = 7
# drop nodes that do not feed the output
needed, keep = {want}, []
for n in reversed(m.graph.node):
    if any(o in needed for o in n.output):
        keep.append(n)
        needed.update(i for i in n.input if i)
del m.graph.node[:]
m.graph.node.extend(reversed(keep))
used = {i for n in m.graph.node for i in n.input}
kept = [t for t in m.graph.initializer if t.name in used]
del m.graph.initializer[:]
m.graph.initializer.extend(kept)
onnx.checker.check_model(m)
onnx.save(m, out)
print("ok", out, "nodes", len(m.graph.node), "out", want, shape[want])
