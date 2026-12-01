#!/usr/bin/env python3
"""What on-screen spinners cost a macOS app while nothing else moves, Rune-drawn or Core Animation-driven.

  cargo build --profile perf -p spinner-cost
  python3 scripts/bench-spinner.py --out target/spinner-cost.jsonl

Each run opens one borderless, transparent, click-through, always-on-top window whose pixels are
all at alpha 1/255, so nothing shows while AppKit still counts the window as visible: a hidden,
off-screen or alpha-zero window reads as occluded and Rune stops drawing it. The app is an
accessory app, so it takes no Dock icon or focus.

Configurations (`--only` picks by name):
  idle            16 rows, no spinner: the floor every other run is compared with
  dots-N-30       N kit Spinners (stepped at 60 fps) under App::ambient_fps(30)
  dots-N-60       the same without ambient_fps: the spinner's own 60 steps a second
  rotate-N-120    N display-rate rotations, no ambient_fps: every display frame (120 Hz on ProMotion)
  rotate-N-30     the same under App::ambient_fps(30)
  layer-N-120     N CALayers turned by a CABasicAnimation, Rune drawing nothing after its first frame
  layer-N-30      the same with preferredFrameRateRange 30

Rounds alternate the order of configurations (forward, then reversed). Per run the app measures,
after its warmup, over `--seconds`: main-thread and whole-process CPU (thread_info,
proc_pid_rusage), presents and failed drawable acquisitions (WindowHandle::surface_stats), package
idle and interrupt wakeups, and the kernel's billed energy estimate. The script adds
WindowServer's CPU over the same window (ps), because a Core Animation spinner moves the
compositing cost there rather than removing it. Medians across rounds, then each against idle.

It leaves out GPU time and display power, and a 1/255-alpha window composites as a real one does
but isn't a real app's tree.
"""
import argparse
import json
import pathlib
import re
import statistics
import subprocess
import sys

from perf_binary import perf_binary

METRICS = ['main_cpu_pct', 'total_cpu_pct', 'windowserver_cpu_pct', 'presents_per_s', 'main_us_per_present',
           'idle_wakeups_per_s', 'interrupt_wakeups_per_s', 'billed_energy_mw', 'failed_acquires_per_s']


def configs(counts):
    out = {'idle': ('dots', 0, 30)}
    for n in counts:
        out.update({f'dots-{n}-30': ('dots', n, 30), f'dots-{n}-60': ('dots', n, 0),
                    f'rotate-{n}-120': ('rotate', n, 0), f'rotate-{n}-30': ('rotate', n, 30),
                    f'layer-{n}-120': ('layer', n, 0), f'layer-{n}-30': ('layer', n, 30)})
    return out


def cpu_seconds(pid):
    text = subprocess.run(['ps', '-o', 'time=', '-p', str(pid)], capture_output=True, text=True, check=True).stdout.strip()
    days, _, clock = text.rpartition('-')
    total = 0.0
    for part in clock.split(':'):
        total = total * 60 + float(part)
    return total + (int(days) * 86400 if days else 0)


def windowserver():
    pids = subprocess.run(['pgrep', '-x', 'WindowServer'], capture_output=True, text=True, check=False).stdout.split()
    if not pids:
        sys.exit('no WindowServer process')
    return int(pids[0])


def run(binary, kind, n, fps, a, ws):
    cmd = [binary, '--kind', kind, '--spinners', str(n), '--fps', str(fps), '--warmup', str(a.warmup), '--seconds', str(a.seconds)]
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    start = None
    if proc.stderr is None:
        sys.exit('no stderr pipe')
    for line in proc.stderr:
        if 'spinner-cost: measuring' in line:
            start = cpu_seconds(ws)
            break
    out, rest = proc.communicate(timeout=a.warmup + a.seconds + 30)
    end = cpu_seconds(ws)
    if proc.returncode != 0 or start is None:
        sys.exit(f'{" ".join(cmd)} failed:\n{rest}{out}')
    match = re.search(r'^spinner-cost (\{.*\})$', out, re.MULTILINE)
    if not match:
        sys.exit(f'no result from {" ".join(cmd)}:\n{out}{rest}')
    result = json.loads(match.group(1))
    result['windowserver_cpu_pct'] = (end - start) / result['seconds'] * 100
    return result


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('--binary', default='target/perf/spinner-cost')
    p.add_argument('--out', required=True, type=pathlib.Path)
    p.add_argument('--rounds', type=int, default=5)
    p.add_argument('--seconds', type=float, default=20.0)
    p.add_argument('--warmup', type=float, default=3.0)
    p.add_argument('--counts', default='1,10')
    p.add_argument('--only', default='', help='comma-separated configuration names')
    a = p.parse_args()
    binary = str(perf_binary(a.binary))
    table = configs([int(n) for n in a.counts.split(',')])
    if a.only:
        table = {k: v for k, v in table.items() if k in a.only.split(',') or k == 'idle'}
    ws = windowserver()
    names = list(table)
    runs = {name: [] for name in names}
    a.out.parent.mkdir(parents=True, exist_ok=True)
    with a.out.open('w') as log:
        for r in range(a.rounds):
            for name in names[::(-1 if r % 2 else 1)]:
                result = run(binary, *table[name], a, ws)
                result['config'], result['round'] = name, r
                log.write(json.dumps(result) + '\n')
                log.flush()
                runs[name].append(result)
                print(f'round {r} {name}: main {result["main_cpu_pct"]:.2f}% total {result["total_cpu_pct"]:.2f}% '
                      f'WindowServer {result["windowserver_cpu_pct"]:.2f}% presents {result["presents_per_s"]:.1f}/s', file=sys.stderr)
    def median(rs, m):
        values = [x[m] for x in rs if x[m] is not None]
        return statistics.median(values) if values else None

    med = {name: {m: median(rs, m) for m in METRICS} for name, rs in runs.items()}
    idle = med['idle']
    summary = {}
    for name in names:
        row = dict(med[name])
        if name != 'idle':
            for m in ('main_cpu_pct', 'total_cpu_pct', 'windowserver_cpu_pct', 'idle_wakeups_per_s', 'billed_energy_mw'):
                mine, floor = row[m], idle[m]
                row[f'{m}_over_idle'] = None if mine is None or floor is None else mine - floor
        row['spread_main_cpu_pct'] = [min(x['main_cpu_pct'] for x in runs[name]), max(x['main_cpu_pct'] for x in runs[name])]
        summary[name] = row
    warnings = [f'{name}: {row["failed_acquires_per_s"]:.1f} failed acquires/s (window occluded or starved)'
                for name, row in summary.items() if row['failed_acquires_per_s']]
    warnings += [f'{name}: no presents, so the window is not drawing' for name, row in summary.items()
                 if name.startswith(('dots', 'rotate')) and not row['presents_per_s']]
    print(json.dumps({'rounds': a.rounds, 'seconds': a.seconds, 'medians': summary, 'warnings': warnings}, indent=2))


if __name__ == '__main__':
    main()
