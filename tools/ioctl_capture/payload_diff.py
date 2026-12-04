import json, sys, struct
sys.path.insert(0, "tools/ioctl_capture")
from replay_diff import step_of
def load(paths):
    first = {}
    for p in paths:
        for line in open(p):
            r = json.loads(line); s = step_of(r)
            if s["kind"] != "control" or "pout" not in r: continue
            key = (s["cmd"], r.get("pin", "")[:64])  # same command + same request prefix
            first.setdefault(key, (s, bytes.fromhex(r["pout"])))
    return first
stock = load(sys.argv[1].split(",")); ours = load(sys.argv[2].split(","))
rows = []
for k in sorted(set(stock) & set(ours)):
    (ss, sb), (os_, ob) = stock[k], ours[k]
    if sb == ob and ss["status"] == os_["status"]: continue
    words = []
    for off in range(0, min(len(sb), len(ob)) // 4 * 4, 4):
        a, b = struct.unpack_from("<I", sb, off)[0], struct.unpack_from("<I", ob, off)[0]
        if a != b: words.append(f"+{off:#x}:{a:#x}->{b:#x}")
    rows.append(f"cmd={k[0]:#010x} status {ss['status']}->{os_['status']} size {len(sb)}/{len(ob)} nwords={len(words)} " + " ".join(words[:8]))
print("\n".join(rows)); print(f"# {len(rows)} differing (cmd,request) pairs of {len(set(stock)&set(ours))} common; stock-only {len(set(stock)-set(ours))}, ours-only {len(set(ours)-set(stock))}")
