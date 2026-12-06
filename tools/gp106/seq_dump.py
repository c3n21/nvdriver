"""Extract the PMU SEQ (unit 0x02) scripts stock posts, from a GP106 trace-arm mmiotrace.

The script is read from the super-surface image (+0x206f60, base BAR3 0x701000a000 in the lab guest) at the moment
each unit-0x02 command is posted on the 0x10a4a0 queue; its length is the dword at payload +0x18.
usage: seq_dump.py TRACE OUTDIR   (writes seq-NN-<phase>-<ts>.bin)
"""
import sys
trace, out = sys.argv[1], sys.argv[2]
BAR0=0x81000000; QA0=0x701000a200; SS=0x701000a000; SCRIPT=SS+0x206f60
mem={}; phase='-'; n=0
for line in open(trace, errors='replace'):
    f=line.split()
    if not f: continue
    if f[0]=='MARK': phase=f[-1]; continue
    if f[0]!='W': continue
    w,ts,a,v=int(f[1]),f[2],int(f[4],16),int(f[5],16)
    if a==BAR0+0x10a4a0:
        e=QA0+((v-1)%16)*0x800
        if mem.get(e+8)==0x02:
            p=bytes(mem.get(e+0x14+i,0) for i in range(0x20))
            ln=int.from_bytes(p[0x18:0x1c],'little')
            scr=bytes(mem.get(SCRIPT+i,0) for i in range(ln))
            n+=1
            open(f'{out}/seq-{n:02d}-{phase}-{ts}.bin','wb').write(scr)
            print(ts,phase,'len',hex(ln),'nonzero',sum(1 for b in scr if b))
        continue
    for i in range(w): mem[a+i]=(v>>(8*i))&0xff
