"""List the super-surface ranges stock writes before each PMGR (unit 0x18) command, first init of a
trace-arm capture (lab guest: BAR0 0x81000000, super-surface base BAR3 0x701000a000). usage: pmgr_regions.py TRACE
"""
import sys
trace=sys.argv[1]; BAR0=0x81000000; QA4=0x7010012200; QA0=0x701000a200; SS=0x701000a000
mem={}; writes=[]; phase='-'; done=0
def ranges(ws):
    ws=sorted(set(ws)); out=[]
    for a in ws:
        if out and a<=out[-1][1]+8: out[-1][1]=a
        else: out.append([a,a])
    return out
for line in open(trace,errors='replace'):
    f=line.split()
    if not f: continue
    if f[0]=='MARK':
        phase=f[-1]
        if phase=='smi_power': break
        continue
    if f[0]!='W': continue
    w,ts,a,v=int(f[1]),f[2],int(f[4],16),int(f[5],16)
    if a in (BAR0+0x10a4a4, BAR0+0x10a4a0):
        base=QA4 if a==BAR0+0x10a4a4 else QA0
        e=base+((v-1)%16)*0x800
        if mem.get(e+8)==0x18:
            op=mem.get(e+0x14+2,0); grp=mem.get(e+0x14+16,0)|(mem.get(e+0x14+17,0)<<8)
            rs=[r for r in ranges([x for x in writes if not (QA0<=x<QA0+0x10000)]) ]
            print(f"{ts} PMGR op={op} word16=0x{grp:x}: " + ", ".join(f"ss+0x{r[0]-SS:x}..+0x{r[1]-SS+8:x}" for r in rs[:6]) + (f" (+{len(rs)-6} more)" if len(rs)>6 else ""))
        writes=[]
        continue
    if a>=SS and a<SS+0x400000 and v!=0: writes.append(a)
    for i in range(w): mem[a+i]=(v>>(8*i))&0xff
