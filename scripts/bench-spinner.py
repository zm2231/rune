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
  paint-N-30      dots-N-30 under linear blending (App::srgb_blend(false)), which keeps every
                  spinner in Rune's paint on macOS: its stepped loop, not Core Animation, moves them
  paint-N-60      the same without ambient_fps
  rotate-N-120    N display-rate rotations, no ambient_fps: every display frame (120 Hz on ProMotion)
  rotate-N-30     the same under App::ambient_fps(30)
  layer-N-120     N CALayers turned by a CABasicAnimation, Rune drawing nothing after its first frame
  layer-N-30      the same with preferredFrameRateRange 30

Rounds alternate the order of configurations (forward, then reversed). Per run the app measures,
after its warmup, over `--seconds`: main-thread and whole-process CPU (thread_info,
proc_pid_rusage), presents and failed drawable acquisitions (WindowHandle::surface_stats), package
idle and interrupt wakeups, and the kernel's billed energy estimate. It counts event-loop turns
by what began each (SurfaceCounts): a deadline, input, the window's redraw request, another window
event, a display tick, another Rune wake, raw device motion, or nothing that reached Rune (empty:
the OS woke the run loop for a source it handles itself), and how late, on average, a deadline the
loop slept for turned it (timed_late_ms: the OS's timer slack, or other work holding the loop). `--sample DIR` then runs each
configuration once more, unmeasured, and saves a five-second sample of the process, whose main
thread's stacks name the run-loop source behind empty turns. The script adds
WindowServer's CPU over the same window (ps), because a Core Animation spinner moves the
compositing cost there rather than removing it. Medians across rounds, then each against idle.

`--compare BASELINE` runs every configuration on a second build as well (a saved
`--profile perf` binary that keeps the target/perf/ layout), the two back to back in an order that
flips each round, and adds `name@base` medians and the median of each round's paired difference
(this build minus the baseline), over all rounds and over quiet pairs alone, where neither run saw
input or raw mouse motion: desktop activity wakes even an idle window's loop, so it is the main
noise on a machine in use:

  git worktree add .worktrees/spinner-base <baseline rev>
  (cd .worktrees/spinner-base && cargo build --profile perf -p spinner-cost)
  cargo build --profile perf -p spinner-cost
  python3 scripts/bench-spinner.py --out target/spinner-cost.jsonl --only dots-1-30,dots-10-30 \
    --compare .worktrees/spinner-base/target/perf/spinner-cost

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

CAUSES = ['deadline', 'input', 'redraw', 'window', 'tick', 'wake', 'device', 'empty']
METRICS = ['main_cpu_pct', 'total_cpu_pct', 'windowserver_cpu_pct', 'presents_per_s', 'main_us_per_present',
           'loop_turns_per_s', 'timed_late_ms', *[f'turns_{c}_per_s' for c in CAUSES],
           'idle_wakeups_per_s', 'interrupt_wakeups_per_s', 'billed_energy_mw', 'failed_acquires_per_s']


def configs(counts):
    out = {'idle': ('dots', 0, 30, 'srgb')}
    for n in counts:
        out.update({f'dots-{n}-30': ('dots', n, 30, 'srgb'), f'dots-{n}-60': ('dots', n, 0, 'srgb'),
                    f'paint-{n}-30': ('dots', n, 30, 'linear'), f'paint-{n}-60': ('dots', n, 0, 'linear'),
                    f'rotate-{n}-120': ('rotate', n, 0, 'srgb'), f'rotate-{n}-30': ('rotate', n, 30, 'srgb'),
                    f'layer-{n}-120': ('layer', n, 0, 'srgb'), f'layer-{n}-30': ('layer', n, 30, 'srgb')})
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


def run(binary, kind, n, fps, blend, a, ws, sample=None):
    cmd = [binary, '--kind', kind, '--spinners', str(n), '--fps', str(fps), '--blend', blend,
           '--warmup', str(a.warmup), '--seconds', str(a.seconds)]
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    start = None
    if proc.stderr is None:
        sys.exit('no stderr pipe')
    for line in proc.stderr:
        if 'spinner-cost: measuring' in line:
            start = cpu_seconds(ws)
            break
    sampled = None
    if sample is not None and start is not None:
        sampled = subprocess.run(['sample', str(proc.pid), str(int(min(5, a.seconds))), '-mayDie', '-file', str(sample)],
                                 capture_output=True, text=True, check=False)
    out, rest = proc.communicate(timeout=a.warmup + a.seconds + 30)
    end = cpu_seconds(ws)
    if proc.returncode != 0 or start is None:
        sys.exit(f'{" ".join(cmd)} failed:\n{rest}{out}')
    match = re.search(r'^spinner-cost (\{.*\})$', out, re.MULTILINE)
    if not match:
        sys.exit(f'no result from {" ".join(cmd)}:\n{out}{rest}')
    result = json.loads(match.group(1))
    result['windowserver_cpu_pct'] = (end - start) / result['seconds'] * 100
    causes = result.pop('turns_by_cause_per_s', {})
    for cause in CAUSES:
        result[f'turns_{cause}_per_s'] = causes.get(cause)
    if sample is not None and sampled is not None and (sampled.returncode != 0 or not sample.is_file()):
        print(f'no sample of {" ".join(cmd)}: sample exited {sampled.returncode}: {sampled.stderr.strip()}', file=sys.stderr)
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
    p.add_argument('--compare', help='a baseline perf binary to pair every run with')
    p.add_argument('--sample', type=pathlib.Path,
                   help='after the rounds, one unmeasured run per configuration and build with a main-thread sample saved here')
    a = p.parse_args()
    builds = [('', str(perf_binary(a.binary)))]
    if a.compare:
        builds.append(('@base', str(perf_binary(a.compare))))
    table = configs([int(n) for n in a.counts.split(',')])
    if a.only:
        table = {k: v for k, v in table.items() if k in a.only.split(',') or k == 'idle'}
    ws = windowserver()
    names = list(table)
    labels = [name + suffix for name in names for suffix, _ in builds]
    runs = {label: [] for label in labels}
    a.out.parent.mkdir(parents=True, exist_ok=True)
    order = [(name, suffix, binary) for name in names for suffix, binary in builds]
    with a.out.open('w') as log:
        for r in range(a.rounds):
            for name, suffix, binary in order[::(-1 if r % 2 else 1)]:
                result = run(binary, *table[name], a, ws)
                result['config'], result['build'], result['round'] = name, suffix.lstrip('@') or 'this', r
                log.write(json.dumps(result) + '\n')
                log.flush()
                runs[name + suffix].append(result)
                causes = ' '.join(f'{c} {result[f"turns_{c}_per_s"]:.0f}' for c in CAUSES if (result[f'turns_{c}_per_s'] or 0) >= 0.5)
                late = result.get('timed_late_ms')
                late = '' if late is None else f' timers {late:.1f} ms late'
                print(f'round {r} {name}{suffix}: main {result["main_cpu_pct"]:.2f}% total {result["total_cpu_pct"]:.2f}% '
                      f'WindowServer {result["windowserver_cpu_pct"]:.2f}% presents {result["presents_per_s"]:.1f}/s '
                      f'turns {result.get("loop_turns_per_s") or 0:.0f}/s ({causes}){late}', file=sys.stderr)
    if a.sample:
        a.sample.mkdir(parents=True, exist_ok=True)
        for name, suffix, binary in order:
            path = a.sample / f'{name}{suffix.replace("@", "-")}.txt'
            path.unlink(missing_ok=True)
            run(binary, *table[name], a, ws, sample=path)
            if path.is_file():
                print(f'sampled {name}{suffix}: {path}', file=sys.stderr)
    def median(values):
        values = [v for v in values if v is not None]
        return statistics.median(values) if values else None

    def diff(x, y):
        return None if x is None or y is None else x - y

    med = {label: {m: median(x[m] for x in rs) for m in METRICS} for label, rs in runs.items()}
    summary = {}
    for label in labels:
        idle = med['idle' + label.partition('@')[1] + label.partition('@')[2]]
        row = dict(med[label])
        if not label.startswith('idle'):
            for m in ('main_cpu_pct', 'total_cpu_pct', 'windowserver_cpu_pct', 'idle_wakeups_per_s', 'billed_energy_mw'):
                mine, floor = row[m], idle[m]
                row[f'{m}_over_idle'] = None if mine is None or floor is None else mine - floor
        row['spread_main_cpu_pct'] = [min(x['main_cpu_pct'] for x in runs[label]), max(x['main_cpu_pct'] for x in runs[label])]
        summary[label] = row
    def quiet(r):
        moved = [r.get(f'turns_{c}_per_s') for c in ('input', 'device')]
        return None not in moved and sum(moved) < 1

    paired, paired_quiet = {}, {}
    if a.compare:
        for name in names:
            pairs = list(zip(runs[name], runs[name + '@base']))
            paired[name] = {m: median(diff(x[m], y[m]) for x, y in pairs) for m in METRICS}
            still = [(x, y) for x, y in pairs if quiet(x) and quiet(y)]
            paired_quiet[name] = {'pairs': len(still), **{m: median(diff(x[m], y[m]) for x, y in still) for m in METRICS}}
    warnings = [f'{name}: {row["failed_acquires_per_s"]:.1f} failed acquires/s (window occluded or starved)'
                for name, row in summary.items() if row['failed_acquires_per_s']]
    warnings += [f'{name}: no presents, so the window is not drawing' for name, row in summary.items()
                 if (name.startswith(('rotate', 'paint')) or (name.startswith('dots') and name.endswith('@base')))
                 and not row['presents_per_s']]
    out = {'rounds': a.rounds, 'seconds': a.seconds, 'medians': summary, 'warnings': warnings}
    if a.compare:
        out['paired_this_minus_base'] = paired
        out['paired_quiet_this_minus_base'] = paired_quiet
    print(json.dumps(out, indent=2))


if __name__ == '__main__':
    main()
