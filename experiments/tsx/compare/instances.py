"""Optional: pass the old cart-model path for paired private vs shared VM runs."""
import csv
import subprocess
import sys
from windows import root, sample, out

cases = [('native', root/'cart-model', 'native'), ('script', root/'cart-model', 'script')]
if len(sys.argv) == 2:
    cases.append(('private', sys.argv[1], 'script'))

with (out/'instances.csv').open('w') as fp:
    writer = csv.writer(fp)
    writer.writerow(['trial', 'kind', 'count', 'ns', 'footprint', 'rss', 'peak'])
    for trial in range(6):
        for label, binary, name in (cases if trial % 2 == 0 else reversed(cases)):
            with subprocess.Popen([str(binary), name], stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, text=True) as p:
                for n in [0, 1, 10, 50, 100]:
                    count, ns = p.stdout.readline().strip().split(',')
                    assert int(count) == n
                    writer.writerow([trial, label, count, ns, *sample(p.pid)])
                    p.stdin.write('\n')
                    p.stdin.flush()
                assert p.wait(timeout=4) == 0
