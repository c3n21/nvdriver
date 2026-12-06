#!/usr/bin/env python3
"""Decode GP106 DP AUX / I2C-over-AUX transactions from an mmiotrace.

Register block [D] (580.178.04 _nv026138rm, _nv026154rm, _nv013216rm, _nv013218rm,
_nv026144rm, _nv026272rm):
  Base = 0xd940 + port * 0x50  (port 0..6)
  -0x10.. -0x04 (0xd930..0xd93c): DATA_OUT[0..3]
  +0x00.. +0x0c (0xd940..0xd94c): DATA_IN[0..3]
  +0x10         (0xd950):         ADDR (20-bit DPCD / 7-bit I2C addr)
  +0x14         (0xd954):         CTRL
      bits 3:0   (0x0000_000f): TRANSACTLEN (length - 1, 0..15 -> 1..16 bytes)
      bit  8     (0x0000_0100): ADDRESS_ONLY
      bits 15:12 (0x0000_f000): CMD (8=AUXWR, 9=AUXRD, 0=I2CWR, 1=I2CRD, 4=I2C_MOT_WR, 5=I2C_MOT_RD)
      bit  16    (0x0001_0000): TRANSACTREQ (1=start, polled until 0)
      bits 22:20 (0x0070_0000): MODE (0=I2C, 1=DP AUX)
      bit  31    (0x8000_0000): RESET (pulsed 1->0 around transactions)
  +0x18         (0xd958):         STAT
      bits 7:0   (0x0000_00ff): REPLY_M (actual bytes ACKed/returned)
      bits 11:8  (0x0000_0f00): AUXSTAT error/timeout flags (W1C)
      bits 19:16 (0x000f_0000): REPLYTYPE (0=ACK, 1=NACK, 2=DEFER, 8=I2C_DEFER)
      bits 23:20 (0x00f0_0000): AUX_STATE (0=idle)
      bit  28    (0x1000_0000): HPD_STATUS (1=plugged)
  +0x30         (0xd970):         HYBRID_PADCTL (bit 0=EN, bit 1=PD, bits 15:14=TX/RX)

Usage:
  python3 tools/gp106/dp_aux_decode.py <mmiotrace.txt> [--bar0 0x80000000] [--summary]
"""
import argparse
import re
import sys

AUX_BASE = 0xD940
AUX_STRIDE = 0x50
MAX_PORTS = 7

CMD_NAMES = {
    0: "I2CWR",
    1: "I2CRD",
    4: "I2C_MOT_WR",
    5: "I2C_MOT_RD",
    8: "AUXWR",
    9: "AUXRD",
}

REPLY_NAMES = {
    0: "ACK",
    1: "NACK",
    2: "DEFER",
    4: "I2C_NACK",
    8: "I2C_DEFER",
}

DPCD_NAMES = {
    0x00000: "DPCD_REV",
    0x00001: "MAX_LINK_RATE",
    0x00002: "MAX_LANE_COUNT",
    0x00003: "MAX_DOWNSPREAD",
    0x00004: "NORP",
    0x00005: "DOWNSTREAMPORT_PRESENT",
    0x00006: "MAIN_LINK_CHANNEL_CODING",
    0x00007: "DOWN_STREAM_PORT_COUNT",
    0x00008: "RECEIVE_PORT0_CAP_0",
    0x0000A: "RECEIVE_PORT1_CAP_0",
    0x0000E: "TRAINING_AUX_RD_INTERVAL",
    0x00020: "MSTM_CAP",
    0x00021: "NUMBER_OF_AUDIO_ENDPOINTS",
    0x00030: "GUID",
    0x00070: "EDP_DPCD_REV",
    0x00100: "LINK_BW_SET",
    0x00101: "LANE_COUNT_SET",
    0x00102: "TRAINING_PATTERN_SET",
    0x00103: "TRAINING_LANE0_SET",
    0x00104: "TRAINING_LANE1_SET",
    0x00105: "TRAINING_LANE2_SET",
    0x00106: "TRAINING_LANE3_SET",
    0x00107: "DOWNSPREAD_CTRL",
    0x00108: "MAIN_LINK_CHANNEL_CODING_SET",
    0x0010A: "LINK_QUAL_LANE0_SET",
    0x00111: "MSTM_CTRL",
    0x00200: "SINK_COUNT",
    0x00201: "DEVICE_SERVICE_IRQ_VECTOR",
    0x00202: "LANE0_1_STATUS",
    0x00203: "LANE2_3_STATUS",
    0x00204: "LANE_ALIGN_STATUS_UPDATED",
    0x00205: "SINK_STATUS",
    0x00206: "ADJUST_REQUEST_LANE0_1",
    0x00207: "ADJUST_REQUEST_LANE2_3",
    0x00210: "SYMBOL_ERROR_COUNT_LANE0",
    0x00600: "SET_POWER",
    0x02002: "SINK_COUNT_ESI",
    0x02003: "DEVICE_SERVICE_IRQ_VECTOR_ESI0",
    0x02200: "DPCD_REV_EXT",
    0xF0000: "LT_TUNABLE_PHY_REPEATER_FIELD_DATA_STRUCTURE_REV",
    0xF0001: "MAX_LINK_RATE_PHY_REPEATER",
    0xF0002: "PHY_REPEATER_CNT",
    0xF0003: "PHY_REPEATER_MODE",
}


def decode_dpcd_label(cmd: int, addr: int) -> str:
    if cmd in (0, 1, 4, 5):
        if addr == 0x50:
            return "I2C:EDID(0x50)"
        if addr == 0x30:
            return "I2C:EDID_SEG(0x30)"
        return f"I2C:0x{addr:02x}"
    if addr in DPCD_NAMES:
        return DPCD_NAMES[addr]
    if 0x00300 <= addr <= 0x003FF:
        return f"SOURCE_OUI(0x{addr:05x})"
    if 0x00400 <= addr <= 0x004FF:
        return f"SINK_OUI(0x{addr:05x})"
    if 0x00500 <= addr <= 0x005FF:
        return f"BRANCH_OUI(0x{addr:05x})"
    if 0xF0000 <= addr <= 0xF02FF:
        return f"LTTPR(0x{addr:05x})"
    return f"DPCD(0x{addr:05x})"


def pack_bytes(dwords, nbytes):
    out = []
    for i in range(4):
        w = dwords[i]
        out.extend([w & 0xFF, (w >> 8) & 0xFF, (w >> 16) & 0xFF, (w >> 24) & 0xFF])
    return bytes(out[:nbytes])


def parse_edid_summary(edid: bytes) -> dict:
    info = {"length": len(edid)}
    if len(edid) >= 128 and edid[:8] == b"\x00\xff\xff\xff\xff\xff\xff\x00":
        mfg_raw = (edid[8] << 8) | edid[9]
        c1 = chr(((mfg_raw >> 10) & 0x1F) + 64)
        c2 = chr(((mfg_raw >> 5) & 0x1F) + 64)
        c3 = chr((mfg_raw & 0x1F) + 64)
        info["mfg"] = f"{c1}{c2}{c3}"
        info["edid_ver"] = f"{edid[18]}.{edid[19]}"
        info["size_cm"] = f"{edid[21]}x{edid[22]}"
        info["ext_blocks"] = edid[126]
        info["base_checksum_ok"] = (sum(edid[:128]) & 0xFF) == 0
        # Preferred timing block at offset 54
        dtd = edid[54:72]
        pclk_10khz = dtd[0] | (dtd[1] << 8)
        if pclk_10khz:
            h_active = dtd[2] | ((dtd[4] & 0xF0) << 4)
            h_blank = dtd[3] | ((dtd[4] & 0x0F) << 8)
            v_active = dtd[5] | ((dtd[7] & 0xF0) << 4)
            v_blank = dtd[6] | ((dtd[7] & 0x0F) << 8)
            h_total = h_active + h_blank
            v_total = v_active + v_blank
            hz = (pclk_10khz * 10000.0) / (h_total * v_total) if (h_total and v_total) else 0.0
            info["preferred_mode"] = f"{h_active}x{v_active}@{hz:.2f}Hz (pclk={pclk_10khz * 10}kHz)"
    return info


def decode_trace(path: str, bar0: int):
    # Per-port state
    ports = [
        {
            "data_out": [0, 0, 0, 0],
            "data_in": [0, 0, 0, 0],
            "addr": 0,
            "ctrl": 0,
            "pending": None,
            "last_done": None,
        }
        for _ in range(MAX_PORTS)
    ]
    txns = []
    edid_chunks = []
    edid_offset = 0

    line_re = re.compile(r"^([RW])\s+\d+\s+([0-9.]+)\s+\d+\s+(0x[0-9a-fA-F]+)\s+(0x[0-9a-fA-F]+)")
    with open(path, "r", errors="replace") as f:
        for line in f:
            m = line_re.match(line)
            if not m:
                continue
            rw = m.group(1)
            ts = float(m.group(2))
            reg_abs = int(m.group(3), 16)
            val = int(m.group(4), 16)

            off = reg_abs - bar0
            if off < 0xD930 or off >= AUX_BASE + MAX_PORTS * AUX_STRIDE:
                continue

            # Map offset to port (data_out starts at 0xd930 = base - 0x10)
            rel_base = off - 0xD930
            port = rel_base // AUX_STRIDE
            if port >= MAX_PORTS:
                continue
            reg = off - (AUX_BASE + port * AUX_STRIDE)
            p = ports[port]

            if rw == "W":
                if -0x10 <= reg <= -0x04:
                    p["data_out"][(reg + 0x10) // 4] = val
                elif reg == 0x10:
                    p["addr"] = val
                elif reg == 0x14:
                    p["ctrl"] = val
                    if val & 0x10000:  # TRANSACTREQ
                        cmd = (val >> 12) & 0xF
                        req_len = (val & 0xF) + 1
                        addr_only = bool(val & 0x100)
                        data = pack_bytes(p["data_out"], req_len) if cmd in (0, 4, 8) and not addr_only else b""
                        p["pending"] = {
                            "ts": ts,
                            "port": port,
                            "cmd": cmd,
                            "addr": p["addr"],
                            "addr_only": addr_only,
                            "req_len": req_len,
                            "ctrl": val,
                            "stat": None,
                            "reply": None,
                            "err": 0,
                            "reply_len": 0,
                            "data": data,
                            "data_in_seen": 0,
                        }
                        p["last_done"] = None
            else:  # R
                if reg == 0x14:
                    if p["pending"] is not None and (val & 0x10000) == 0:
                        p["last_done"] = p["pending"]
                        p["pending"] = None
                        txns.append(p["last_done"])
                elif reg == 0x18:
                    target = p["last_done"] or p["pending"]
                    if target is not None and target["stat"] is None:
                        target["stat"] = val
                        target["reply"] = (val >> 16) & 0xF
                        target["err"] = (val >> 8) & 0xF
                        target["reply_len"] = val & 0xFF
                elif 0x00 <= reg <= 0x0C:
                    idx = reg // 4
                    p["data_in"][idx] = val
                    if p["last_done"] is not None and p["last_done"]["cmd"] in (1, 5, 9):
                        p["last_done"]["data_in_seen"] |= 1 << idx
                        if p["last_done"]["data_in_seen"] == 0xF or idx == (p["last_done"]["reply_len"] - 1) // 4:
                            n = p["last_done"]["reply_len"] or p["last_done"]["req_len"]
                            p["last_done"]["data"] = pack_bytes(p["data_in"], n)

    # Reassemble I2C EDID reads (0x50) with E-DDC segment (0x30)
    edid_seg = 0
    for t in txns:
        if t["cmd"] in (0, 4) and t["addr"] == 0x30 and t["reply"] == 0 and len(t["data"]) == 1:
            edid_seg = t["data"][0]
        elif t["cmd"] in (0, 4) and t["addr"] == 0x50 and t["reply"] == 0 and len(t["data"]) == 1:
            edid_offset = edid_seg * 256 + t["data"][0]
            if t["data"][0] == 0 and edid_seg == 0:
                pass
        elif t["cmd"] in (1, 5) and t["addr"] == 0x50 and t["reply"] == 0 and t["data"]:
            edid_chunks.append((edid_offset, t["data"]))
            edid_offset += len(t["data"])
            if t["cmd"] == 1:  # I2CRD (MOT=0) resets segment for next sequence
                edid_seg = 0

    edid_bytes = bytearray()
    if edid_chunks:
        max_end = max(off + len(d) for off, d in edid_chunks)
        edid_bytes = bytearray(max_end)
        for off, d in edid_chunks:
            edid_bytes[off : off + len(d)] = d

    return txns, bytes(edid_bytes)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("trace", help="Path to mmiotrace.txt")
    ap.add_argument("--bar0", type=lambda s: int(s, 0), default=0x80000000)
    ap.add_argument("--summary", action="store_true", help="Print summary only")
    ap.add_argument("--redact-edid", action="store_true", help="Redact I2C 0x50 EDID payload bytes")
    args = ap.parse_args()

    txns, edid = decode_trace(args.trace, args.bar0)
    print(f"Total AUX transactions: {len(txns)}")

    if not args.summary:
        for i, t in enumerate(txns):
            cname = CMD_NAMES.get(t["cmd"], f"CMD{t['cmd']}")
            rname = REPLY_NAMES.get(t["reply"], f"R{t['reply']}")
            label = decode_dpcd_label(t["cmd"], t["addr"])
            if args.redact_edid and t["addr"] == 0x50 and t["cmd"] in (1, 5):
                hexdata = f"<EDID {len(t['data'])}B redacted>"
            else:
                hexdata = t["data"].hex(" ") if t["data"] else "-"
            ao = " AO" if t["addr_only"] else ""
            err = f" ERR=0x{t['err']:x}" if t["err"] else ""
            print(
                f"{i:3d} {t['ts']:9.6f} P{t['port']} {cname:10s}{ao} "
                f"{label:48s} req={t['req_len']:2d} -> {rname:9s} "
                f"n={t['reply_len']:2d}{err} data=[{hexdata}]"
            )

    if edid:
        print("\nEDID summary:", parse_edid_summary(edid))


if __name__ == "__main__":
    main()
