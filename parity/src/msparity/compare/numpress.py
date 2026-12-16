"""MS-Numpress decoders (linear, pic, slof), following pwiz/data/msdata/MSNumpress.cpp at ed8dc8a
(Apache-2.0). Used only to decode arrays for comparison."""

from __future__ import annotations

import struct

import numpy as np

# _FIXED_POINT_NOTE: MSNumpress.cpp's is_big_endian() returns true on little-endian hosts, so the 8-byte fixed
# point is byte-reversed there: it is stored big-endian on x86 (the MS-Numpress format). Checked against oracle
# `-n` output.


def _to_i32(v: int) -> int:
    v &= 0xFFFFFFFF
    return v - (1 << 32) if v & 0x80000000 else v


class _HalfBytes:
    def __init__(self, data: bytes, start: int):
        self.data = data
        self.di = start
        self.half = 0

    def next_int(self) -> int:
        data = self.data
        if self.half == 0:
            head = data[self.di] >> 4
        else:
            head = data[self.di] & 0xF
            self.di += 1
        self.half = 1 - self.half
        res = 0
        if head <= 8:
            n = head
        else:
            n = head - 8
            for i in range(n):
                res |= (-268435456 >> (4 * i)) & 0xFFFFFFFF  # (int)0xf0000000 >> 4i, arithmetic shift
        if n == 8:
            return _to_i32(res)
        for i in range(n, 8):
            if self.half == 0:
                hb = data[self.di] >> 4
            else:
                hb = data[self.di] & 0xF
                self.di += 1
            res |= hb << ((i - n) * 4)
            self.half = 1 - self.half
        return _to_i32(res)

    def at_padding(self) -> bool:
        return self.di == len(self.data) - 1 and self.half == 1 and (self.data[self.di] & 0xF) != 0x8


def decode_linear(data: bytes) -> np.ndarray:
    if len(data) < 8:
        raise ValueError("numpress linear: too short")
    fixed = struct.unpack_from(">d", data, 0)[0]  # see _FIXED_POINT_NOTE
    if len(data) < 12:
        raise ValueError("numpress linear: too short")
    out = []
    i1 = struct.unpack_from("<I", data, 8)[0]
    out.append(i1 / fixed)
    if len(data) == 12:
        return np.array(out)
    if len(data) < 16:
        raise ValueError("numpress linear: truncated")
    i2 = struct.unpack_from("<I", data, 12)[0]
    out.append(i2 / fixed)
    ints = [0, i1, i2]
    hb = _HalfBytes(data, 16)
    while hb.di < len(data):
        ints[0], ints[1] = ints[1], ints[2]
        if hb.at_padding():
            break
        diff = hb.next_int()
        y = ints[1] + (ints[1] - ints[0]) + diff
        out.append(y / fixed)
        ints[2] = y
    return np.array(out, dtype=np.float64)


def decode_pic(data: bytes) -> np.ndarray:
    out = []
    hb = _HalfBytes(data, 0)
    while hb.di < len(data):
        if hb.at_padding():
            break
        out.append(float(hb.next_int()))
    return np.array(out, dtype=np.float64)


def decode_slof(data: bytes) -> np.ndarray:
    if len(data) < 8:
        raise ValueError("numpress slof: too short")
    fixed = struct.unpack_from(">d", data, 0)[0]  # see _FIXED_POINT_NOTE
    xs = np.frombuffer(data[8 : 8 + ((len(data) - 8) // 2) * 2], dtype="<u2").astype(np.float64)
    with np.errstate(all="ignore"):  # fixed point 0 (all-zero array) gives NaN in pwiz too
        return np.exp(xs / fixed) - 1
