"""The wire that leads out of the PC: what QEMU has written into net.pcap (contract, 15.3).

    wire = Wire(pc)             all starts of this PC, the oldest first
    wire.holds(b"...")          whether these bytes went over it, in one packet or in several
    wire.connections            (address, port) of each connection that the PC has begun
    wire.streams                {(start, from, port, to, port): the bytes that went this way}
    wire.sent                   how many packets of any kind the PC has sent
"""

import re
import struct
from pathlib import Path

PC = "10.0.2.15"                # the address that QEMU's network gives to the PC
CARD = bytes.fromhex("525400123456")    # the number that QEMU gives to the first network card


def _packets(path):
    """The packets of one file, each as it was on the wire. The last one may be cut off: the PC is still on."""
    data, at = Path(path).read_bytes(), 24
    if data[:4] not in (b"", b"\xd4\xc3\xb2\xa1"):
        raise ValueError(f"{path} is no pcap file of this kind of computer")
    while at + 16 <= len(data):
        length, = struct.unpack_from("<I", data, at + 8)
        yield data[at + 16:at + 16 + length]
        at += 16 + length


class Wire:
    def __init__(self, pc):
        files = sorted(pc.run.glob("net.start*.pcap"), key=lambda path: int(re.search(r"\d+", path.name).group()))
        self.raw, self.streams, self.connections, self.others, self.sent = [], {}, [], [], 0
        for start, path in enumerate([*files, pc.run / "net.pcap"], 1):
            due = {}                                    # the number of the next byte of each stream
            for packet in _packets(path):
                self.raw.append(packet)
                self.sent += packet[6:12] == CARD
                self._take(start, packet, due)

    def _take(self, start, packet, due):
        kind, ip = packet[12:14], packet[14:]
        if kind == b"\x08\x06":
            return                                      # ARP: who has this address
        if kind != b"\x08\x00":
            self.others.append(packet)
            return
        length, protocol = int.from_bytes(ip[2:4], "big"), ip[9]
        source, to = (".".join(map(str, ip[at:at + 4])) for at in (12, 16))
        body = ip[(ip[0] & 15) * 4:length]
        from_port, to_port = struct.unpack_from(">HH", body)
        if protocol != 6:
            if not (protocol == 17 and {from_port, to_port} & {53, 67, 68}):
                self.others.append(packet)              # neither DNS nor DHCP
            return
        number, flags, data = int.from_bytes(body[4:8], "big"), body[13], body[(body[12] >> 4) * 4:]
        way = (start, source, from_port, to, to_port)
        if flags & 2:                                   # SYN: a new connection, also with the ports of an old one
            due[way] = number + 1 & 0xffffffff
            self.streams.setdefault(way, bytearray())
            if source == PC and not flags & 16:
                self.connections.append((to, to_port))
        elif way in due and data:
            known = due[way] - number & 0xffffffff      # so many bytes of it came before
            if known < len(data):
                self.streams[way] += data[known:]
                due[way] = number + len(data) & 0xffffffff

    def holds(self, wanted):
        return any(wanted in packet for packet in self.raw) or any(wanted in stream for stream in self.streams.values())
