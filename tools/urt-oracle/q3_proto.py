#!/usr/bin/env python3
"""
Clean-room Python implementation of the open-source id Tech 3 / ioq3 Protocol 68
UDP client (matching FrozenSand/ioq3-for-UrbanTerror-4).

Supports:
  - OOB handshake: getchallenge -> challengeResponse -> connect -> connectResponse
  - Exact ioq3 static/adaptive Huffman bitstream (msg_hData[256])
  - Netchan sequencing, fragment reassembly, and CL_Netchan_Encode / Decode XOR
  - svc_gamestate parsing (configstrings, entity baselines, serverId, checksumFeed)
  - svc_snapshot parsing (delta playerState_t + delta packet entities)
  - clc_clientCommand (e.g., "team f", "gear ...", "noclip")
  - clc_move / clc_moveNoDelta with MSG_WriteDeltaUsercmdKey (125Hz usercmd_t stream)
"""

import socket
import struct
import time
from dataclasses import dataclass, field
from typing import Dict, List, Optional, Tuple

PROTOCOL_VERSION = 68
MAX_RELIABLE_COMMANDS = 128  # UrT 4.3 ioq3 increased from 64 -> 128
MAX_GENTITIES = 1024
GENTITYNUM_BITS = 10
PACKET_BACKUP = 32
PACKET_MASK = PACKET_BACKUP - 1
FRAGMENT_BIT = 1 << 31
FRAGMENT_SIZE = 1300  # MAX_PACKETLEN(1400) - 100

CL_ENCODE_START = 12
CL_DECODE_START = 4

FLOAT_INT_BITS = 13
FLOAT_INT_BIAS = 1 << (FLOAT_INT_BITS - 1)

# svc_ops_e
SVC_BAD = 0
SVC_NOP = 1
SVC_GAMESTATE = 2
SVC_CONFIGSTRING = 3
SVC_BASELINE = 4
SVC_SERVERCOMMAND = 5
SVC_DOWNLOAD = 6
SVC_SNAPSHOT = 7
SVC_EOF = 8

# clc_ops_e
CLC_BAD = 0
CLC_NOP = 1
CLC_MOVE = 2
CLC_MOVENODELTA = 3
CLC_CLIENTCOMMAND = 4
CLC_EOF = 5

# usercmd_t button bits (from ioq3-for-UrbanTerror-4 q_shared.h & default.cfg)
BUTTON_ATTACK = 1 << 0       # +attack
BUTTON_TALK = 1 << 1
BUTTON_USE_HOLDABLE = 1 << 2
BUTTON_GESTURE = 1 << 3      # +button3
BUTTON_WALKING = 1 << 4      # +speed (when cl_run=1)
BUTTON_RELOAD = 1 << 5       # +button5
BUTTON_BANDAGE = 1 << 6      # +button6
BUTTON_USE = 1 << 7          # +button7
BUTTON_SPRINT = 1 << 8       # +button8 (UrT sprint!)
BUTTON_ANY = 1 << 11

# Official Q3/ioq3 static frequency table (msg.c msg_hData[256])
MSG_HDATA = [
    250315, 41193, 6292, 7106, 3730, 3750, 6110, 23283,
    33317, 6950, 7838, 9714, 9257, 17259, 3949, 1778,
    8288, 1604, 1590, 1663, 1100, 1213, 1238, 1134,
    1749, 1059, 1246, 1149, 1273, 4486, 2805, 3472,
    21819, 1159, 1670, 1066, 1043, 1012, 1053, 1070,
    1726, 888, 1180, 850, 960, 780, 1752, 3296,
    10630, 4514, 5881, 2685, 4650, 3837, 2093, 1867,
    2584, 1949, 1972, 940, 1134, 1788, 1670, 1206,
    5719, 6128, 7222, 6654, 3710, 3795, 1492, 1524,
    2215, 1140, 1355, 971, 2180, 1248, 1328, 1195,
    1770, 1078, 1264, 1266, 1168, 965, 1155, 1186,
    1347, 1228, 1529, 1600, 2617, 2048, 2546, 3275,
    2410, 3585, 2504, 2800, 2675, 6146, 3663, 2840,
    14253, 3164, 2221, 1687, 3208, 2739, 3512, 4796,
    4091, 3515, 5288, 4016, 7937, 6031, 5360, 3924,
    4892, 3743, 4566, 4807, 5852, 6400, 6225, 8291,
    23243, 7838, 7073, 8935, 5437, 4483, 3641, 5256,
    5312, 5328, 5370, 3492, 2458, 1694, 1821, 2121,
    1916, 1149, 1516, 1367, 1236, 1029, 1258, 1104,
    1245, 1006, 1149, 1025, 1241, 952, 1287, 997,
    1713, 1009, 1187, 879, 1099, 929, 1078, 951,
    1656, 930, 1153, 1030, 1262, 1062, 1214, 1060,
    1621, 930, 1106, 912, 1034, 892, 1158, 990,
    1175, 850, 1121, 903, 1087, 920, 1144, 1056,
    3462, 2240, 4397, 12136, 7758, 1345, 1307, 3278,
    1950, 886, 1023, 1112, 1077, 1042, 1061, 1071,
    1484, 1001, 1096, 915, 1052, 995, 1070, 876,
    1111, 851, 1059, 805, 1112, 923, 1103, 817,
    1899, 1872, 976, 841, 1127, 956, 1159, 950,
    7791, 954, 1289, 933, 1127, 3207, 1020, 927,
    1355, 768, 1040, 745, 952, 805, 1073, 740,
    1013, 805, 1008, 796, 996, 1057, 11457, 13504,
]

# Exact playerStateFields[] order from ioq3-urt4/code/qcommon/msg.c
PLAYERSTATE_FIELDS: List[Tuple[str, int]] = [
    ("commandTime", 32),
    ("origin[0]", 0),
    ("origin[1]", 0),
    ("bobCycle", 8),
    ("velocity[0]", 0),
    ("velocity[1]", 0),
    ("viewangles[1]", 0),
    ("viewangles[0]", 0),
    ("weaponTime", -16),
    ("origin[2]", 0),
    ("velocity[2]", 0),
    ("legsTimer", 8),
    ("pm_time", -16),
    ("eventSequence", 16),
    ("torsoAnim", 8),
    ("movementDir", 4),
    ("events[0]", 8),
    ("legsAnim", 8),
    ("events[1]", 8),
    ("pm_flags", 16),
    ("groundEntityNum", GENTITYNUM_BITS),
    ("weaponstate", 4),
    ("eFlags", 16),
    ("externalEvent", 10),
    ("gravity", 16),
    ("speed", 16),
    ("delta_angles[1]", 16),
    ("externalEventParm", 8),
    ("viewheight", -8),
    ("damageEvent", 8),
    ("damageYaw", 8),
    ("damagePitch", 8),
    ("damageCount", 8),
    ("generic1", 8),
    ("pm_type", 8),
    ("delta_angles[0]", 16),
    ("delta_angles[2]", 16),
    ("torsoTimer", 12),
    ("eventParms[0]", 8),
    ("eventParms[1]", 8),
    ("clientNum", 8),
    ("weapon", 5),
    ("viewangles[2]", 0),
    ("grapplePoint[0]", 0),
    ("grapplePoint[1]", 0),
    ("grapplePoint[2]", 0),
    ("jumppad_ent", 10),
    ("loopSound", 16),
]

# Exact entityStateFields[] order from ioq3-urt4/code/qcommon/msg.c
ENTITYSTATE_FIELDS: List[Tuple[str, int]] = [
    ("pos.trTime", 32),
    ("pos.trBase[0]", 0),
    ("pos.trBase[1]", 0),
    ("pos.trDelta[0]", 0),
    ("pos.trDelta[1]", 0),
    ("pos.trBase[2]", 0),
    ("apos.trBase[1]", 0),
    ("pos.trDelta[2]", 0),
    ("apos.trBase[0]", 0),
    ("event", 10),
    ("angles2[1]", 0),
    ("eType", 8),
    ("torsoAnim", 8),
    ("eventParm", 8),
    ("legsAnim", 8),
    ("groundEntityNum", GENTITYNUM_BITS),
    ("pos.trType", 8),
    ("eFlags", 19),
    ("otherEntityNum", GENTITYNUM_BITS),
    ("weapon", 8),
    ("clientNum", 8),
    ("angles[1]", 0),
    ("pos.trDuration", 32),
    ("apos.trType", 8),
    ("origin[0]", 0),
    ("origin[1]", 0),
    ("origin[2]", 0),
    ("solid", 24),
    ("powerups", 16),
    ("modelindex", 8),
    ("otherEntityNum2", GENTITYNUM_BITS),
    ("loopSound", 8),
    ("generic1", 8),
    ("origin2[2]", 0),
    ("origin2[0]", 0),
    ("origin2[1]", 0),
    ("modelindex2", 8),
    ("angles[0]", 0),
    ("time", 32),
    ("apos.trTime", 32),
    ("apos.trDuration", 32),
    ("apos.trBase[2]", 0),
    ("apos.trDelta[0]", 0),
    ("apos.trDelta[1]", 0),
    ("apos.trDelta[2]", 0),
    ("time2", 32),
    ("angles[2]", 0),
    ("angles2[0]", 0),
    ("angles2[2]", 0),
    ("constantLight", 32),
    ("frame", 16),
]

NYT = 256
INTERNAL_NODE = 257


class _HuffNode:
    __slots__ = ("left", "right", "parent", "next", "prev", "head", "weight", "symbol")

    def __init__(self, symbol: int = 0, weight: int = 0):
        self.left: Optional["_HuffNode"] = None
        self.right: Optional["_HuffNode"] = None
        self.parent: Optional["_HuffNode"] = None
        self.next: Optional["_HuffNode"] = None
        self.prev: Optional["_HuffNode"] = None
        self.head: Optional[List[Optional["_HuffNode"]]] = None
        self.weight: int = weight
        self.symbol: int = symbol


class Q3Huffman:
    """Exact replica of ioq3 huffman.c / MSG_initHuffman()."""

    def __init__(self):
        root = _HuffNode(NYT, 0)
        self.tree = root
        self.lhead = root
        self.loc: List[Optional[_HuffNode]] = [None] * 257
        self.loc[NYT] = root

        # Build exact same tree as MSG_initHuffman()
        for sym, count in enumerate(MSG_HDATA):
            for _ in range(count):
                self._add_ref(sym)

        # Precompute bit sequences (list of 0/1) for fast encoding of bytes 0..255
        self.encode_table: List[List[int]] = [[] for _ in range(256)]
        for sym in range(256):
            bits = []
            node = self.loc[sym]
            while node is not None and node.parent is not None:
                p = node.parent
                bits.append(1 if p.right is node else 0)
                node = p
            bits.reverse()
            self.encode_table[sym] = bits

    def _swap(self, n1: _HuffNode, n2: _HuffNode):
        p1, p2 = n1.parent, n2.parent
        if p1 is not None:
            if p1.left is n1:
                p1.left = n2
            else:
                p1.right = n2
        else:
            self.tree = n2

        if p2 is not None:
            if p2.left is n2:
                p2.left = n1
            else:
                p2.right = n1
        else:
            self.tree = n1

        n1.parent = p2
        n2.parent = p1

    def _swaplist(self, n1: _HuffNode, n2: _HuffNode):
        t = n1.next
        n1.next = n2.next
        n2.next = t

        t = n1.prev
        n1.prev = n2.prev
        n2.prev = t

        if n1.next is n1:
            n1.next = n2
        if n2.next is n2:
            n2.next = n1
        if n1.next is not None:
            n1.next.prev = n1
        if n2.next is not None:
            n2.next.prev = n2
        if n1.prev is not None:
            n1.prev.next = n1
        if n2.prev is not None:
            n2.prev.next = n2

    def _increment(self, node: Optional[_HuffNode]):
        while node is not None:
            if node.next is not None and node.next.weight == node.weight:
                lnode = node.head[0]
                if lnode is not node.parent:
                    self._swap(lnode, node)
                self._swaplist(lnode, node)
            if node.prev is not None and node.prev.weight == node.weight:
                node.head[0] = node.prev
            else:
                node.head[0] = None
            node.weight += 1
            if node.next is not None and node.next.weight == node.weight:
                node.head = node.next.head
            else:
                node.head = [node]

            parent = node.parent
            if parent is not None:
                # Recursive post-order check emulated via stack-free call
                self._increment(parent)
                if node.prev is parent:
                    self._swaplist(node, parent)
                    if node.head[0] is node:
                        node.head[0] = parent
            return

    def _add_ref(self, ch: int):
        existing = self.loc[ch]
        if existing is None:
            tnode = _HuffNode(ch, 1)
            tnode2 = _HuffNode(INTERNAL_NODE, 1)

            tnode2.next = self.lhead.next
            if self.lhead.next is not None:
                self.lhead.next.prev = tnode2
                if self.lhead.next.weight == 1:
                    tnode2.head = self.lhead.next.head
                else:
                    tnode2.head = [tnode2]
            else:
                tnode2.head = [tnode2]
            self.lhead.next = tnode2
            tnode2.prev = self.lhead

            tnode.next = self.lhead.next
            if self.lhead.next is not None:
                self.lhead.next.prev = tnode
                if self.lhead.next.weight == 1:
                    tnode.head = self.lhead.next.head
                else:
                    tnode.head = [tnode2]
            else:
                tnode.head = [tnode]
            self.lhead.next = tnode
            tnode.prev = self.lhead
            tnode.left = None
            tnode.right = None

            if self.lhead.parent is not None:
                if self.lhead.parent.left is self.lhead:
                    self.lhead.parent.left = tnode2
                else:
                    self.lhead.parent.right = tnode2
            else:
                self.tree = tnode2

            tnode2.right = tnode
            tnode2.left = self.lhead
            tnode2.parent = self.lhead.parent
            self.lhead.parent = tnode2
            tnode.parent = tnode2
            self.loc[ch] = tnode
            self._increment(tnode2.parent)
        else:
            self._increment(existing)


_HUFFMAN: Optional[Q3Huffman] = None


def huff_compress_dynamic(raw: bytes) -> bytes:
    """Exact replica of ioq3 huffman.c Huff_Compress(msg, offset) for OOB connect."""
    h = Q3Huffman.__new__(Q3Huffman)
    root = _HuffNode(NYT, 0)
    h.tree = root
    h.lhead = root
    h.loc = [None] * 257
    h.loc[NYT] = root

    size = len(raw)
    out = bytearray(size * 3 + 64)
    out[0] = (size >> 8) & 0xFF
    out[1] = size & 0xFF
    bloc = 16

    def add_bit(b: int):
        nonlocal bloc
        if (bloc & 7) == 0:
            out[bloc >> 3] = 0
        if b:
            out[bloc >> 3] |= 1 << (bloc & 7)
        bloc += 1

    def send_node(node: _HuffNode):
        bits = []
        cur = node
        while cur.parent is not None:
            p = cur.parent
            bits.append(1 if p.right is cur else 0)
            cur = p
        for b in reversed(bits):
            add_bit(b)

    for ch in raw:
        if h.loc[ch] is None:
            send_node(h.loc[NYT])
            for i in range(7, -1, -1):
                add_bit((ch >> i) & 1)
        else:
            send_node(h.loc[ch])
        h._add_ref(ch)

    bloc += 8
    return bytes(out[: (bloc >> 3)])


def get_huffman() -> Q3Huffman:
    global _HUFFMAN
    if _HUFFMAN is None:
        _HUFFMAN = Q3Huffman()
    return _HUFFMAN


class BitMsg:
    """Exact replica of ioq3 msg_t bit writer/reader."""

    def __init__(self, data: Optional[bytearray] = None, oob: bool = False):
        self.huff = get_huffman()
        if data is None:
            self.data = bytearray(16384)
            self.cursize = 0
        else:
            self.data = bytearray(data)
            self.cursize = len(data)
        self.bit = 0
        self.readcount = 0
        self.oob = oob

    def _put_bit(self, b: int):
        idx = self.bit >> 3
        if idx >= len(self.data):
            self.data.extend(b"\x00" * (idx - len(self.data) + 64))
        if (self.bit & 7) == 0:
            self.data[idx] = 0
        if b:
            self.data[idx] |= 1 << (self.bit & 7)
        self.bit += 1

    def _get_bit(self) -> int:
        idx = self.bit >> 3
        if idx >= len(self.data):
            self.bit += 1
            return 0
        b = (self.data[idx] >> (self.bit & 7)) & 1
        self.bit += 1
        return b

    def write_bits(self, value: int, bits: int):
        if bits < 0:
            bits = -bits
        if self.oob:
            if bits == 8:
                self.data[self.cursize] = value & 0xFF
                self.cursize += 1
                self.bit += 8
            elif bits == 16:
                struct.pack_into("<H", self.data, self.cursize, value & 0xFFFF)
                self.cursize += 2
                self.bit += 16
            elif bits == 32:
                struct.pack_into("<I", self.data, self.cursize, value & 0xFFFFFFFF)
                self.cursize += 4
                self.bit += 32
            else:
                raise ValueError(f"Bad OOB write bits {bits}")
            return

        mask = 0xFFFFFFFF if bits == 32 else ((1 << bits) - 1)
        uval = value & mask
        rem = bits & 7
        if rem:
            for _ in range(rem):
                self._put_bit(uval & 1)
                uval >>= 1
            bits -= rem
        if bits:
            enc = self.huff.encode_table
            for _ in range(0, bits, 8):
                for b in enc[uval & 0xFF]:
                    self._put_bit(b)
                uval >>= 8
        self.cursize = (self.bit >> 3) + 1

    def read_bits(self, bits: int) -> int:
        sgn = False
        if bits < 0:
            bits = -bits
            sgn = True

        if self.oob:
            if bits == 8:
                v = self.data[self.readcount]
                self.readcount += 1
                self.bit += 8
            elif bits == 16:
                v = struct.unpack_from("<H", self.data, self.readcount)[0]
                self.readcount += 2
                self.bit += 16
            elif bits == 32:
                v = struct.unpack_from("<I", self.data, self.readcount)[0]
                self.readcount += 4
                self.bit += 32
            else:
                raise ValueError(f"Bad OOB read bits {bits}")
            orig_bits = bits
        else:
            value = 0
            nbits = bits & 7
            if nbits:
                for i in range(nbits):
                    value |= self._get_bit() << i
                bits_rem = bits - nbits
            else:
                bits_rem = bits
            orig_bits = bits_rem  # Matches Q3 msg.c line 224 (`bits = bits - nbits` before sign-extend)
            if bits_rem:
                tree = self.huff.tree
                data = self.data
                data_len = len(data)
                bit = self.bit
                for i in range(0, bits_rem, 8):
                    node = tree
                    while node is not None and node.symbol == INTERNAL_NODE:
                        idx = bit >> 3
                        b = (data[idx] >> (bit & 7)) & 1 if idx < data_len else 0
                        bit += 1
                        node = node.right if b else node.left
                    sym = 0 if node is None else node.symbol
                    value |= sym << (i + nbits)
                self.bit = bit
            self.readcount = (self.bit >> 3) + 1
            v = value

        if sgn and orig_bits > 0:
            if v & (1 << (orig_bits - 1)):
                v -= 1 << orig_bits
        return v

    def write_byte(self, c: int):
        self.write_bits(c & 0xFF, 8)

    def write_short(self, c: int):
        self.write_bits(c & 0xFFFF, 16)

    def write_long(self, c: int):
        self.write_bits(c & 0xFFFFFFFF, 32)

    def write_string(self, s: str):
        raw = s.encode("latin-1")
        for b in raw:
            self.write_byte(ord(".") if b > 127 else b)
        self.write_byte(0)

    def read_byte(self) -> int:
        c = self.read_bits(8) & 0xFF
        if self.readcount > self.cursize:
            return -1
        return c

    def read_short(self) -> int:
        c = self.read_bits(16)
        if c >= 0x8000:
            c -= 0x10000
        if self.readcount > self.cursize:
            return -1
        return c

    def read_long(self) -> int:
        c = self.read_bits(32)
        if c >= 0x80000000:
            c -= 0x100000000
        if self.readcount > self.cursize:
            return -1
        return c

    def read_data(self, length: int) -> bytes:
        out = bytearray(length)
        for i in range(length):
            b = self.read_byte()
            out[i] = 0 if b < 0 else b
        return bytes(out)

    def read_string(self, max_len: int = 1024) -> str:
        out = bytearray()
        while True:
            c = self.read_byte()
            if c <= 0 or c == 255:
                break
            if len(out) < max_len - 1:
                out.append(ord(".") if c == ord("%") else c)
        return out.decode("latin-1")

    def read_big_string(self) -> str:
        return self.read_string(8192)

    def to_bytes(self) -> bytes:
        return bytes(self.data[: self.cursize])


def com_hash_key(s: str, maxlen: int = 32) -> int:
    raw = s.encode("latin-1")[:maxlen]
    h = 0
    for i, b in enumerate(raw):
        # C `char` on x86_64/arm64 is signed char
        sb = b - 256 if b >= 128 else b
        h = (h + sb * (119 + i)) & 0xFFFFFFFF
    # Convert to signed 32-bit for arithmetic right shifts
    if h >= 0x80000000:
        h -= 0x100000000
    return (h ^ (h >> 10) ^ (h >> 20)) & 0xFFFFFFFF


def angle2short(deg: float) -> int:
    return int(deg * 65536.0 / 360.0) & 0xFFFF


def short2angle(s: int) -> float:
    return s * (360.0 / 65536.0)


def u32_to_f32(u: int) -> float:
    return struct.unpack("<f", struct.pack("<I", u & 0xFFFFFFFF))[0]


def clamp_char(v: int) -> int:
    return max(-128, min(127, int(v)))


@dataclass
class UserCmd:
    serverTime: int = 0
    angles: List[int] = field(default_factory=lambda: [0, 0, 0])  # [pitch, yaw, roll] as angle2short
    buttons: int = 0
    weapon: int = 0
    forwardmove: int = 0
    rightmove: int = 0
    upmove: int = 0


def write_delta_key(msg: BitMsg, key: int, old_v: int, new_v: int, bits: int):
    if old_v == new_v:
        msg.write_bits(0, 1)
        return
    msg.write_bits(1, 1)
    msg.write_bits((new_v ^ key), bits)


def write_delta_usercmd_key(msg: BitMsg, key: int, frm: UserCmd, to: UserCmd):
    dt = to.serverTime - frm.serverTime
    if 0 <= dt < 256:
        msg.write_bits(1, 1)
        msg.write_bits(dt, 8)
    else:
        msg.write_bits(0, 1)
        msg.write_bits(to.serverTime, 32)

    if (
        frm.angles[0] == to.angles[0]
        and frm.angles[1] == to.angles[1]
        and frm.angles[2] == to.angles[2]
        and frm.forwardmove == to.forwardmove
        and frm.rightmove == to.rightmove
        and frm.upmove == to.upmove
        and frm.buttons == to.buttons
        and frm.weapon == to.weapon
    ):
        msg.write_bits(0, 1)
        return

    k = (key ^ to.serverTime) & 0xFFFFFFFF
    msg.write_bits(1, 1)
    write_delta_key(msg, k, frm.angles[0] & 0xFFFF, to.angles[0] & 0xFFFF, 16)
    write_delta_key(msg, k, frm.angles[1] & 0xFFFF, to.angles[1] & 0xFFFF, 16)
    write_delta_key(msg, k, frm.angles[2] & 0xFFFF, to.angles[2] & 0xFFFF, 16)
    write_delta_key(msg, k, frm.forwardmove & 0xFF, to.forwardmove & 0xFF, 8)
    write_delta_key(msg, k, frm.rightmove & 0xFF, to.rightmove & 0xFF, 8)
    write_delta_key(msg, k, frm.upmove & 0xFF, to.upmove & 0xFF, 8)
    write_delta_key(msg, k, frm.buttons & 0xFFFF, to.buttons & 0xFFFF, 16)
    write_delta_key(msg, k, frm.weapon & 0xFF, to.weapon & 0xFF, 8)


def new_empty_entity() -> Dict[str, object]:
    return {name: (0.0 if bits == 0 else 0) for name, bits in ENTITYSTATE_FIELDS}


def read_delta_entity(msg: BitMsg, frm: Dict[str, object], number: int) -> Tuple[Optional[Dict[str, object]], bool]:
    """Returns (entity_dict_or_None_if_removed, removed)."""
    if msg.read_bits(1) == 1:
        return None, True
    if msg.read_bits(1) == 0:
        out = dict(frm)
        out["_number"] = number
        return out, False

    lc = msg.read_byte()
    out = dict(frm)
    out["_number"] = number
    for i in range(lc):
        name, bits = ENTITYSTATE_FIELDS[i]
        if msg.read_bits(1) == 0:
            continue
        if bits == 0:
            if msg.read_bits(1) == 0:
                out[name] = 0.0
            else:
                if msg.read_bits(1) == 0:
                    trunc = msg.read_bits(FLOAT_INT_BITS) - FLOAT_INT_BIAS
                    out[name] = float(trunc)
                else:
                    raw = msg.read_bits(32)
                    out[name] = u32_to_f32(raw)
        else:
            if msg.read_bits(1) == 0:
                out[name] = 0
            else:
                out[name] = msg.read_bits(bits)
    return out, False


def new_empty_playerstate() -> Dict[str, object]:
    ps: Dict[str, object] = {name: (0.0 if bits == 0 else 0) for name, bits in PLAYERSTATE_FIELDS}
    ps["stats"] = [0] * 16
    ps["persistant"] = [0] * 16
    ps["ammo"] = [0] * 16
    ps["powerups"] = [0] * 16
    return ps


def copy_playerstate(ps: Dict[str, object]) -> Dict[str, object]:
    out = dict(ps)
    out["stats"] = list(ps["stats"])
    out["persistant"] = list(ps["persistant"])
    out["ammo"] = list(ps["ammo"])
    out["powerups"] = list(ps["powerups"])
    return out


def read_delta_playerstate(msg: BitMsg, frm: Optional[Dict[str, object]]) -> Dict[str, object]:
    out = new_empty_playerstate() if frm is None else copy_playerstate(frm)
    lc = msg.read_byte()
    for i in range(lc):
        name, bits = PLAYERSTATE_FIELDS[i]
        if msg.read_bits(1) == 0:
            continue
        if bits == 0:
            if msg.read_bits(1) == 0:
                trunc = msg.read_bits(FLOAT_INT_BITS) - FLOAT_INT_BIAS
                out[name] = float(trunc)
            else:
                raw = msg.read_bits(32)
                out[name] = u32_to_f32(raw)
        else:
            out[name] = msg.read_bits(bits)

    if msg.read_bits(1):
        # stats
        if msg.read_bits(1):
            bits_mask = msg.read_bits(16)
            for i in range(16):
                if bits_mask & (1 << i):
                    out["stats"][i] = msg.read_short()
        # persistant
        if msg.read_bits(1):
            bits_mask = msg.read_bits(16)
            for i in range(16):
                if bits_mask & (1 << i):
                    out["persistant"][i] = msg.read_short()
        # ammo
        if msg.read_bits(1):
            bits_mask = msg.read_bits(16)
            for i in range(16):
                if bits_mask & (1 << i):
                    out["ammo"][i] = msg.read_short()
        # powerups
        if msg.read_bits(1):
            bits_mask = msg.read_bits(16)
            for i in range(16):
                if bits_mask & (1 << i):
                    out["powerups"][i] = msg.read_long()
    return out


def parse_infostring(s: str) -> Dict[str, str]:
    parts = s.split("\\")
    if parts and parts[0] == "":
        parts = parts[1:]
    res = {}
    for i in range(0, len(parts) - 1, 2):
        res[parts[i]] = parts[i + 1]
    return res


@dataclass
class Snapshot:
    message_num: int
    server_time: int
    delta_num: int
    snap_flags: int
    valid: bool
    ps: Dict[str, object]
    entities: Dict[int, Dict[str, object]] = field(default_factory=dict)


class UrTClient:
    """Clean-room id Tech 3 / UrT 4.3.4 Protocol 68 UDP client."""

    def __init__(self, host: str = "127.0.0.1", port: int = 27969, qport: int = 41337, name: str = "OracleBot"):
        self.host = host
        self.port = port
        self.qport = qport & 0xFFFF
        self.name = name
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.sock.settimeout(0.05)

        self.challenge = 0
        self.outgoing_seq = 1
        self.incoming_seq = 0

        # Fragment reassembly
        self.frag_seq = -1
        self.frag_buf = bytearray()

        # Protocol state
        self.server_id = 0
        self.checksum_feed = 0
        self.client_num = 0
        self.configstrings: Dict[int, str] = {}
        self.baselines: Dict[int, Dict[str, object]] = {}

        # Reliable commands
        self.server_cmd_seq = 0
        self.server_cmds: List[str] = [""] * MAX_RELIABLE_COMMANDS
        self.reliable_seq = 0
        self.reliable_ack = 0
        self.reliable_cmds: List[str] = [""] * MAX_RELIABLE_COMMANDS

        # Snapshots
        self.snapshots: Dict[int, Snapshot] = {}
        self.latest_snap: Optional[Snapshot] = None
        self.received_snapshots: List[Snapshot] = []
        self.server_messages_log: List[str] = []

        # Outgoing cmd tracking
        self.cmd_history: List[UserCmd] = []
        self.got_gamestate = False

    def close(self):
        self.sock.close()

    def _send_oob(self, text: str):
        pkt = b"\xff\xff\xff\xff" + text.encode("latin-1")
        self.sock.sendto(pkt, (self.host, self.port))

    def _recv_raw(self, timeout: float = 0.05) -> Optional[bytes]:
        self.sock.settimeout(timeout)
        try:
            data, _ = self.sock.recvfrom(65536)
            return data
        except (socket.timeout, BlockingIOError):
            return None

    def connect(self, timeout: float = 8.0):
        """Perform getchallenge -> connect -> svc_gamestate handshake."""
        deadline = time.time() + timeout
        # Step 1: getchallenge
        while time.time() < deadline:
            self._send_oob("getchallenge")
            raw = self._recv_raw(0.2)
            if raw and raw.startswith(b"\xff\xff\xff\xff"):
                txt = raw[4:].decode("latin-1", errors="replace").strip()
                if txt.startswith("challengeResponse"):
                    self.challenge = int(txt.split()[1])
                    break
        else:
            raise TimeoutError("Timed out waiting for challengeResponse from UrT server")

        # Step 2: connect
        userinfo = (
            f"\\cg_predictItems\\1\\cl_anonymous\\0\\color1\\4\\color2\\5"
            f"\\handicap\\100\\headmodel\\sarge\\model\\sarge\\name\\{self.name}"
            f"\\protocol\\{PROTOCOL_VERSION}\\qport\\{self.qport}\\rate\\90000"
            f"\\snaps\\20\\racered\\2\\raceblue\\2\\racefree\\0"
            f"\\gear\\GLAORAA\\challenge\\{self.challenge}"
        )
        connected = False
        connect_payload = f'"{userinfo}"'.encode("latin-1")
        connect_pkt = b"\xff\xff\xff\xffconnect " + huff_compress_dynamic(connect_payload)
        while time.time() < deadline:
            self.sock.sendto(connect_pkt, (self.host, self.port))
            raw = self._recv_raw(0.2)
            if raw and raw.startswith(b"\xff\xff\xff\xff"):
                txt = raw[4:].decode("latin-1", errors="replace").strip()
                if txt.startswith("connectResponse"):
                    connected = True
                    break
                if txt.startswith("print"):
                    raise RuntimeError(f"UrT server rejected connect: {txt}")
        if not connected:
            raise TimeoutError("Timed out waiting for connectResponse")

        # Step 3: send empty packet to trigger svc_gamestate, then pump until gamestate arrives
        self._send_client_packet([])
        while time.time() < deadline and not self.got_gamestate:
            self.poll(0.05)
            if not self.got_gamestate:
                self._send_client_packet([])
        if not self.got_gamestate:
            raise TimeoutError("Timed out waiting for svc_gamestate")

        # Send initial priming usercmd so server calls SV_ClientEnterWorld
        init_cmd = UserCmd(serverTime=1000)
        self.send_usercmds([init_cmd])
        t_prime = time.time() + 2.0
        while time.time() < t_prime and self.latest_snap is None:
            self.poll(0.02)
            if self.latest_snap is None:
                self.send_usercmds([init_cmd])
        if self.latest_snap is None:
            raise TimeoutError("Timed out waiting for first snapshot after priming")

    def add_reliable_command(self, cmd: str):
        self.reliable_seq += 1
        self.reliable_cmds[self.reliable_seq & (MAX_RELIABLE_COMMANDS - 1)] = cmd

    def _cl_netchan_encode(self, payload: bytearray, server_id: int, msg_ack: int, rel_ack: int):
        if len(payload) <= CL_ENCODE_START:
            return
        s = self.server_cmds[rel_ack & (MAX_RELIABLE_COMMANDS - 1)].encode("latin-1")
        key = (self.challenge ^ server_id ^ msg_ack) & 0xFF
        idx = 0
        slen = len(s)
        for i in range(CL_ENCODE_START, len(payload)):
            if idx >= slen:
                idx = 0
            ch = 0 if slen == 0 else s[idx]
            if ch > 127 or ch == ord("%"):
                ch = ord(".")
            key = (key ^ ((ch << (i & 1)) & 0xFF)) & 0xFF
            idx += 1
            payload[i] ^= key

    def _cl_netchan_decode(self, msg: BitMsg, sequence: int):
        # msg.readcount is 4 (just after sequence), msg.bit is 32
        srdc, sbit, soob = msg.readcount, msg.bit, msg.oob
        msg.oob = False
        rel_ack = msg.read_long()
        msg.readcount, msg.bit, msg.oob = srdc, sbit, soob

        s = self.reliable_cmds[rel_ack & (MAX_RELIABLE_COMMANDS - 1)].encode("latin-1")
        key = (self.challenge ^ sequence) & 0xFF
        idx = 0
        slen = len(s)
        start = msg.readcount + CL_DECODE_START
        for i in range(start, msg.cursize):
            if idx >= slen:
                idx = 0
            ch = 0 if slen == 0 else s[idx]
            if ch > 127 or ch == ord("%"):
                ch = ord(".")
            key = (key ^ ((ch << (i & 1)) & 0xFF)) & 0xFF
            idx += 1
            msg.data[i] ^= key

    def _send_client_packet(self, cmds: List[UserCmd], nodelta: bool = False):
        msg = BitMsg(oob=False)
        msg.write_long(self.server_id)
        msg.write_long(self.incoming_seq)
        msg.write_long(self.server_cmd_seq)

        for seq in range(self.reliable_ack + 1, self.reliable_seq + 1):
            msg.write_byte(CLC_CLIENTCOMMAND)
            msg.write_long(seq)
            msg.write_string(self.reliable_cmds[seq & (MAX_RELIABLE_COMMANDS - 1)])

        if cmds:
            use_nodelta = (
                nodelta
                or (self.latest_snap is None)
                or (not self.latest_snap.valid)
                or (self.incoming_seq != self.latest_snap.message_num)
            )
            msg.write_byte(CLC_MOVENODELTA if use_nodelta else CLC_MOVE)
            msg.write_byte(len(cmds))

            key = self.checksum_feed & 0xFFFFFFFF
            key ^= self.incoming_seq & 0xFFFFFFFF
            key ^= com_hash_key(self.server_cmds[self.server_cmd_seq & (MAX_RELIABLE_COMMANDS - 1)], 32)
            key &= 0xFFFFFFFF

            old_cmd = UserCmd()
            for cmd in cmds:
                write_delta_usercmd_key(msg, key, old_cmd, cmd)
                old_cmd = cmd

        msg.write_byte(CLC_EOF)
        payload = bytearray(msg.to_bytes())
        self._cl_netchan_encode(payload, self.server_id, self.incoming_seq, self.server_cmd_seq)

        header = struct.pack("<IH", self.outgoing_seq & 0xFFFFFFFF, self.qport)
        self.outgoing_seq += 1
        self.sock.sendto(header + bytes(payload), (self.host, self.port))

    def send_usercmds(self, cmds: List[UserCmd], nodelta: bool = False):
        self._send_client_packet(cmds, nodelta=nodelta)

    def poll(self, timeout: float = 0.01) -> List[Snapshot]:
        """Drain all pending UDP packets and return any newly received snapshots."""
        new_snaps: List[Snapshot] = []
        first = True
        while True:
            raw = self._recv_raw(timeout if first else 0.0)
            first = False
            if raw is None:
                break
            if len(raw) < 4:
                continue
            if raw[:4] == b"\xff\xff\xff\xff":
                # OOB message
                continue
            snap = self._process_packet(raw)
            if snap is not None and snap.valid:
                new_snaps.append(snap)
        return new_snaps

    def _process_packet(self, raw: bytes) -> Optional[Snapshot]:
        seq = struct.unpack_from("<I", raw, 0)[0]
        fragmented = bool(seq & FRAGMENT_BIT)
        seq &= ~FRAGMENT_BIT

        if seq <= self.incoming_seq:
            return None

        if fragmented:
            frag_start, frag_len = struct.unpack_from("<HH", raw, 4)
            if seq != self.frag_seq:
                self.frag_seq = seq
                self.frag_buf = bytearray()
            if frag_start != len(self.frag_buf):
                return None
            self.frag_buf.extend(raw[8 : 8 + frag_len])
            if frag_len == FRAGMENT_SIZE:
                return None
            full = struct.pack("<I", seq) + bytes(self.frag_buf)
            self.frag_buf = bytearray()
            self.incoming_seq = seq
            msg = BitMsg(bytearray(full), oob=False)
            msg.readcount = 4
            msg.bit = 32
        else:
            self.incoming_seq = seq
            msg = BitMsg(bytearray(raw), oob=False)
            msg.readcount = 4
            msg.bit = 32

        self._cl_netchan_decode(msg, seq)
        return self._parse_server_message(msg, seq)

    def _parse_server_message(self, msg: BitMsg, seq: int) -> Optional[Snapshot]:
        msg.oob = False
        rel_ack = msg.read_long()
        if rel_ack > self.reliable_ack:
            self.reliable_ack = rel_ack

        snap_out: Optional[Snapshot] = None
        while True:
            if msg.readcount > msg.cursize:
                break
            cmd = msg.read_byte()
            if cmd == SVC_EOF or cmd < 0:
                break
            if cmd == SVC_NOP:
                continue
            elif cmd == SVC_SERVERCOMMAND:
                sc_seq = msg.read_long()
                s = msg.read_string()
                if sc_seq > self.server_cmd_seq:
                    self.server_cmd_seq = sc_seq
                    self.server_cmds[sc_seq & (MAX_RELIABLE_COMMANDS - 1)] = s
                    self.server_messages_log.append(s)
            elif cmd == SVC_GAMESTATE:
                self._parse_gamestate(msg)
            elif cmd == SVC_SNAPSHOT:
                snap_out = self._parse_snapshot(msg, seq)
            else:
                raise RuntimeError(f"Unknown svc command {cmd} at readcount={msg.readcount}/{msg.cursize}")
        return snap_out

    def _parse_gamestate(self, msg: BitMsg):
        self.server_cmd_seq = msg.read_long()
        self.configstrings.clear()
        self.baselines.clear()
        null_ent = new_empty_entity()

        while True:
            cmd = msg.read_byte()
            if cmd == SVC_EOF or cmd < 0:
                break
            if cmd == SVC_CONFIGSTRING:
                idx = msg.read_short()
                s = msg.read_big_string()
                self.configstrings[idx] = s
            elif cmd == SVC_BASELINE:
                newnum = msg.read_bits(GENTITYNUM_BITS)
                ent, _ = read_delta_entity(msg, null_ent, newnum)
                if ent is not None:
                    self.baselines[newnum] = ent
            else:
                raise RuntimeError(f"Bad gamestate cmd {cmd}")

        self.client_num = msg.read_long()
        self.checksum_feed = msg.read_long()

        sysinfo = parse_infostring(self.configstrings.get(1, ""))
        self.server_id = int(sysinfo.get("sv_serverid", "0"))
        self.got_gamestate = True

    def _parse_snapshot(self, msg: BitMsg, seq: int) -> Snapshot:
        server_time = msg.read_long()
        delta_byte = msg.read_byte()
        delta_num = -1 if delta_byte == 0 else (seq - delta_byte)
        snap_flags = msg.read_byte()

        areamask_len = msg.read_byte()
        _ = msg.read_data(areamask_len)

        old_snap = self.snapshots.get(delta_num) if delta_num > 0 else None
        valid = (delta_num <= 0) or (old_snap is not None and old_snap.valid)

        ps = read_delta_playerstate(msg, old_snap.ps if old_snap is not None else None)
        entities = self._parse_packet_entities(msg, old_snap)

        snap = Snapshot(
            message_num=seq,
            server_time=server_time,
            delta_num=delta_num,
            snap_flags=snap_flags,
            valid=valid,
            ps=ps,
            entities=entities,
        )
        if valid:
            self.snapshots[seq] = snap
            # Prune old snapshots beyond PACKET_BACKUP
            if len(self.snapshots) > PACKET_BACKUP * 2:
                cutoff = seq - PACKET_BACKUP
                for k in [k for k in self.snapshots if k < cutoff]:
                    del self.snapshots[k]
            self.latest_snap = snap
            self.received_snapshots.append(snap)
        return snap

    def _parse_packet_entities(self, msg: BitMsg, old_snap: Optional[Snapshot]) -> Dict[int, Dict[str, object]]:
        new_ents: Dict[int, Dict[str, object]] = {}
        old_nums = sorted(old_snap.entities.keys()) if old_snap is not None else []
        old_idx = 0
        old_num = old_nums[0] if old_nums else 99999
        null_ent = new_empty_entity()

        while True:
            newnum = msg.read_bits(GENTITYNUM_BITS)
            if newnum == MAX_GENTITIES - 1:
                break
            while old_num < newnum:
                new_ents[old_num] = old_snap.entities[old_num]
                old_idx += 1
                old_num = old_nums[old_idx] if old_idx < len(old_nums) else 99999

            if old_num == newnum:
                ent, removed = read_delta_entity(msg, old_snap.entities[old_num], newnum)
                if not removed and ent is not None:
                    new_ents[newnum] = ent
                old_idx += 1
                old_num = old_nums[old_idx] if old_idx < len(old_nums) else 99999
            else:
                base = self.baselines.get(newnum, null_ent)
                ent, removed = read_delta_entity(msg, base, newnum)
                if not removed and ent is not None:
                    new_ents[newnum] = ent

        while old_num != 99999:
            new_ents[old_num] = old_snap.entities[old_num]
            old_idx += 1
            old_num = old_nums[old_idx] if old_idx < len(old_nums) else 99999

        return new_ents


if __name__ == "__main__":
    print("q3_proto self-check: initializing Q3 Huffman tree...")
    h = get_huffman()
    print(f"Huffman ready (code len for 0x00 = {len(h.encode_table[0])} bits, 0xFF = {len(h.encode_table[255])} bits)")
    m = BitMsg()
    m.write_long(0x12345678)
    m.write_string("hello urt 4.3.4")
    raw = m.to_bytes()
    r = BitMsg(bytearray(raw))
    assert r.read_long() == 0x12345678
    assert r.read_string() == "hello urt 4.3.4"
    print("BitMsg round-trip OK!")
