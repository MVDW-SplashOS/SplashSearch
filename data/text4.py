#!/usr/bin/env python3
"""text4.py FP16.onnx OUT.onnx: SigLIP 2's text model, smaller. The table of
words gets 8 bits with a scale for each word, the layers 4 bits with a scale for
each 16 numbers, and what goes through them stays as it is. (In the 8-bit model
that everybody has that is made smaller too, and then pictures are hardly found
in Dutch or French.) Needs Python's onnx and numpy."""
import sys
import numpy as np
import onnx
from onnx import TensorProto, helper, numpy_helper

TABLE = "text_model.embeddings.token_embedding.weight"
BLOCK = 16
model = onnx.load(sys.argv[1])
g = model.graph
have = {i.name: i for i in g.initializer}
new = []


def add(name, a):
    g.initializer.append(numpy_helper.from_array(a, name))
    return name


def four(w):
    """The nibbles and scales of K by N numbers, as MatMulNBits wants them."""
    k, n = w.shape
    b = w.T.reshape(n, k // BLOCK, BLOCK)
    # -8 is one step more than 7: for the largest, whatever its sign is
    most = np.take_along_axis(b, np.abs(b).argmax(2)[..., None], 2)
    best, least = None, None
    for part in (1.0, 0.95, 0.9, 0.85, 0.8):
        s = most / -8 * part
        s = np.where(np.abs(s) < 1e-12, 1e-12, s)
        q = np.clip(np.round(b / s), -8, 7)
        wrong = ((q * s - b) ** 2).sum(2, keepdims=True)
        if best is None:
            best, least = [q, s], wrong
        else:
            better = wrong < least
            best = [np.where(better, q, best[0]), np.where(better, s, best[1])]
            least = np.minimum(wrong, least)
    q = (best[0] + 8).astype(np.uint8)
    return q[..., 0::2] | q[..., 1::2] << 4, best[1][..., 0].astype(np.float32)


for n in g.node:
    w = have.get(n.input[1]) if n.op_type == "MatMul" else None
    if n.op_type == "Gather" and n.input[0] == TABLE:
        a = numpy_helper.to_array(have[TABLE]).astype(np.float32)
        s = np.maximum(np.abs(a).max(1, keepdims=True), 1e-9) / 127
        ids, out = n.input[1], n.output[0]
        new += [
            helper.make_node("Gather", [add(TABLE + "_8", np.round(a / s).astype(np.int8)), ids], ["word_8"], axis=0),
            helper.make_node("Cast", ["word_8"], ["word_numbers"], to=TensorProto.FLOAT),
            helper.make_node("Gather", [add(TABLE + "_scale", s.astype(np.float32)), ids], ["word_scale"], axis=0),
            helper.make_node("Mul", ["word_numbers", "word_scale"], [out]),
        ]
    elif w is not None and len(w.dims) == 2 and w.dims[0] % BLOCK == 0:
        a = numpy_helper.to_array(w).astype(np.float32)
        q, s = four(a)
        new.append(helper.make_node("MatMulNBits", [n.input[0], add(w.name + "_4", q), add(w.name + "_scale", s)], n.output, domain="com.microsoft", K=a.shape[0], N=a.shape[1], bits=4, block_size=BLOCK))
    else:
        new.append(n)
keep = [onnx.NodeProto.FromString(n.SerializeToString()) for n in new]
del g.node[:]
g.node.extend(keep)
used = {i for n in g.node for i in n.input}
left = [onnx.TensorProto.FromString(i.SerializeToString()) for i in g.initializer if i.name in used]
del g.initializer[:]
g.initializer.extend(left)
model.opset_import.append(helper.make_opsetid("com.microsoft", 1))
onnx.save(model, sys.argv[2])
