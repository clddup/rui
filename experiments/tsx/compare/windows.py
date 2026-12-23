"""Time only this harness's two window processes on macOS. No system input/AX."""
from pathlib import Path
import ctypes as c
import os, time, subprocess, select, csv, sys
from statistics import median

root = Path(os.environ.get('CARGO_TARGET_DIR','target')).resolve() / 'release'
out = Path("target/shared")
out.mkdir(exist_ok=True, parents=True)
lib = c.CDLL('/usr/lib/libproc.dylib', use_errno=True)
def sample(pid):
    # Darwin struct rusage_info_v4: 16-byte uuid, followed by uint64_t fields.
    data = (c.c_uint64*128)()
    if lib.proc_pid_rusage(pid,4,c.byref(data)) != 0: raise OSError(c.get_errno())
    return data[9]/1e6, data[8]/1e6, data[30]/1e6

def run(name, seconds, trial, writer):
    exe = root / ('cart-' + name)
    start = time.perf_counter()
    with subprocess.Popen([str(exe)],stdout=subprocess.PIPE) as p:
        try:
            if not select.select([p.stdout], [], [], 10)[0] or p.stdout.readline()!=b'tree\n':
                raise RuntimeError(f'{name}: no initial render')
            ready = time.perf_counter()
            startup = (ready-start)*1000
            records=[]
            while True:
                elapsed=time.perf_counter()-ready
                values=sample(p.pid)
                records.append((elapsed,*values))
                writer.writerow([trial,name,p.pid,startup,elapsed,*values])
                if elapsed >= seconds: break
                time.sleep(.025)
            print(trial, name, 'tree, active, late, peak',*[round(v,3) for v in
                (startup,max(r[1] for r in records if r[0]<1),
                 median(r[1] for r in records if r[0]>seconds-1), records[-1][3])],flush=True)
            if seconds>=10:
                with (out/f'{name}-{trial}.footprint').open('w') as fp:
                    subprocess.run(['/usr/bin/footprint','-f','bytes','-w','-p',str(p.pid)],stdout=fp,check=True,timeout=10)
        finally:
            if p.poll() is None:
                p.terminate()
                try: p.wait(timeout=2)
                except subprocess.TimeoutExpired: p.kill()

if __name__=='__main__':
    n=int(sys.argv[1]) if len(sys.argv)>1 else 6
    seconds=float(sys.argv[2]) if len(sys.argv)>2 else 5
    file = f'windows-{n}.csv' if seconds < 10 else f'long-{n}.csv'
    with (out/file).open('w') as fp:
        writer=csv.writer(fp)
        writer.writerow('pair,name,pid,startup_ms,elapsed,footprint,rss,peak'.split(','))
        for i in range(n):
            for name in (['native','script'] if i%2==0 else ['script','native']):
                run(name,seconds,i,writer)
                fp.flush()
