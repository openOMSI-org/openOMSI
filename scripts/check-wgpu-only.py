#!/usr/bin/env python3
"""Reject accidentally restored renderer integration in every future PR."""
from pathlib import Path
import re
import subprocess
import tomllib

root = Path(__file__).resolve().parents[1]
errors = []
for manifest in [*root.glob('crates/*/Cargo.toml'), root / 'Cargo.toml', root / 'launcher/src-tauri/Cargo.toml']:
    text = manifest.read_text()
    if re.search(r'(?i)openOMSI-org/mX|\bnaga-mx\b|(?m:^\s*mx(?:-upscale)?\s*=)|omsi-[\w-]+-mx', text):
        errors.append(str(manifest.relative_to(root)))
for lock in [root / 'Cargo.lock', root / 'launcher/src-tauri/Cargo.lock']:
    for package in tomllib.loads(lock.read_text()).get('package', []):
        name = package['name']
        if name == 'mx' or name.startswith('mx-') or (name.startswith('omsi-') and name.endswith('-mx')) or 'openOMSI-org/mX' in package.get('source', ''):
            errors.append(f'{lock.relative_to(root)}: {name}')
paths = subprocess.check_output(['git', 'ls-files', '-z'], cwd=root).decode().split('\0')
for name in paths:
    path = root / name
    if not path.is_file():
        continue
    if re.match(r'crates/omsi-[^/]+-mx/', name) or name.startswith('tools/mx_port/'):
        errors.append(name)
    if name.startswith(('crates/', 'launcher/ui/', 'apple/Shared/', '.github/workflows/')) and path.suffix in {'.rs', '.toml', '.js', '.swift', '.yml'}:
        if re.search(r'openomsi_game_mx|mx_upscale::|omsi[\w-]*[-_]mx::|OMSI_MX\b|OMSI_MX_SOFTWARE\b', path.read_text()):
            errors.append(name + ': runtime integration')
        if name.startswith('crates/omsi-app/src/') and 'renderer_migration_tests' not in name and 'mx_graphics' in path.read_text():
            errors.append(name + ': retired renderer setting')
for name in ['launcher/ui/js/pages/settings-schema.js', 'launcher/ui/js/pages/settings-layout.js', 'apple/Shared/Pages/SettingsPage.swift']:
    if 'mx_graphics' in (root / name).read_text():
        errors.append(name + ': retired setting exposed')
if errors:
    raise SystemExit('Removed renderer integration returned:\n' + '\n'.join(errors))
print('wgpu-only manifests, locks, sources and launcher: OK')
