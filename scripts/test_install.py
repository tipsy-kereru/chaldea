#!/usr/bin/env python3
"""Installer boundary and regression coverage using temporary projects, never the real home."""
from pathlib import Path
import json
import os
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest
from urllib.parse import unquote, urlsplit

import verify
from verify import links

ROOT = Path(__file__).resolve().parents[1]
CATALOG = json.loads((ROOT / 'skills/catalog.json').read_text(encoding='utf-8'))
NAMES = CATALOG['skills']
START = b'<!-- chaldea:start -->'
END = b'<!-- chaldea:end -->'
OWNER = b'<!-- chaldea:managed-skill:v1 -->'
OLD_START = b'<!-- caldea-workflow:start -->'
OLD_END = b'<!-- caldea-workflow:end -->'
OLD_OWNER = b'<!-- caldea-workflow:managed-skill:v1 -->'


def legacy_skill(name, version='0.4.0', owner=OLD_OWNER):
    return (f'---\nname: {name}\ndescription: "Previous managed skill"\n'
            f'metadata: {{"version": "{version}"}}\n---\n').encode() + owner + b'\n\nprior bytes\n'


class InstallContract(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(dir=os.path.realpath(tempfile.gettempdir()))
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.project = self.root / '한글 project'
        self.project.mkdir()
        self.skills = self.root / 'agent skills'
        self.agents = self.project / 'AGENTS.md'
        self.skill = self.skills / 'chal-run/SKILL.md'
        self.respond = self.skills / 'chal-respond/SKILL.md'
        self.license = self.respond.parent / 'LICENSE'
        self.update = self.skills / 'chal-update/SKILL.md'

    def run_install(self, *extra, code=0, target='agents', project=None, skills=None, package=ROOT):
        process = subprocess.run(
            ['bash', str(package / 'install.sh'), '--project', str(project or self.project),
             '--target', target, '--skills-dir', str(skills or self.skills), *extra],
            capture_output=True, text=True, cwd=self.root,
        )
        self.assertEqual(process.returncode, code, process.stdout + process.stderr)
        return process

    def package_copy(self, name):
        package = self.root / name
        package.mkdir()
        shutil.copy2(ROOT / 'install.sh', package / 'install.sh')
        shutil.copy2(ROOT / 'VERSION', package / 'VERSION')
        shutil.copytree(ROOT / 'skills', package / 'skills')
        return package

    def snapshot(self):
        return {str(p.relative_to(self.root)): (p.read_bytes(), p.stat().st_mtime_ns)
                for p in self.root.rglob('*') if p.is_file()}

    def assert_preflight_refused(self, package=ROOT):
        before = self.snapshot()
        for extra in ((), ('--check',)):
            self.run_install(*extra, code=2, package=package)
            self.assertEqual(before, self.snapshot())

    def seed_legacy(self):
        previous = {}
        for name in CATALOG['legacy']:
            path = self.skills / name / 'SKILL.md'
            path.parent.mkdir(parents=True, exist_ok=True)
            content = legacy_skill(name)
            path.write_bytes(content.replace(b'\n', b'\r\n') if name == 'milestone-loop' else content)
            previous[path] = path.read_bytes()
            sibling = path.parent / 'user-notes.txt'
            sibling.write_bytes(b'keep sibling')
            (path.parent / 'SKILL.md.bak-existing').write_bytes(b'keep old backup')
        for name in ('i-have-adhd', 'caldea-respond'):
            license_path = self.skills / name / 'LICENSE'
            license_path.write_bytes(b'previous license\r\nexact bytes\x00\n')
            previous[license_path] = license_path.read_bytes()
        return previous

    def test_fresh_install_inventory_portable_links_and_readonly_check(self):
        self.run_install('--check', code=1)
        self.assertFalse(self.skills.exists())
        self.assertFalse(self.agents.exists())
        self.run_install()
        self.assertEqual({p.parent.name for p in self.skills.glob('*/SKILL.md')},
                         {'chal-' + name for name in NAMES})
        for name in NAMES:
            installed = self.skills / ('chal-' + name) / 'SKILL.md'
            self.assertIn('\nname: chal-' + name + '\n', installed.read_text(encoding='utf-8'))
            # Every declared sibling destination must resolve in the standalone installation.
            for target in links(installed.read_text(encoding='utf-8')):
                parsed = urlsplit(target)
                if not parsed.scheme and not parsed.netloc and parsed.path:
                    self.assertTrue((installed.parent / unquote(parsed.path)).is_file(), target)
        self.assertEqual(self.license.read_bytes(), (ROOT / 'skills/respond/LICENSE').read_bytes())
        before = self.snapshot()
        self.run_install('--check')
        self.assertEqual(before, self.snapshot())

    def test_existing_utf8_without_newline_preserved_and_backed_up(self):
        original = '# 기존 규칙\n질문은 Spokenly로. $() `literal`'.encode()
        self.agents.write_bytes(original)
        self.agents.chmod(0o640)
        self.run_install()
        self.assertTrue(self.agents.read_bytes().startswith(original + b'\n\n'))
        backups = list(self.project.glob('AGENTS.md.bak-*'))
        self.assertEqual([p.read_bytes() for p in backups], [original])
        self.assertEqual(stat.S_IMODE(self.agents.stat().st_mode), 0o640)

    def test_repeated_install_does_not_touch_mtime_or_create_backup(self):
        self.agents.write_text('사용자 규칙\n', encoding='utf-8')
        self.run_install()
        before = self.snapshot()
        self.run_install()
        self.run_install('--check')
        self.assertEqual(before, self.snapshot())
        self.assertEqual(self.agents.read_bytes().count(START), 1)

    def test_replace_block_preserves_prefix_suffix_and_other_markers(self):
        prefix = b'# user\r\n<!-- ai-memory:start -->\r\nkeep\r\n<!-- ai-memory:end -->\r\n'
        suffix = '\r\n## 뒤쪽 규칙\r\n보존'.encode()
        self.agents.write_bytes(prefix + START + b'\r\nold\r\n' + END + b'\r\n' + suffix)
        self.run_install()
        self.assertTrue(self.agents.read_bytes().startswith(prefix))
        self.assertTrue(self.agents.read_bytes().endswith(suffix))
        self.run_install('--check')

    def test_unversioned_and_old_agents_gain_current_declared_version(self):
        expected = b'Chaldea version: ' + (ROOT / 'VERSION').read_text().strip().encode()
        for declaration in (b'', '패키지 버전: 0.3.0\n'.encode(),
                            '패키지 버전: 0.3.0. Caldea 설치 갱신 요청이면 caldea-update를 읽는다.\n'.encode(),
                            '패키지 소스 버전: 0.4.0\n'.encode(),
                            'Caldea 버전: 0.4.0\n'.encode(), b'Caldea version: 0.4.0\n'):
            with self.subTest(declaration=declaration):
                prefix, suffix = b'user prefix\r\n', b'\r\nuser suffix'
                original = prefix + OLD_START + b'\n' + declaration + OLD_END + b'\n' + suffix
                self.agents.write_bytes(original)
                before = self.snapshot()
                self.run_install('--check', code=1)
                self.assertEqual(before, self.snapshot())
                self.run_install()
                self.run_install('--check')
                result = self.agents.read_bytes()
                block = result.split(START, 1)[1].split(END, 1)[0]
                self.assertEqual([line for line in block.splitlines()
                                  if line.startswith(b'Chaldea version:')], [expected])
                self.assertTrue(result.startswith(prefix))
                self.assertTrue(result.endswith(suffix))
                self.assertIn(original, [path.read_bytes()
                                        for path in self.project.glob('AGENTS.md.bak-*')])

    def test_upgrade_declares_selected_package_not_previous_version(self):
        self.run_install()
        previous_agents = self.agents.read_bytes()
        package = self.package_copy('next-version')
        current = (ROOT / 'VERSION').read_text().strip()
        selected = '0.12.0'
        (package / 'VERSION').write_text(selected + '\n', encoding='utf-8')
        for name in NAMES:
            source = package / 'skills' / name / 'SKILL.md'
            source.write_bytes(source.read_bytes().replace(
                ('metadata: {"version": "' + current + '"}').encode(),
                ('metadata: {"version": "' + selected + '"}').encode(), 1))
        self.run_install('--check', code=1, package=package)
        self.assertEqual(self.agents.read_bytes(), previous_agents)
        self.run_install(package=package)
        self.run_install('--check', package=package)
        block = self.agents.read_bytes().split(START, 1)[1].split(END, 1)[0]
        self.assertEqual([line for line in block.splitlines()
                          if line.startswith(b'Chaldea version:')],
                         [('Chaldea version: ' + selected).encode()])
        self.assertIn(previous_agents, [path.read_bytes()
                                       for path in self.project.glob('AGENTS.md.bak-*')])
        before = self.snapshot()
        self.run_install(package=package)
        self.assertEqual(before, self.snapshot())

    def install_with_path(self, *extra, elan=False):
        """Run the installer with PATH stripped of any elan, optionally adding a stub elan."""
        dirs = [d for d in os.environ.get('PATH', '').split(os.pathsep)
                if d and not (Path(d) / 'elan').exists()]
        if elan:
            stub = self.root / 'stub-bin'
            stub.mkdir(exist_ok=True)
            (stub / 'elan').write_bytes(b'#!/bin/sh\nexit 0\n')
            (stub / 'elan').chmod(0o755)
            dirs.insert(0, str(stub))
        if not all(shutil.which(tool, path=os.pathsep.join(dirs)) for tool in ('bash', 'python3')):
            self.skipTest('elan shares a PATH directory with bash or python3')
        process = subprocess.run(
            ['bash', str(ROOT / 'install.sh'), '--project', str(self.project),
             '--target', 'agents', '--skills-dir', str(self.skills), *extra],
            capture_output=True, text=True, cwd=self.root,
            env={**os.environ, 'PATH': os.pathsep.join(dirs)},
        )
        return process

    def test_missing_elan_prints_lean_notice_without_installing(self):
        version = (ROOT / 'VERSION').read_text().strip()
        notice = ('NOTICE: Lean toolchain manager elan not found on PATH; agents install it per '
                  f'https://github.com/tipsy-kereru/chaldea/blob/v{version}/docs/install.md#6-lean-toolchain')
        for extra, code in (((), 0), (('--check',), 0)):
            with self.subTest(extra=extra):
                process = self.install_with_path(*extra)
                self.assertEqual(process.returncode, code, process.stdout + process.stderr)
                self.assertEqual(process.stdout.splitlines()[-1], notice)
        self.assertFalse(any(self.root.rglob('elan*')))
        present = self.install_with_path('--check', elan=True)
        self.assertEqual(present.returncode, 0, present.stdout + present.stderr)
        self.assertNotIn('NOTICE', present.stdout)
        self.assertNotIn('NOTICE', self.install_with_path('--project-state-only').stdout)

    def test_install_preserves_harness_policy_block(self):
        block = ('<!-- chaldea-harness:start -->\n## Chaldea harness policy\n'
                 '- coordinator: claude · inherit-parent · default\n'
                 '<!-- chaldea-harness:end -->\n').encode('utf-8')
        self.agents.write_bytes(b'user rules\n' + block)
        self.run_install()
        self.run_install('--check')
        result = self.agents.read_bytes()
        self.assertEqual(result.count(block), 1)
        self.assertTrue(result.startswith(b'user rules\n' + block))
        managed = result.split(START, 1)[1].split(END, 1)[0]
        self.assertNotIn(b'chaldea-harness:start', managed)
        self.assertIn(b'chal:harness', managed)
        self.assertTrue((self.skills / 'chal-harness/SKILL.md').is_file())

    def test_install_includes_optimize_without_legacy_input(self):
        # optimize never shipped as caldea-optimize, so a managed-looking copy stays untouched.
        path = self.skills / 'caldea-optimize' / 'SKILL.md'
        path.parent.mkdir(parents=True)
        path.write_bytes(legacy_skill('caldea-optimize'))
        before = path.read_bytes()
        self.run_install()
        self.run_install('--check')
        self.assertTrue((self.skills / 'chal-optimize/SKILL.md').is_file())
        self.assertEqual(path.read_bytes(), before)

    def test_full_04_upgrade_retires_only_owned_legacy_files(self):
        previous = self.seed_legacy()
        self.agents.write_bytes(b'user prefix\n' + OLD_START +
                                b'\nCaldea version: 0.4.0\n' + OLD_END + b'\nuser suffix\n')
        before = self.snapshot()
        self.run_install('--check', code=1)
        self.assertEqual(before, self.snapshot())
        self.run_install()
        for path, original in previous.items():
            self.assertFalse(path.exists(), str(path))
            backups = [p for p in path.parent.glob(path.name + '.bak-*')
                       if p.name != 'SKILL.md.bak-existing']
            self.assertEqual([p.read_bytes() for p in backups], [original])
        for name in CATALOG['legacy']:
            self.assertEqual((self.skills / name / 'user-notes.txt').read_bytes(), b'keep sibling')
            self.assertEqual((self.skills / name / 'SKILL.md.bak-existing').read_bytes(), b'keep old backup')
        self.assertTrue(self.agents.read_bytes().startswith(b'user prefix\n'))
        self.assertTrue(self.agents.read_bytes().endswith(b'user suffix\n'))
        before = self.snapshot()
        self.run_install()
        self.run_install('--check')
        self.assertEqual(before, self.snapshot())

    def test_post_legacy_name_directory_is_never_migrated(self):
        # discover never shipped as caldea-discover, so even a managed-looking copy stays untouched.
        path = self.skills / 'caldea-discover' / 'SKILL.md'
        path.parent.mkdir(parents=True)
        path.write_bytes(legacy_skill('caldea-discover'))
        original = path.read_bytes()
        self.run_install()
        self.assertEqual(path.read_bytes(), original)
        self.assertEqual(list(path.parent.glob('SKILL.md.bak-*')), [])
        self.run_install('--check')

    def test_unmanaged_legacy_files_and_license_are_preserved(self):
        previous = {}
        for name in ('milestone-loop', 'i-have-adhd'):
            path = self.skills / name / 'SKILL.md'
            path.parent.mkdir(parents=True)
            # A marker buried in a user document cannot grant installer ownership.
            path.write_bytes(b'user document\n' + OWNER + b'\n')
            previous[path] = path.read_bytes()
        license_path = self.skills / 'i-have-adhd/LICENSE'
        license_path.write_bytes(b'user license')
        previous[license_path] = license_path.read_bytes()
        self.run_install()
        self.run_install('--check')
        for path, content in previous.items():
            self.assertEqual(path.read_bytes(), content)
            self.assertEqual(list(path.parent.glob(path.name + '.bak-*')), [])

    def test_orphan_legacy_license_is_not_adopted(self):
        path = self.skills / 'i-have-adhd/LICENSE'
        path.parent.mkdir(parents=True)
        path.write_bytes(b'unmanaged license only')
        self.run_install()
        self.assertEqual(path.read_bytes(), b'unmanaged license only')
        self.assertEqual(list(path.parent.glob('LICENSE.bak-*')), [])

    def test_drift_check_never_repairs_and_update_backs_up_all_owned_files(self):
        self.run_install()
        changed = {}
        for path in (self.skill, self.respond, self.update, self.license):
            path.write_bytes(path.read_bytes() + b'\nlocal change\n')
            changed[path] = path.read_bytes()
        self.license.chmod(0o640)
        before = self.snapshot()
        self.run_install('--check', code=1)
        self.assertEqual(before, self.snapshot())
        self.run_install()
        self.run_install('--check')
        for path, content in changed.items():
            self.assertEqual([p.read_bytes() for p in path.parent.glob(path.name + '.bak-*')], [content])
        self.assertEqual(stat.S_IMODE(self.license.stat().st_mode), 0o640)

    def test_missing_license_is_detected_and_restored(self):
        self.run_install()
        self.license.unlink()
        before = self.snapshot()
        self.run_install('--check', code=1)
        self.assertEqual(before, self.snapshot())
        self.run_install()
        self.run_install('--check')

    def test_unmanaged_late_destination_refused_before_legacy_removal(self):
        previous = self.seed_legacy()
        self.update.parent.mkdir(parents=True)
        self.update.write_bytes(b'user-owned update\n' + OWNER + b'\n')
        self.assert_preflight_refused()
        self.assertFalse(self.skill.exists())
        self.assertFalse(self.agents.exists())
        for path, content in previous.items():
            self.assertEqual(path.read_bytes(), content)

    def test_marker_injection_cannot_adopt_destination(self):
        self.skill.parent.mkdir(parents=True)
        content = (ROOT / 'skills/run/SKILL.md').read_bytes()
        self.skill.write_bytes(content)  # canonical name is not the portable destination name
        self.assert_preflight_refused()
        self.skill.write_bytes(b'---\nname: chal-run\n---\n' + OWNER + b'\n')
        self.assert_preflight_refused()

    def test_license_only_target_is_not_adopted(self):
        self.license.parent.mkdir(parents=True)
        self.license.write_bytes(b'user license')
        self.assert_preflight_refused()
        self.assertFalse(self.skill.exists())

    def test_late_symlinks_refused_before_any_mutation(self):
        other = self.root / 'other'
        other.write_bytes(b'do not replace')
        for path in (self.update, self.license, self.skills / 'i-have-adhd/LICENSE'):
            with self.subTest(path=path):
                path.parent.mkdir(parents=True, exist_ok=True)
                path.symlink_to(other)
                self.assert_preflight_refused()
                self.assertFalse(self.agents.exists())
                self.assertFalse(self.skill.exists())
                path.unlink()
        self.assertEqual(other.read_bytes(), b'do not replace')

    def test_symlink_agents_skill_parent_and_lock_are_refused(self):
        other = self.root / 'other.md'
        other.write_bytes(b'keep')
        self.agents.symlink_to(other)
        self.assert_preflight_refused()
        self.agents.unlink()
        self.skills.mkdir()
        actual = self.root / 'actual'
        actual.mkdir()
        (self.skills / 'chal-run').symlink_to(actual, target_is_directory=True)
        self.assert_preflight_refused()
        (self.skills / 'chal-run').unlink()
        (self.project / '.caldea-install.lock').symlink_to(actual, target_is_directory=True)
        self.assert_preflight_refused()
        self.assertEqual(list(actual.iterdir()), [])

    def test_malformed_markers_fail_before_any_write(self):
        cases = [START, END, END + b'\n' + START,
                 START + b'\nx\n' + END + b'\n' + START + b'\ny\n' + END,
                 b'inline ' + START + b'\nx\n' + END,
                 OLD_START, OLD_END, OLD_END + b'\n' + OLD_START,
                 OLD_START + b'\na\n' + OLD_END + b'\n' + START + b'\nb\n' + END,
                 START + b'\n' + OLD_END, OLD_START + b'\n' + END,
                 OLD_START + b'\na\n' + OLD_END + b'\n' + OLD_START + b'\nb\n' + OLD_END]
        for data in cases:
            with self.subTest(data=data):
                self.agents.write_bytes(data)
                self.assert_preflight_refused()
                self.assertFalse(self.skills.exists())

    def test_coexisting_targets_select_actual_root_without_changing_other_skills(self):
        self.run_install()
        first_skills = {p.relative_to(self.skills): p.read_bytes()
                        for p in self.skills.rglob('*') if p.is_file()}
        claude_root = self.root / '.claude/skills'
        self.run_install(target='claude', skills=claude_root)
        self.assertEqual({p.parent.name for p in claude_root.glob('*/SKILL.md')},
                         {'chal-' + name for name in NAMES})
        self.assertEqual(first_skills, {p.relative_to(self.skills): p.read_bytes()
                                      for p in self.skills.rglob('*') if p.is_file()})
        self.assertIn(json.dumps(str(claude_root), ensure_ascii=False).encode(), self.agents.read_bytes())
        self.assertEqual(self.agents.read_bytes().count(START), 1)
        self.run_install('--check', target='claude', skills=claude_root)
        self.run_install('--check', code=1)

    def test_invalid_arguments_missing_project_lock_and_nonfile_parent(self):
        self.run_install('--unknown', code=2)
        self.run_install(target='invalid', code=2)
        self.run_install(project=self.root / 'missing', code=2)
        self.assertEqual(self.snapshot(), {})
        (self.project / '.caldea-install.lock').mkdir()
        self.run_install(code=2)
        self.assertFalse(self.skills.exists())
        (self.project / '.caldea-install.lock').rmdir()
        self.agents.mkdir()
        self.assert_preflight_refused()
        self.agents.rmdir()
        self.skills.write_bytes(b'not a directory')
        self.assert_preflight_refused()

    def test_shell_metacharacters_in_paths_remain_literal(self):
        path = self.root / 'project $(touch EXPLOIT) `touch EXPLOIT2`'
        path.mkdir()
        self.run_install(project=path)
        self.assertTrue((path / 'AGENTS.md').is_file())
        self.assertFalse((self.root / 'EXPLOIT').exists())
        self.assertFalse((self.root / 'EXPLOIT2').exists())

    def test_unknown_destination_siblings_are_preserved(self):
        self.run_install()
        sibling = self.skill.parent / 'user-notes.txt'
        sibling.write_bytes(b'keep')
        self.skill.write_bytes(self.skill.read_bytes() + b'\ndrift\n')
        self.run_install()
        self.assertEqual(sibling.read_bytes(), b'keep')

    def test_mixed_package_versions_fail_before_writes(self):
        for updated in ('run', 'respond', 'update', 'init'):
            with self.subTest(updated=updated):
                package = self.package_copy('mixed ' + updated)
                (package / 'VERSION').write_text('999.0.0\n', encoding='utf-8')
                source = package / 'skills' / updated / 'SKILL.md'
                current = (ROOT / 'VERSION').read_text().strip().encode()
                source.write_bytes(source.read_bytes().replace(
                    b'metadata: {"version": "' + current + b'"}',
                    b'metadata: {"version": "999.0.0"}', 1))
                self.assert_preflight_refused(package)
                self.assertFalse(self.skills.exists())

    def test_required_package_files_must_exist_and_not_be_empty(self):
        package = self.package_copy('invalid-source')
        for relative in ('skills/respond/LICENSE', 'skills/update/SKILL.md'):
            source = package / relative
            original = source.read_bytes()
            for content in (None, b'', b' \n'):
                with self.subTest(relative=relative, content=content):
                    if content is None:
                        source.unlink()
                    else:
                        source.write_bytes(content)
                    self.assert_preflight_refused(package)
                    self.assertFalse(self.skills.exists())
            source.write_bytes(original)

    def test_invalid_catalog_names_duplicates_and_shape_fail_before_writes(self):
        package = self.package_copy('invalid-catalog')
        variants = [dict(CATALOG, version='0.4.0'),
                    dict(CATALOG, skills=NAMES[:-1] + [NAMES[0]]),
                    dict(CATALOG, skills=NAMES[:-1] + ['../escape']),
                    dict(CATALOG, skills=NAMES[:-1]),
                    dict(CATALOG, legacy={'milestone-loop': '../escape'}),
                    dict(CATALOG, legacy=dict(CATALOG['legacy'], **{'caldea-discover': 'discover'}))]
        for data in variants:
            with self.subTest(data=data):
                (package / 'skills/catalog.json').write_text(json.dumps(data), encoding='utf-8')
                self.assert_preflight_refused(package)
                self.assertFalse(self.skills.exists())

    def test_source_symlink_refused_before_writes(self):
        package = self.package_copy('symlink-source')
        source = package / 'skills/update/SKILL.md'
        source.unlink()
        source.symlink_to(ROOT / 'skills/update/SKILL.md')
        self.assert_preflight_refused(package)
        self.assertFalse(self.skills.exists())

    def fail_agents_install(self):
        # Inject failure at final replacement, independent of host permissions.
        program = (ROOT / 'install.sh').read_text(encoding='utf-8').split("<<'PY'\n", 1)[1].rsplit('\nPY', 1)[0]
        harness = '''import os, sys
original_replace = os.replace
fail_path = sys.argv[3]
def fail_final(source, destination):
    if str(destination) == fail_path:
        raise OSError('injected AGENTS replacement failure')
    return original_replace(source, destination)
os.replace = fail_final
program, package, agents, project, skills = sys.argv[1:]
sys.argv = ['installer', package, '--project', project, '--skills-dir', skills]
exec(compile(program, 'install.sh heredoc', 'exec'))
'''
        process = subprocess.run([sys.executable, '-c', harness, program, str(ROOT),
                                  str(self.agents), str(self.project), str(self.skills)],
                                 capture_output=True, text=True, cwd=self.root)
        self.assertEqual(process.returncode, 2, process.stdout + process.stderr)
        self.assertIn('injected AGENTS replacement failure', process.stderr)
        return process

    def test_removed_and_replaced_files_rollback_after_late_write_failure(self):
        previous = self.seed_legacy()
        original_agents = b'user AGENTS\r\nexact previous bytes'
        self.agents.write_bytes(original_agents)
        state = self.project / '.caldea'
        state.mkdir()
        (state / 'opaque.bin').write_bytes(b'\x00\xff\r\n.calidea must stay literal')
        original_state = (state / 'opaque.bin').read_bytes()
        self.fail_agents_install()
        for path, content in previous.items():
            self.assertEqual(path.read_bytes(), content)
            backups = [p for p in path.parent.glob(path.name + '.bak-*')
                       if p.name != 'SKILL.md.bak-existing']
            self.assertEqual([p.read_bytes() for p in backups], [content])
        self.assertEqual(self.agents.read_bytes(), original_agents)
        self.assertFalse(self.skill.exists())
        self.assertFalse(self.respond.exists())
        self.assertFalse((self.project / '.caldea-install.lock').exists())
        self.assertFalse((self.project / '.chaldea-install.lock').exists())
        self.assertFalse((self.project / '.chaldea').exists())
        self.assertEqual((state / 'opaque.bin').read_bytes(), original_state)
        self.assertEqual((self.project / '.caldea-backup/opaque.bin').read_bytes(), original_state)

    def test_rollback_continues_after_concurrent_unsafe_path(self):
        previous = self.seed_legacy()
        unsafe = self.skills / 'milestone-loop/SKILL.md'
        untouched = self.root / 'user-owned'
        untouched.write_bytes(b'preserve concurrent target')
        program = (ROOT / 'install.sh').read_text(encoding='utf-8').split("<<'PY'\n", 1)[1].rsplit('\nPY', 1)[0]
        harness = '''import os, sys
from pathlib import Path
program, package, project, skills, unsafe, untouched = sys.argv[1:]
original_replace = os.replace
def fail_final(source, destination):
    if str(destination) == str(Path(project) / 'AGENTS.md'):
        Path(unsafe).symlink_to(untouched)
        raise OSError('original final write failure')
    return original_replace(source, destination)
os.replace = fail_final
sys.argv = ['installer', package, '--project', project, '--skills-dir', skills]
exec(compile(program, 'install.sh heredoc', 'exec'))
'''
        process = subprocess.run([sys.executable, '-c', harness, program, str(ROOT),
                                  str(self.project), str(self.skills), str(unsafe), str(untouched)],
                                 capture_output=True, text=True, cwd=self.root)
        self.assertEqual(process.returncode, 2, process.stdout + process.stderr)
        self.assertIn('original final write failure', process.stderr)
        self.assertIn(str(unsafe), process.stderr)
        self.assertTrue(unsafe.is_symlink())
        self.assertEqual(untouched.read_bytes(), b'preserve concurrent target')
        for path, content in previous.items():
            if path != unsafe:
                self.assertEqual(path.read_bytes(), content)
        self.assertFalse(self.skill.exists())
        self.assertFalse(self.respond.exists())
        self.assertFalse(self.agents.exists())
        self.assertFalse((self.project / '.caldea-install.lock').exists())
        self.assertFalse((self.skills / '.caldea-install.lock').exists())

    def test_shared_root_lock_prevents_accepting_uncommitted_install(self):
        other_project = self.root / 'other-project'
        other_project.mkdir()
        receipt = self.root / 'other-install.json'
        program = (ROOT / 'install.sh').read_text(encoding='utf-8').split("<<'PY'\n", 1)[1].rsplit('\nPY', 1)[0]
        harness = '''import json, os, subprocess, sys
from pathlib import Path
program, package, project, skills, other_project, receipt = sys.argv[1:]
original_replace = os.replace
def fail_final(source, destination):
    if str(destination) == str(Path(project) / 'AGENTS.md'):
        other = subprocess.run([sys.executable, '-c', program, package,
                                '--project', other_project, '--skills-dir', skills],
                               capture_output=True, text=True, timeout=20)
        Path(receipt).write_text(json.dumps({'exit': other.returncode,
                                           'stdout': other.stdout, 'stderr': other.stderr,
                                           'locks': [str(Path(root) / name)
                                                     for root in (project, skills)
                                                     for name in ('.caldea-install.lock',
                                                                  '.chaldea-install.lock')
                                                     if (Path(root) / name).is_dir()]}))
        raise OSError('first project final write failure')
    return original_replace(source, destination)
os.replace = fail_final
sys.argv = ['installer', package, '--project', project, '--skills-dir', skills]
exec(compile(program, 'install.sh heredoc', 'exec'))
'''
        process = subprocess.run([sys.executable, '-c', harness, program, str(ROOT),
                                  str(self.project), str(self.skills), str(other_project), str(receipt)],
                                 capture_output=True, text=True, cwd=self.root, timeout=30)
        self.assertEqual(process.returncode, 2, process.stdout + process.stderr)
        other = json.loads(receipt.read_text())
        self.assertEqual(other['exit'], 2, other)
        self.assertEqual(set(other['locks']),
                         {str(root / name) for root in (self.project, self.skills)
                          for name in ('.caldea-install.lock', '.chaldea-install.lock')})
        self.assertFalse((other_project / 'AGENTS.md').exists())
        self.assertFalse((self.skills / '.caldea-install.lock').exists())
        self.run_install(project=other_project)
        self.run_install('--check', project=other_project)

    def test_newer_declared_or_installed_versions_never_downgrade(self):
        for first, last, label in ((START, END, b'Chaldea version:'),
                                   (OLD_START, OLD_END, b'Caldea version:'),
                                   (OLD_START, OLD_END, 'Caldea 버전:'.encode())):
            with self.subTest(label=label):
                self.agents.write_bytes(first + b'\n' + label + b' 0.12.0\n' + last + b'\n')
                self.assert_preflight_refused()
                self.assertFalse(self.skills.exists())
        # The 0.3.0 prose form must not bypass downgrade refusal.
        for label in ('패키지 버전:', '패키지 소스 버전:'):
            with self.subTest(prose_label=label):
                self.agents.write_bytes(OLD_START + b'\n' + label.encode() +
                                        ' 0.12.0. 설명 문장\n'.encode() + OLD_END + b'\n')
                self.assert_preflight_refused()
                self.assertFalse(self.skills.exists())
        self.agents.unlink()
        for name, marker in (('chal-run', OWNER), ('caldea-run', OLD_OWNER),
                             ('milestone-loop', OLD_OWNER)):
            with self.subTest(name=name):
                path = self.skills / name / 'SKILL.md'
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(legacy_skill(name, '0.12.0', marker))
                self.assert_preflight_refused()
                self.assertFalse(self.agents.exists())
                path.unlink()

    def test_newer_skill_metadata_is_not_overridden_by_unversioned_agents(self):
        self.run_install()
        self.skill.write_bytes(legacy_skill('chal-run', '1.0.0', OWNER))
        self.agents.write_bytes(START + b'\nunversioned\n' + END + b'\n')
        self.assert_preflight_refused()

    def test_ambiguous_or_invalid_declared_versions_conflict(self):
        for declaration in (b'Chaldea version: latest\n',
                            b'Chaldea version: 0.4.0\nChaldea version: 0.4.0\n',
                            b'Chaldea version: 0.4.0\nCaldea version: 0.4.0\n',
                            b'Chaldea version: 0.6.0. trailing prose\n',
                            '패키지 버전: 0.3.0.\n'.encode(),
                            '패키지 버전: 0.3.0.extra\n'.encode(),
                            '패키지 버전: 0.3.0. 설명\nCaldea 버전: 0.4.0\n'.encode()):
            with self.subTest(declaration=declaration):
                self.agents.write_bytes(START + b'\n' + declaration + END + b'\n')
                self.assert_preflight_refused()

    def test_unrelated_version_text_outside_managed_block_is_preserved(self):
        original = b'Chaldea version: 99.0.0\nuser-owned example, not a declaration\n'
        self.agents.write_bytes(original)
        self.run_install()
        self.assertTrue(self.agents.read_bytes().startswith(original))
        self.run_install('--check')

    def test_project_state_files_and_directories_preserve_exact_backups(self):
        for legacy in ('.caldea', '.calidea'):
            for directory in (False, True):
                with self.subTest(legacy=legacy, directory=directory):
                    project = self.root / (legacy[1:] + str(directory))
                    project.mkdir()
                    source = project / legacy
                    payload = b'\x00\xff\r\nopaque .caldea/.calidea user bytes\n'
                    if directory:
                        source.mkdir()
                        (source / 'nested').mkdir()
                        content = source / 'nested/state.bin'
                        content.write_bytes(payload)
                        (source / 'empty').mkdir()
                    else:
                        content = source
                        content.write_bytes(payload)
                    content.chmod(0o640)
                    original_mtime = content.stat().st_mtime_ns
                    original_mode = stat.S_IMODE(content.stat().st_mode)
                    occupied = project / (legacy + '-backup')
                    occupied.write_bytes(b'keep existing backup')
                    custom = project / 'custom-config.json'
                    custom.write_bytes(b'{"path": ".caldea/private"}')
                    before = self.snapshot()
                    self.run_install('--check', code=1, project=project)
                    self.assertEqual(before, self.snapshot())
                    self.run_install(project=project)
                    destination = project / '.chaldea'
                    backup = project / (legacy + '-backup.1')
                    migrated = destination / 'nested/state.bin' if directory else destination
                    copied = backup / 'nested/state.bin' if directory else backup
                    self.assertFalse(source.exists())
                    for path in (migrated, copied):
                        self.assertEqual(path.read_bytes(), payload)
                    self.assertEqual(migrated.stat().st_mtime_ns, original_mtime)
                    self.assertEqual(stat.S_IMODE(migrated.stat().st_mode), original_mode)
                    if directory:
                        self.assertTrue((destination / 'empty').is_dir())
                        self.assertTrue((backup / 'empty').is_dir())
                    self.assertEqual(occupied.read_bytes(), b'keep existing backup')
                    self.assertEqual(custom.read_bytes(), b'{"path": ".caldea/private"}')
                    before = self.snapshot()
                    self.run_install(project=project)
                    self.run_install('--check', project=project)
                    self.assertEqual(before, self.snapshot())

    def test_project_state_conflicts_refused_before_any_writes(self):
        for source_is_dir in (False, True):
            for other in ('.chaldea', '.calidea'):
                with self.subTest(directory=source_is_dir, other=other):
                    source = self.project / '.caldea'
                    if source_is_dir:
                        source.mkdir()
                    else:
                        source.write_bytes(b'opaque')
                    conflict = self.project / other
                    conflict.mkdir()
                    self.assert_preflight_refused()
                    self.assertFalse(self.skills.exists())
                    self.assertFalse((self.project / '.caldea-backup').exists())
                    conflict.rmdir()
                    source.rmdir() if source_is_dir else source.unlink()

    def test_state_symlinks_and_overlapping_skill_roots_are_refused(self):
        outside = self.root / 'outside'
        outside.mkdir()
        payload = outside / 'private'
        payload.write_bytes(b'private data')
        source = self.project / '.caldea'
        source.symlink_to(outside, target_is_directory=True)
        self.assert_preflight_refused()
        source.unlink()
        source.mkdir()
        nested = source / 'nested'
        nested.symlink_to(payload)
        self.assert_preflight_refused()
        nested.unlink()
        destination = self.project / '.chaldea'
        destination.symlink_to(outside, target_is_directory=True)
        self.assert_preflight_refused()
        destination.unlink()
        backup = self.project / '.caldea-backup'
        backup.symlink_to(outside, target_is_directory=True)
        self.assert_preflight_refused()
        backup.unlink()
        before = self.snapshot()
        for extra in ((), ('--check',)):
            self.run_install(*extra, code=2, skills=source / 'skills')
            self.assertEqual(before, self.snapshot())
        self.assertEqual(payload.read_bytes(), b'private data')

    def test_special_state_nodes_are_refused(self):
        if not hasattr(os, 'mkfifo'):
            self.skipTest('Named pipes are unavailable on this platform')
        state = self.project / '.caldea'
        state.mkdir()
        os.mkfifo(state / 'pipe')
        # Do not snapshot/read the pipe: preflight itself must reject it without opening.
        for extra in ((), ('--check',)):
            self.run_install(*extra, code=2)
            self.assertFalse(self.skills.exists())
            self.assertFalse(self.agents.exists())
            self.assertFalse((self.project / '.caldea-backup').exists())

    def test_legacy_state_backup_names_are_not_discovered(self):
        files = {}
        for name in ('.caldea-backup', '.caldea-backup.1', '.calidea-backup', '.caldea.bak-old',
                     '.caldea.json', '.calidea-state.json'):
            path = self.project / name
            path.write_bytes(b'opaque historical state or unrelated metadata')
            files[path] = path.read_bytes()
        self.run_install()
        self.run_install('--check')
        self.assertFalse((self.project / '.chaldea').exists())
        for path, content in files.items():
            self.assertEqual(path.read_bytes(), content)

    def test_regular_state_file_rolls_back_and_retains_exact_backup(self):
        source = self.project / '.calidea'
        payload = b'\x00opaque state file\r\n'
        source.write_bytes(payload)
        self.fail_agents_install()
        self.assertEqual(source.read_bytes(), payload)
        self.assertEqual((self.project / '.calidea-backup').read_bytes(), payload)
        self.assertFalse((self.project / '.chaldea').exists())
        self.assertFalse(self.skill.exists())

    def test_old_and_new_install_locks_block_both_selected_roots(self):
        self.skills.mkdir()
        for root in (self.project, self.skills):
            for name in ('.caldea-install.lock', '.chaldea-install.lock'):
                with self.subTest(root=root, name=name):
                    lock = root / name
                    lock.mkdir()
                    self.assert_preflight_refused()
                    lock.rmdir()

    def run_state_only(self, *extra, code=0, fail_after_move=False, backup_fault='none',
                       security_fault='none'):
        program = (ROOT / 'install.sh').read_text(encoding='utf-8').split("<<'PY'\n", 1)[1].rsplit('\nPY', 1)[0]
        harness = '''import builtins, ctypes, os, shutil, sys
from pathlib import Path
from types import SimpleNamespace
program, package, project, fail, backup_fault, security_fault, *extra = sys.argv[1:]
def forbid_home(cls):
    raise AssertionError('Project-state-only mode must not resolve a home directory')
Path.home = classmethod(forbid_home)
original_print = builtins.print
def fail_after_move(*values, **kwargs):
    if fail == 'yes' and values and str(values[0]).startswith('MIGRATED:'):
        raise OSError('injected state-only post-migration failure')
    return original_print(*values, **kwargs)
builtins.print = fail_after_move
original_copystat = shutil.copystat
def alter_backup(source, destination, *args, **kwargs):
    result = original_copystat(source, destination, *args, **kwargs)
    source, destination = Path(source), Path(destination)
    if not destination.is_file():
        return result
    if backup_fault == 'backup-metadata':
        info = destination.stat()
        rounded = (info.st_mtime_ns // 2_000_000_000 - 1) * 2_000_000_000
        os.utime(destination, ns=(info.st_atime_ns, rounded))
    elif backup_fault == 'backup-bytes':
        destination.write_bytes(b'corrupted backup bytes')
    elif backup_fault == 'backup-structure':
        (destination.parent / 'unexpected-node').write_bytes(b'not present in source')
    elif backup_fault == 'source-bytes':
        info = source.stat()
        source.write_bytes(b'concurrent source bytes')
        os.utime(source, ns=(info.st_atime_ns, info.st_mtime_ns))
    elif backup_fault == 'source-metadata':
        info = source.stat()
        os.utime(source, ns=(info.st_atime_ns, info.st_mtime_ns - 2_000_000_000))
    return result
shutil.copystat = alter_backup
def occupy_destination(destination):
    destination = Path(os.fsdecode(destination))
    expected = '.caldea' if security_fault == 'rollback-destination' else '.chaldea'
    if security_fault in ('late-destination', 'rollback-destination') and destination.name == expected:
        destination.write_bytes(b'independent concurrent consumer state')
original_rename = os.rename
def racing_rename(source, destination, *args, **kwargs):
    occupy_destination(destination)
    return original_rename(source, destination, *args, **kwargs)
os.rename = racing_rename
original_cdll = ctypes.CDLL
class RacingFunction:
    def __init__(self, function):
        object.__setattr__(self, 'function', function)
    def __getattr__(self, name):
        return getattr(self.function, name)
    def __setattr__(self, name, value):
        setattr(self.function, name, value)
    def __call__(self, *args):
        occupy_destination(args[-2])
        return self.function(*args)
class RacingLibrary:
    def __init__(self, library):
        self.library = library
    def __getattr__(self, name):
        function = getattr(self.library, name)
        return RacingFunction(function) if name in ('renameat2', 'renamex_np') else function
def racing_cdll(*args, **kwargs):
    return RacingLibrary(original_cdll(*args, **kwargs))
ctypes.CDLL = racing_cdll
if security_fault == 'unsupported-platform':
    sys.platform = 'unsupported-state-move-platform'
if security_fault.startswith('reparse-'):
    unsafe = (Path(project) if security_fault == 'reparse-ancestor' else
              Path(project) / '.caldea/nested' if security_fault == 'reparse-nested' else
              Path(project) / '.caldea')
    original_lstat = Path.lstat
    def reparse_lstat(path, *args, **kwargs):
        if unsafe in path.parents:
            raise AssertionError('Descendant inspected before redirecting ancestor was rejected')
        info = original_lstat(path, *args, **kwargs)
        if path == unsafe:
            return SimpleNamespace(st_mode=info.st_mode, st_file_attributes=0x400,
                                   st_reparse_tag=0 if security_fault == 'reparse-unknown' else 0xa0000003)
        return info
    Path.lstat = reparse_lstat
sys.argv = ['installer', package, '--project', project, '--project-state-only', *extra]
exec(compile(program, 'install.sh heredoc', 'exec'))
'''
        process = subprocess.run([sys.executable, '-c', harness, program, str(ROOT),
                                  str(self.project), 'yes' if fail_after_move else 'no',
                                  backup_fault, security_fault, *extra],
                                 capture_output=True, text=True, cwd=self.root)
        self.assertEqual(process.returncode, code, process.stdout + process.stderr)
        return process

    def test_native_state_only_preserves_agents_skills_and_never_resolves_home(self):
        native_agents = (b'custom prefix\n' + START +
                         b'\nChaldea version: 0.4.0\nNative /chal:run from approved plugin root.\n' +
                         END + b'\ncustom suffix\n')
        self.agents.write_bytes(native_agents)
        self.skills.mkdir()
        custom = self.skills / 'user-owned.txt'
        custom.write_bytes(b'leave every skill root untouched')
        source = self.project / '.caldea'
        source.mkdir()
        (source / 'opaque').write_bytes(b'\x00\xff native state\r\n')
        before = self.snapshot()
        self.run_state_only('--check', '--skills-dir', str(self.skills), code=1)
        self.assertEqual(before, self.snapshot())
        self.run_state_only('--skills-dir', str(self.skills), '--target', 'claude')
        self.assertEqual(self.agents.read_bytes(), native_agents)
        self.assertEqual(custom.read_bytes(), b'leave every skill root untouched')
        self.assertEqual(list(self.skills.iterdir()), [custom])
        self.assertEqual((self.project / '.chaldea/opaque').read_bytes(), b'\x00\xff native state\r\n')
        self.assertEqual((self.project / '.caldea-backup/opaque').read_bytes(), b'\x00\xff native state\r\n')
        before = self.snapshot()
        self.run_state_only()
        self.run_state_only('--check')
        self.assertEqual(before, self.snapshot())
        self.assertEqual(list(self.project.glob('AGENTS.md.bak-*')), [])

    def test_state_only_without_agents_or_state_creates_nothing(self):
        before = self.snapshot()
        self.run_state_only('--check')
        self.run_state_only()
        self.assertEqual(before, self.snapshot())
        self.assertFalse(self.agents.exists())
        self.assertFalse(self.skills.exists())
        # Also exercise the shell entry point with an explicit ignored skill target.
        self.run_install('--project-state-only')
        self.assertFalse(self.skills.exists())
        self.assertFalse(self.agents.exists())

    def test_state_only_migrates_regular_file_without_creating_agents_or_skills(self):
        source = self.project / '.calidea'
        source.write_bytes(b'\x00opaque file\r\n')
        self.run_state_only('--check', code=1)
        self.run_state_only()
        self.assertEqual((self.project / '.chaldea').read_bytes(), b'\x00opaque file\r\n')
        self.assertEqual((self.project / '.calidea-backup').read_bytes(), b'\x00opaque file\r\n')
        self.assertFalse(self.skills.exists())
        self.assertFalse(self.agents.exists())

    def test_state_only_conflicts_and_newer_declarations_never_write(self):
        source = self.project / '.caldea'
        source.write_bytes(b'original state')
        declarations = [START + b'\nChaldea version: 0.12.0\n' + END,
                        OLD_START + b'\nCaldea version: 0.12.0\n' + OLD_END,
                        START + b'\nChaldea version: invalid\n' + END,
                        START + b'\n' + OLD_END]
        for declaration in declarations:
            self.agents.write_bytes(declaration)
            before = self.snapshot()
            for extra in ((), ('--check',)):
                self.run_state_only(*extra, code=2)
                self.assertEqual(before, self.snapshot())
        self.agents.unlink()
        for name in ('.chaldea', '.calidea'):
            conflict = self.project / name
            conflict.mkdir()
            before = self.snapshot()
            for extra in ((), ('--check',)):
                self.run_state_only(*extra, code=2)
                self.assertEqual(before, self.snapshot())
            conflict.rmdir()
        self.assertFalse(self.skills.exists())
        self.assertFalse((self.project / '.caldea-backup').exists())

    def test_state_only_reuses_rollback_and_preserves_existing_backups(self):
        source = self.project / '.caldea'
        source.mkdir()
        payload = b'\x00\xff rollback state\r\n'
        (source / 'opaque').write_bytes(payload)
        occupied = self.project / '.caldea-backup'
        occupied.write_bytes(b'old backup must remain')
        original_agents = b'user native instructions; no portable routing'
        self.agents.write_bytes(original_agents)
        self.run_state_only(code=2, fail_after_move=True)
        self.assertEqual((source / 'opaque').read_bytes(), payload)
        self.assertFalse((self.project / '.chaldea').exists())
        self.assertEqual((self.project / '.caldea-backup.1/opaque').read_bytes(), payload)
        self.assertEqual(occupied.read_bytes(), b'old backup must remain')
        self.assertEqual(self.agents.read_bytes(), original_agents)
        self.assertFalse(self.skills.exists())
        for name in ('.caldea-install.lock', '.chaldea-install.lock'):
            self.assertFalse((self.project / name).exists())

    def test_state_only_obeys_project_locks_but_does_not_inspect_skill_locks(self):
        for name in ('.caldea-install.lock', '.chaldea-install.lock'):
            lock = self.project / name
            lock.mkdir()
            before = self.snapshot()
            self.run_state_only(code=2)
            self.run_state_only('--check', code=2)
            self.assertEqual(before, self.snapshot())
            lock.rmdir()
        self.skills.mkdir()
        (self.skills / '.caldea-install.lock').mkdir()
        self.run_state_only('--skills-dir', str(self.skills))
        self.assertTrue((self.skills / '.caldea-install.lock').is_dir())

    def test_state_backup_metadata_differences_do_not_change_payload_equivalence(self):
        for directory in (False, True):
            with self.subTest(directory=directory):
                source = self.project / '.caldea'
                if directory:
                    source.mkdir()
                    content = source / 'opaque'
                else:
                    content = source
                payload = b'\x00\xff exact backup bytes\r\n'
                content.write_bytes(payload)
                original_mtime = content.stat().st_mtime_ns
                self.run_state_only(backup_fault='backup-metadata')
                destination = self.project / '.chaldea'
                backup = self.project / '.caldea-backup'
                migrated = destination / 'opaque' if directory else destination
                copied = backup / 'opaque' if directory else backup
                self.assertEqual(migrated.read_bytes(), payload)
                self.assertEqual(copied.read_bytes(), payload)
                self.assertEqual(migrated.stat().st_mtime_ns, original_mtime)
                self.assertNotEqual(copied.stat().st_mtime_ns, original_mtime)
                if directory:
                    shutil.rmtree(destination)
                    shutil.rmtree(backup)
                else:
                    destination.unlink()
                    backup.unlink()

    def test_state_backup_payload_corruption_or_source_changes_are_refused(self):
        for fault in ('backup-bytes', 'backup-structure', 'source-bytes', 'source-metadata'):
            with self.subTest(fault=fault):
                source = self.project / '.caldea'
                source.mkdir()
                content = source / 'opaque'
                payload = b'original source bytes\r\n'
                content.write_bytes(payload)
                original_mtime = content.stat().st_mtime_ns
                self.run_state_only(code=2, backup_fault=fault)
                self.assertFalse((self.project / '.chaldea').exists())
                self.assertFalse(self.skills.exists())
                self.assertFalse(self.agents.exists())
                if fault == 'source-bytes':
                    self.assertEqual(content.read_bytes(), b'concurrent source bytes')
                else:
                    self.assertEqual(content.read_bytes(), payload)
                if fault == 'source-metadata':
                    self.assertNotEqual(content.stat().st_mtime_ns, original_mtime)
                backup = self.project / '.caldea-backup'
                self.assertTrue(backup.exists())
                for name in ('.caldea-install.lock', '.chaldea-install.lock'):
                    self.assertFalse((self.project / name).exists())
                shutil.rmtree(source)
                shutil.rmtree(backup)

    def test_atomic_state_move_preserves_concurrent_destination_and_legacy_histories(self):
        source = self.project / '.caldea'
        payload = b'original legacy state'
        source.write_bytes(payload)
        self.run_state_only(code=2, security_fault='late-destination')
        self.assertEqual(source.read_bytes(), payload)
        self.assertEqual((self.project / '.caldea-backup').read_bytes(), payload)
        self.assertEqual((self.project / '.chaldea').read_bytes(),
                         b'independent concurrent consumer state')
        self.assertFalse(self.skills.exists())
        self.assertFalse(self.agents.exists())

    def test_atomic_rollback_preserves_concurrent_original_name_and_migrated_history(self):
        payload = b'original legacy state'
        source = self.project / '.caldea'
        source.write_bytes(payload)
        self.run_state_only(code=2, fail_after_move=True, security_fault='rollback-destination')
        self.assertEqual(source.read_bytes(), b'independent concurrent consumer state')
        self.assertEqual((self.project / '.chaldea').read_bytes(), payload)
        self.assertEqual((self.project / '.caldea-backup').read_bytes(), payload)
        for name in ('.caldea-install.lock', '.chaldea-install.lock'):
            self.assertFalse((self.project / name).exists())

    def test_unsupported_atomic_move_platform_fails_without_overwriting_state(self):
        if os.name == 'nt':
            self.skipTest('Native Windows rename already provides no-replace semantics')
        source = self.project / '.caldea'
        source.write_bytes(b'legacy source bytes')
        self.run_state_only(code=2, security_fault='unsupported-platform')
        self.assertEqual(source.read_bytes(), b'legacy source bytes')
        self.assertEqual((self.project / '.caldea-backup').read_bytes(), b'legacy source bytes')
        self.assertFalse((self.project / '.chaldea').exists())

    def test_redirecting_reparse_points_rejected_before_descendant_inspection(self):
        source = self.project / '.caldea'
        source.mkdir()
        (source / 'nested').mkdir()
        (source / 'nested/opaque').write_bytes(b'private fixture')
        before = self.snapshot()
        for fault in ('reparse-root', 'reparse-nested', 'reparse-ancestor', 'reparse-unknown'):
            for extra in ((), ('--check',)):
                with self.subTest(fault=fault, extra=extra):
                    self.run_state_only(*extra, code=2, security_fault=fault)
                    self.assertEqual(before, self.snapshot())
                    self.assertFalse((self.project / '.caldea-backup').exists())
                    self.assertFalse((self.project / '.chaldea').exists())

    @unittest.skipUnless(os.name == 'nt', 'Actual directory junctions require native Windows')
    def test_actual_windows_root_and_nested_junctions_refused_before_backups(self):
        outside = self.root / 'outside-fixture'
        outside.mkdir()
        marker = outside / 'public-marker.txt'
        marker.write_bytes(b'outside approved project; do not copy')
        for nested in (False, True):
            with self.subTest(nested=nested):
                source = self.project / '.caldea'
                if nested:
                    source.mkdir()
                    junction = source / 'nested'
                else:
                    junction = source
                result = subprocess.run(['cmd', '/c', 'mklink', '/J', str(junction), str(outside)],
                                        capture_output=True, text=True)
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                try:
                    self.assertFalse(junction.is_symlink())
                    self.assertTrue(junction.lstat().st_file_attributes & 0x400)
                    for extra in ((), ('--check',), ('--project-state-only',),
                                  ('--project-state-only', '--check')):
                        self.run_install(*extra, code=2)
                        self.assertFalse((self.project / '.caldea-backup').exists())
                        self.assertFalse((self.project / '.chaldea').exists())
                        self.assertFalse(self.skills.exists())
                        self.assertFalse(self.agents.exists())
                    self.assertEqual(marker.read_bytes(), b'outside approved project; do not copy')
                finally:
                    junction.rmdir()
                    if nested:
                        source.rmdir()


class ProseBudgetContract(unittest.TestCase):
    """D021 meta-lints pass on this package and fail closed on oversized defect fixtures."""

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(dir=os.path.realpath(tempfile.gettempdir()))
        self.addCleanup(self.temp.cleanup)
        self.package = Path(self.temp.name) / 'package'
        self.package.mkdir()
        for name in ('AGENTS.md', 'install.sh', 'VERSION'):
            shutil.copy2(ROOT / name, self.package / name)
        shutil.copytree(ROOT / 'skills', self.package / 'skills')

    def mutate(self, relative, old, new):
        path = self.package / relative
        text = path.read_bytes().decode('utf-8')
        self.assertIn(old, text)
        path.write_bytes(text.replace(old, new, 1).encode('utf-8'))

    def test_current_package_is_within_every_budget(self):
        self.assertEqual(verify.meta_lints(ROOT, NAMES), [])
        self.assertEqual(verify.meta_lints(self.package, NAMES), [])

    def test_oversized_root_managed_block_fails(self):
        self.mutate('AGENTS.md', verify.MANAGED_END,
                    'x' * verify.MANAGED_BLOCK_MAX_BYTES + '\n' + verify.MANAGED_END)
        errors = verify.meta_lints(self.package, NAMES)
        self.assertEqual(len(errors), 1, errors)
        self.assertIn('AGENTS.md: managed block is', errors[0])

    def test_block_exactly_at_ceiling_passes_and_one_more_byte_fails(self):
        text = verify.MANAGED_START + verify.MANAGED_END
        pad = verify.MANAGED_BLOCK_MAX_BYTES - len(text.encode())
        exact = verify.MANAGED_START + '한' * (pad // 3) + 'x' * (pad % 3) + verify.MANAGED_END
        self.assertEqual(verify.managed_block_bytes(exact, 'fixture'), verify.MANAGED_BLOCK_MAX_BYTES)
        with self.assertRaises(ValueError):
            verify.managed_block_bytes(exact.replace(verify.MANAGED_END, 'x' + verify.MANAGED_END),
                                       'fixture')

    def test_missing_or_duplicate_managed_markers_fail(self):
        for text in ('no block', verify.MANAGED_START + verify.MANAGED_END * 2,
                     verify.MANAGED_END + verify.MANAGED_START):
            with self.subTest(text=text), self.assertRaises(ValueError):
                verify.managed_block_bytes(text, 'fixture')

    def test_oversized_installer_snippet_fails(self):
        self.mutate('install.sh', '### Non-negotiables\n',
                    '### Non-negotiables\n' + 'Padding prose line.\n' * 250)
        errors = verify.meta_lints(self.package, NAMES)
        self.assertEqual(len(errors), 1, errors)
        self.assertIn('install.sh snippet: managed block is', errors[0])

    def test_long_descriptions_fail_including_investigate_limit(self):
        cases = {'investigate': 101, 'plan': 361, 'review': verify.DESCRIPTION_MAX_CHARS + 1}
        for name, length in cases.items():
            with self.subTest(name=name):
                path = self.package / 'skills' / name / 'SKILL.md'
                original = path.read_bytes().decode('utf-8')
                line = next(item for item in original.splitlines()
                            if item.startswith('description: '))
                path.write_bytes(original.replace(
                    line, 'description: ' + json.dumps('d' * length), 1).encode('utf-8'))
                errors = verify.meta_lints(self.package, NAMES)
                self.assertEqual(errors, [f'{name}: description is {length} characters; '
                                          f'ceiling is {length - 1} (D021)'])
                path.write_bytes(original.encode('utf-8'))
        self.assertEqual(verify.meta_lints(self.package, NAMES), [])

    def test_investigate_description_stays_within_omp_verbatim_limit(self):
        self.assertEqual(verify.DESCRIPTION_LIMITS['investigate'], 100)
        text = (ROOT / 'skills/investigate/SKILL.md').read_text(encoding='utf-8')
        line = next(item for item in text.splitlines() if item.startswith('description: '))
        self.assertLessEqual(len(json.loads(line[len('description: '):])), 100)

    def test_oversized_skill_bodies_and_total_fail(self):
        for name, limit in (('verify', verify.LEAF_SKILL_MAX_BYTES),
                            ('init', verify.CORE_SKILL_MAX_BYTES)):
            with self.subTest(name=name):
                path = self.package / 'skills' / name / 'SKILL.md'
                original = path.read_bytes()
                path.write_bytes(original + b'x' * (limit - len(original) + 1))
                errors = verify.meta_lints(self.package, NAMES)
                self.assertIn(f'{name}: SKILL.md is {limit + 1} UTF-8 bytes; '
                              f'ceiling is {limit} (D021)', errors)
                path.write_bytes(original)
        original_limit = verify.SKILLS_TOTAL_MAX_BYTES
        self.addCleanup(setattr, verify, 'SKILLS_TOTAL_MAX_BYTES', original_limit)
        verify.SKILLS_TOTAL_MAX_BYTES = 1000
        self.assertTrue(any(error.startswith('All skills total')
                            for error in verify.meta_lints(self.package, NAMES)))

    def test_same_skill_size_and_description_failures_are_both_reported(self):
        path = self.package / 'skills/risk/SKILL.md'
        original = path.read_bytes().decode('utf-8')
        line = next(item for item in original.splitlines() if item.startswith('description: '))
        oversized = original.replace(
            line, 'description: ' + json.dumps('d' * (verify.DESCRIPTION_MAX_CHARS + 1)), 1
        )
        pad = verify.LEAF_SKILL_MAX_BYTES - len(oversized.encode('utf-8')) + 1
        path.write_bytes((oversized + 'x' * max(1, pad)).encode('utf-8'))
        errors = verify.meta_lints(self.package, NAMES)
        self.assertEqual(len(errors), 2, errors)
        self.assertTrue(any('risk: SKILL.md is' in e for e in errors), errors)
        self.assertTrue(any('risk: description is' in e for e in errors), errors)

    def test_body_description_line_does_not_satisfy_frontmatter_check(self):
        path = self.package / 'skills/risk/SKILL.md'
        original = path.read_bytes().decode('utf-8')
        line = next(item for item in original.splitlines() if item.startswith('description: '))
        mutated = original.replace(line + '\n', '', 1) + '\ndescription: "body decoy"\n'
        path.write_bytes(mutated.encode('utf-8'))
        self.assertNotIn(b'\r\n', path.read_bytes())
        errors = verify.meta_lints(self.package, NAMES)
        self.assertEqual(errors, ['risk: description line is missing'])


class EmittedBlockContract(unittest.TestCase):
    """The block the installer actually writes obeys the D021 budget, including upgrades."""

    setUp = InstallContract.setUp
    run_install = InstallContract.run_install
    snapshot = InstallContract.snapshot

    def emitted_block(self):
        return self.agents.read_bytes().decode('utf-8')

    def test_fresh_install_block_is_within_budget_and_check_is_idempotent(self):
        self.run_install()
        size = verify.managed_block_bytes(self.emitted_block(), 'installed AGENTS.md')
        self.assertLessEqual(size, verify.MANAGED_BLOCK_MAX_BYTES)
        for route in ('chal:run', 'chal:route', 'chal:init', 'chal:update', 'chal:discover',
                      'chal:respond', 'Chaldea version: ' + (ROOT / 'VERSION').read_text().strip()):
            self.assertIn(route, self.emitted_block())
        before = self.snapshot()
        self.run_install('--check')
        self.run_install()
        self.assertEqual(before, self.snapshot())

    def test_upgrade_from_large_091_block_shrinks_within_budget(self):
        old_block = (START + b'\n## Chaldea workflow routing\nChaldea version: 0.9.1\n' +
                     b'Verbose 0.9.1 managed prose line.\n' * 240 + END + b'\n')
        original = b'# user rules\n\n' + old_block + b'\n## after\nkeep\n'
        self.agents.write_bytes(original)
        self.assertGreater(len(old_block), verify.MANAGED_BLOCK_MAX_BYTES)
        for name in NAMES:
            path = self.skills / ('chal-' + name) / 'SKILL.md'
            path.parent.mkdir(parents=True, exist_ok=True)
            current = (ROOT / 'skills' / name / 'SKILL.md').read_bytes().decode('utf-8')
            current = current.replace(f'\nname: {name}\n', f'\nname: chal-{name}\n', 1)
            path.write_bytes(current.replace(
                'metadata: {"version": "' + (ROOT / 'VERSION').read_text(encoding='utf-8').strip() + '"}',
                'metadata: {"version": "0.9.1"}', 1).encode('utf-8'))
        self.run_install('--check', code=1)
        self.run_install()
        self.run_install('--check')
        result = self.agents.read_bytes()
        self.assertTrue(result.startswith(b'# user rules\n\n'))
        self.assertTrue(result.endswith(b'\n## after\nkeep\n'))
        self.assertNotIn(b'Verbose 0.9.1', result)
        verify.managed_block_bytes(result.decode('utf-8'), 'upgraded AGENTS.md')
        self.assertIn(original, [path.read_bytes() for path in self.project.glob('AGENTS.md.bak-*')])


class FormalModelSyncContract(unittest.TestCase):
    """D022: the Lean model must record the hash of the current workflow stateDiagram."""

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(dir=os.path.realpath(tempfile.gettempdir()))
        self.addCleanup(self.temp.cleanup)
        self.package = Path(self.temp.name) / 'package'
        for relative in (verify.WORKFLOW_DOC, verify.FORMAL_MODEL):
            (self.package / relative).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / relative, self.package / relative)

    def mutate(self, relative, old, new):
        # Bytes, not write_text: native Windows text mode would emit CRLF (D021-001).
        path = self.package / relative
        text = path.read_bytes().decode('utf-8')
        self.assertIn(old, text)
        path.write_bytes(text.replace(old, new, 1).encode('utf-8'))
        self.assertNotIn(b'\r\n', path.read_bytes())

    def test_current_package_is_in_sync(self):
        self.assertEqual(verify.check_formal_sync(ROOT), verify.check_formal_sync(self.package))

    def test_changed_diagram_fails(self):
        self.mutate(verify.WORKFLOW_DOC, 'Repair --> Revalidation: repairs saved',
                    'Repair --> CompletionDecision: repairs saved')
        with self.assertRaisesRegex(ValueError, 'Update the model'):
            verify.check_formal_sync(self.package)

    def test_prose_outside_the_diagram_is_not_covered(self):
        # The hash ties only the diagram to the model; D022 says prose constants need a separate check.
        self.mutate(verify.WORKFLOW_DOC, 'Maximum **three rounds including the first verdict**',
                    'Maximum **five rounds including the first verdict**')
        self.assertEqual(verify.check_formal_sync(self.package), verify.check_formal_sync(ROOT))

    def test_missing_or_duplicate_recorded_hash_fails(self):
        digest = verify.check_formal_sync(self.package)
        line = f'workflow-diagram-sha256: {digest}'
        self.mutate(verify.FORMAL_MODEL, line, line + '\n' + line)
        with self.assertRaisesRegex(ValueError, 'Update the model'):
            verify.check_formal_sync(self.package)
        self.mutate(verify.FORMAL_MODEL, line + '\n' + line, 'no recorded hash')
        with self.assertRaisesRegex(ValueError, 'records no workflow'):
            verify.check_formal_sync(self.package)

    def test_missing_or_duplicate_diagram_fails(self):
        self.mutate(verify.WORKFLOW_DOC, '```mermaid\nstateDiagram-v2', '```text\nstateDiagram-v2')
        with self.assertRaisesRegex(ValueError, 'exactly one mermaid stateDiagram-v2'):
            verify.check_formal_sync(self.package)
        path = self.package / verify.WORKFLOW_DOC
        block = '```mermaid\nstateDiagram-v2\n    [*] --> A\n```\n'
        path.write_bytes(path.read_bytes() + (block * 2).encode('utf-8'))
        with self.assertRaisesRegex(ValueError, 'exactly one mermaid stateDiagram-v2'):
            verify.check_formal_sync(self.package)


if __name__ == '__main__':
    unittest.main(verbosity=2)
