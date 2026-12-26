#!/usr/bin/env python3
"""Repeat matched two-clone RTC pause diagnostics for host, rt, and vm clocks."""
from __future__ import annotations

import argparse
import hashlib
import json
import shutil
import subprocess
import time
from pathlib import Path
from typing import Any

ROOT=Path(__file__).resolve().parents[2]
BINARY=ROOT/'target/debug/densevm'
MODES=('host','rt','vm')

def write_json(path: Path, data: Any) -> None:
    path.write_text(json.dumps(data,indent=2,sort_keys=True)+'\n')

def extract(result: dict[str,Any], mode: str, trial: int) -> dict[str,Any]:
    diag=result['rtc_pause_diagnostic']
    return {
      'clock_mode':mode,'trial':trial,
      'paused_clone':diag['paused_clone_classification']['result'],
      'paused_reason':diag['paused_clone_classification']['reason'],
      'control_clone':diag['control_clone_classification']['result'],
      'control_ping_during_pause':diag['control_sample_while_a_paused']['ping_response'],
      'qmp_timestamps_ms':diag['qmp_timestamps_ms_from_diagnostic_start'],
      'pause_duration_ms':diag['qmp_timestamps_ms_from_diagnostic_start']['resume_confirmation']-diag['qmp_timestamps_ms_from_diagnostic_start']['pause_confirmation'],
      'a_deadline_epoch_seconds':diag['a_before_pause']['parsed']['alarm_deadline_epoch_seconds'],
      'a_samples':len(diag['paused_clone_samples_after_resume']),
      'b_samples':len(diag['control_clone_samples']),
      'ram_isolation':result.get('ram_isolation'),
      'disk_isolation':result.get('disk_isolation'),
      'template_ram_unchanged':result.get('template_ram_unchanged'),
    }

def main() -> int:
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--out',type=Path,required=True)
    ap.add_argument('--trials-per-mode',type=int,default=3)
    ap.add_argument('--scratch-root',type=Path,default=Path('/tmp'),help='existing filesystem directory for temporary VM artifacts')
    args=ap.parse_args(); out=args.out.resolve()
    if out.exists(): ap.error(f'output path already exists: {out}')
    if not 1<=args.trials_per_mode<=5: ap.error('--trials-per-mode must be 1..5')
    if not BINARY.is_file(): ap.error(f'build DenseVM first: {BINARY}')
    scratch_root=args.scratch_root.resolve()
    if not scratch_root.is_dir(): ap.error(f'scratch root must be an existing directory: {scratch_root}')
    available=next(int(line.split()[1]) for line in Path('/proc/meminfo').read_text().splitlines() if line.startswith('MemAvailable:'))
    if available<2_097_152: ap.error(f'MemAvailable {available} KiB is below the 2 GiB safety guard')
    out.mkdir(parents=True)
    rows=[]; completed=0
    for mode in MODES:
      for trial in range(1,args.trials_per_mode+1):
        label=f'{mode}-{trial:02d}'; dest=out/label; dest.mkdir()
        tmp=scratch_root/f'densevm-rtc-repeat-{int(time.time())}-{mode}-{trial:02d}'
        if tmp.exists(): ap.error(f'refusing to reuse existing scratch path: {tmp}')
        command=[str(BINARY),'probe','--rtc-pause-diagnostic','--rtc-clock',mode,'--skip-guest-oom','--out',str(tmp)]
        print(f'\n=== {label} ===',flush=True)
        run=subprocess.run(command,cwd=ROOT,check=False)
        row={'trial_id':label,'exit_code':run.returncode,'status':'failed'}
        result_path=tmp/'result.json'
        if run.returncode==0 and result_path.is_file():
          result=json.loads(result_path.read_text())
          row=extract(result,mode,trial); row.update({'trial_id':label,'exit_code':0,'status':'complete'})
          (dest/'result.json').write_bytes(result_path.read_bytes())
          completed+=1
        else:
          row.update({'scratch_path':str(tmp),'result_json_available':result_path.is_file()})
          if result_path.is_file(): (dest/'result.json').write_bytes(result_path.read_bytes())
        write_json(dest/'summary.json',row); rows.append(row)
        # Keep raw result only on success; retain failed scratch artifacts for diagnosis.
        if run.returncode==0 and result_path.is_file(): shutil.rmtree(tmp)
        write_json(out/'summary.json',{'schema_version':1,'status':'running','trials_completed':completed,'trials_requested':len(MODES)*args.trials_per_mode,'trials':rows})
        if run.returncode!=0: break
      if rows and rows[-1]['status']!='complete': break
    final={'schema_version':1,'status':'complete' if completed==len(MODES)*args.trials_per_mode else 'incomplete','trials_per_mode':args.trials_per_mode,'trials_completed':completed,'clock_modes':list(MODES),'trials':rows}
    write_json(out/'summary.json',final)
    (out/'README.md').write_text(
      '# Repeated RTC pause diagnostics\n\n'
      +f"Status: **{final['status']}**; {completed}/{len(MODES)*args.trials_per_mode} completed.\n\n"
      +'Each trial uses two one-vCPU clones, pauses clone A with QMP for about '
      +'seven seconds, then observes for twelve seconds after resume while clone B '
      +'runs as a control. Alarm-specific guest events/flags determine delivery; '
      +'generic RTC IRQ counts alone are not treated as proof. `summary.json` '
      +'contains compact observations and each mode/trial directory contains its '
      +'raw `result.json`. Failed runs retain their scratch directory and copy any '
      +'available result JSON. Successful runs remove temporary VM artifacts after '
      +'saving the raw result.\n\n'
      +'Reproduce on a host with working QEMU/KVM and a quota-free scratch filesystem:\n\n'
      +'```sh\n'
      +'python3 experiments/rtc/repeat.py \\\n'
      +'  --out /path/to/rtc-results \\\n'
      +'  --trials-per-mode 3 \\\n'
      +'  --scratch-root /path/to/existing-scratch-directory\n'
      +'```\n\n'
      +'These results apply only to the tested host, QEMU, and synthetic guest. '
      +'A passed run means the diagnostic completed, including expected missed '
      +'alarm outcomes under some clock modes; inspect `paused_clone` in the summary.\n'
    )
    files=sorted(p for p in out.rglob('*') if p.is_file() and p.name!='SHA256SUMS')
    (out/'SHA256SUMS').write_text(''.join(f'{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.relative_to(out)}\n' for p in files))
    print(f'\nSaved RTC evidence to {out}',flush=True)
    return 0 if final['status']=='complete' else 1
if __name__=='__main__': raise SystemExit(main())
