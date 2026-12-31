"""Independent vectorized reference and same-host timing harness."""
import json
import os
import platform
import statistics
import subprocess
import time
from pathlib import Path

import numpy as np
import scipy
from scipy.special import expm1

N, D = 32768, 16
ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / 'target/release'


def mix(x):
    x = (x ^ (x >> 30)) * 0xbf58476d1ce4e5b9
    x = (x ^ (x >> 27)) * 0x94d049bb133111eb
    return x ^ (x >> 31)


def child(k, i):
    return mix(k + np.asarray(i, dtype=np.uint64) * 0x9e3779b97f4a7c15 + 0xd1b54a32d192ed03)


def uniform(k, i):
    return ((child(k, i) >> 12) + 0.5) / 4503599627370496.


def run():
    totals = np.zeros((2, 2))
    ids = np.arange(N, dtype=np.uint64)
    for draw in child(mix(np.array([42], dtype=np.uint64)), np.arange(D, dtype=np.uint64)):
        draw = np.array([draw], dtype=np.uint64)
        scale = 0.8 + 0.4 * uniform(child(draw, 0), 0)
        patients = child(child(draw, 1), ids)
        for arm in range(2):
            t = np.zeros(N)
            cost = np.zeros(N)
            qaly = np.zeros(N)
            active = np.arange(N)
            for j in range(3):
                key = child(patients[active], j)
                prog = (np.inf if j == 2 else
                        -np.log(uniform(key, 0)) / ((0.6 + 0.1*j)*(1 - 0.2*arm)))
                death = -np.log(uniform(key, 1)) / (scale * (0.12 + 0.15*j))
                start = t[active]
                dt = np.minimum(np.minimum(prog, death), 10-start)
                w = np.exp(-0.03*start) * (-expm1(-0.03*dt)/0.03)
                cost[active] += (12000 + 3000*j + 1500*arm)*w
                qaly[active] += (0.85 - 0.12*j)*w
                if j < 2:
                    t[active] += dt
                    active = active[(prog <= death) & (t[active] < 10)]
            totals[arm] += [cost.mean(), qaly.mean()]
    return np.floor(totals * [1e5, 1e9] + 0.5).astype(np.int64).ravel().tolist()


def output(*args, **env):
    return subprocess.check_output(args, text=True, env={**os.environ, **env}).strip()


def measure():
    check = run()
    samples = {'python': []}
    checks = {'python': check}
    for _ in range(9):
        start = time.perf_counter()
        result = run()
        samples['python'].append(time.perf_counter()-start)
        if result != check:
            raise ValueError(result)
    threads = min(8, os.cpu_count() or 1)
    for label, exe, n in [('clang', 'reference', 1), ('rust_serial', 'kernel', 1),
                          ('rust', 'kernel', threads)]:
        samples[label] = []
        for line in output(BIN / exe, RAYON_NUM_THREADS=str(n)).splitlines():
            seconds, values = line.split(' ', 1)
            checks[label] = json.loads(values)
            if checks[label] != check:
                raise ValueError((label, checks[label], check))
            samples[label].append(float(seconds))
        if len(samples[label]) != 9:
            raise ValueError(label)
    median = {k: statistics.median(v) for k, v in samples.items()}
    data = dict(host=platform.platform(), cpu=output('sysctl', '-n', 'machdep.cpu.brand_string')
                if platform.system() == 'Darwin' else platform.processor() or platform.machine(),
                logical_cpus=os.cpu_count(), rayon_threads=threads, rust=output('rustc', '-V'),
                clang=output('clang', '--version').splitlines()[0], python=platform.python_version(),
                numpy=np.__version__, scipy=scipy.__version__, draws=D, patients=N, arms=2,
                warmups=1, samples_seconds=samples, median_seconds=median, checksums=checks,
                speedup_vs_python=median['python']/median['rust'],
                speedup_vs_clang=median['clang']/median['rust'],
                serial_speedup_vs_clang=median['clang']/median['rust_serial'])
    print(median, check)
    Path(__file__).with_name('results.json').write_text(json.dumps(data, indent=2)+'\n')


if __name__ == '__main__':
    measure()
