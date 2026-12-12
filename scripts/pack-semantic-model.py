"""Build the optional offline model pack from the pinned MinishLab files.

Run with Python 3.11+, the downloaded directory and output path. The
default compact version also requires NumPy. Use --precision for F32.
Only data files with the expected digests are accepted.
"""
import argparse
import hashlib
import json
import shutil
import struct
from pathlib import Path

SOURCE = "minishlab/potion-multilingual-128M"
REVISION = "73908c3438cf03b6a01bcb9611d62b23d0726f08"
TOKENS = "19f1909063da3cfe3bd83a782381f040dccea475f4816de11116444a73e1b6a1"
WEIGHTS = "14b5eb39cb4ce5666da8ad1f3dc6be4346e9b2d601c073302fa0a31bf7943397"
SLOTS = 1 << 20
DATA_OFFSET = 88  # Exact safetensors header for the pinned revision.


def digest(file):
    with file.open("rb") as data:
        return hashlib.file_digest(data, "sha256").hexdigest()


def lexicon(vocab):
    # Keep only collision-checked token fingerprints, unigram scores and ids.
    slots = bytearray(SLOTS * 16)
    for i, (word, score) in enumerate(vocab):
        h = 14695981039346656037
        for b in word.encode():
            h = ((h ^ b) * 1099511628211) & 0xffffffffffffffff
        slot = h % SLOTS
        while (key := struct.unpack_from("<Q", slots, slot * 16)[0]):
            if key == h:
                raise ValueError("Duplicate vocabulary fingerprint")
            slot = (slot + 1) % SLOTS
        struct.pack_into("<QfI", slots, slot * 16, h, score, i)
    return slots


def build(folder, output, precision=False):
    tokenizer, weights = folder / "tokenizer.json", folder / "model.safetensors"
    if digest(tokenizer) != TOKENS or digest(weights) != WEIGHTS:
        raise ValueError("Use the exact model revision " + REVISION)
    vocab = json.loads(tokenizer.read_text(encoding="utf8"))["model"]["vocab"]
    if not precision:
        import numpy as np
        vectors = np.memmap(weights, dtype="<f4", offset=DATA_OFFSET, shape=(len(vocab), 256), mode="r")
    notice = (Path(__file__).resolve().parents[1] / "docs/semantic-model-license.txt").read_bytes()
    magic = b"TAPPMF01\n" if precision else b"TAPPMV01\n"
    header = magic + (SOURCE + "@" + REVISION + "\n").encode() + notice
    if len(header) > 4096:
        raise ValueError("Header too large")
    with output.open("xb") as out:
        out.write(header.ljust(4096, b"\0"))
        out.write(lexicon(vocab))
        if precision:
            # Preserve the original little-endian floats exactly, in bounded chunks.
            with weights.open("rb") as data:
                data.seek(DATA_OFFSET)
                shutil.copyfileobj(data, out, length=1024 * 1024)
        else:
            for start in range(0, len(vocab), 4096):
                rows = vectors[start:start+4096]
                scales = np.max(np.abs(rows), axis=1).astype("<f4") / np.float32(127)
                packed = np.rint(rows / np.where(scales[:, None] == 0, 1, scales[:, None])).astype("i1")
                out.write(np.concatenate([scales.view("u1").reshape(-1, 4), packed.view("u1")], axis=1).tobytes())
    print(digest(output), output.name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="Folder with pinned tokenizer and weights")
    parser.add_argument("output", type=Path, help="New .tappmodel file to create")
    parser.add_argument("--precision", action="store_true", help="Keep full-precision token vectors")
    args = parser.parse_args()
    build(args.source, args.output, args.precision)
