#!/usr/bin/env python3
"""실제 홈을 변경하지 않는 임시 프로젝트 기반 설치 경계·회귀 검증."""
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

from verify import links

ROOT = Path(__file__).resolve().parents[1]
CATALOG = json.loads((ROOT / 'skills/catalog.json').read_text(encoding='utf-8'))
NAMES = CATALOG['skills']
START = b'<!-- caldea-workflow:start -->'
END = b'<!-- caldea-workflow:end -->'
OWNER = b'<!-- caldea-workflow:managed-skill:v1 -->'


def legacy_skill(name):
    return (f'---\nname: {name}\ndescription: "Previous managed skill"\n'
            'metadata: {"version": "0.3.0"}\n---\n').encode() + OWNER + b'\n\nprior bytes\n'


class InstallContract(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(dir=os.path.realpath(tempfile.gettempdir()))
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.project = self.root / '한글 project'
        self.project.mkdir()
        self.skills = self.root / 'agent skills'
        self.agents = self.project / 'AGENTS.md'
        self.skill = self.skills / 'caldea-run/SKILL.md'
        self.respond = self.skills / 'caldea-respond/SKILL.md'
        self.license = self.respond.parent / 'LICENSE'
        self.update = self.skills / 'caldea-update/SKILL.md'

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
        license_path = self.skills / 'i-have-adhd/LICENSE'
        license_path.write_bytes(b'previous license\r\nexact bytes\x00\n')
        previous[license_path] = license_path.read_bytes()
        return previous

    def test_fresh_install_inventory_portable_links_and_readonly_check(self):
        self.run_install('--check', code=1)
        self.assertFalse(self.skills.exists())
        self.assertFalse(self.agents.exists())
        self.run_install()
        self.assertEqual({p.parent.name for p in self.skills.glob('*/SKILL.md')},
                         {'caldea-' + name for name in NAMES})
        for name in NAMES:
            installed = self.skills / ('caldea-' + name) / 'SKILL.md'
            self.assertIn('\nname: caldea-' + name + '\n', installed.read_text(encoding='utf-8'))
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
        expected = 'Caldea 버전: '.encode() + (ROOT / 'VERSION').read_text().strip().encode()
        for declaration in (b'', '패키지 버전: 0.3.0\n'.encode()):
            with self.subTest(declaration=declaration):
                prefix, suffix = b'user prefix\r\n', b'\r\nuser suffix'
                original = prefix + START + b'\n' + declaration + END + b'\n' + suffix
                self.agents.write_bytes(original)
                before = self.snapshot()
                self.run_install('--check', code=1)
                self.assertEqual(before, self.snapshot())
                self.run_install()
                self.run_install('--check')
                result = self.agents.read_bytes()
                block = result.split(START, 1)[1].split(END, 1)[0]
                self.assertEqual([line for line in block.splitlines()
                                  if line.startswith('Caldea 버전:'.encode())], [expected])
                self.assertTrue(result.startswith(prefix))
                self.assertTrue(result.endswith(suffix))
                self.assertIn(original, [path.read_bytes()
                                        for path in self.project.glob('AGENTS.md.bak-*')])

    def test_upgrade_declares_selected_package_not_previous_version(self):
        self.run_install()
        previous_agents = self.agents.read_bytes()
        package = self.package_copy('next-version')
        current = (ROOT / 'VERSION').read_text().strip()
        selected = '0.10.0'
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
                          if line.startswith('Caldea 버전:'.encode())],
                         [('Caldea 버전: ' + selected).encode()])
        self.assertIn(previous_agents, [path.read_bytes()
                                       for path in self.project.glob('AGENTS.md.bak-*')])
        before = self.snapshot()
        self.run_install(package=package)
        self.assertEqual(before, self.snapshot())

    def test_upgrade_retires_only_owned_files_and_keeps_update_destination(self):
        previous = self.seed_legacy()
        self.agents.write_bytes(b'user prefix\n' + START + b'\nprior\n' + END + b'\nuser suffix\n')
        before = self.snapshot()
        result = self.run_install('--check', code=1)
        self.assertIn('LEGACY_MANAGED:', result.stdout)
        self.assertEqual(before, self.snapshot())
        self.run_install()
        for path, original in previous.items():
            if path == self.update:
                self.assertTrue(path.is_file())
                self.assertNotEqual(path.read_bytes(), original)
            else:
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
        self.update.write_bytes(b'user-owned update\n' + OWNER + b'\n')
        self.assert_preflight_refused()
        self.assertFalse(self.skill.exists())
        self.assertFalse(self.agents.exists())
        for path, content in previous.items():
            if path != self.update:
                self.assertEqual(path.read_bytes(), content)

    def test_marker_injection_cannot_adopt_destination(self):
        self.skill.parent.mkdir(parents=True)
        content = (ROOT / 'skills/run/SKILL.md').read_bytes()
        self.skill.write_bytes(content)  # canonical name is not the portable destination name
        self.assert_preflight_refused()
        self.skill.write_bytes(b'---\nname: caldea-run\n---\n' + OWNER + b'\n')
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
        (self.skills / 'caldea-run').symlink_to(actual, target_is_directory=True)
        self.assert_preflight_refused()
        (self.skills / 'caldea-run').unlink()
        (self.project / '.caldea-install.lock').symlink_to(actual, target_is_directory=True)
        self.assert_preflight_refused()
        self.assertEqual(list(actual.iterdir()), [])

    def test_malformed_markers_fail_before_any_write(self):
        cases = [START, END, END + b'\n' + START,
                 START + b'\nx\n' + END + b'\n' + START + b'\ny\n' + END,
                 b'inline ' + START + b'\nx\n' + END]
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
                         {'caldea-' + name for name in NAMES})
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
                    dict(CATALOG, legacy={'milestone-loop': '../escape'})]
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

    def test_removed_and_replaced_files_rollback_after_late_write_failure(self):
        previous = self.seed_legacy()
        original_agents = b'user AGENTS\r\nexact previous bytes'
        self.agents.write_bytes(original_agents)
        # Fault injection at the actual final replacement exercises transaction rollback,
        # including retired discovery files, without relying on host permission behavior.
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
        for path, content in previous.items():
            self.assertEqual(path.read_bytes(), content)
            backups = [p for p in path.parent.glob(path.name + '.bak-*')
                       if p.name != 'SKILL.md.bak-existing']
            self.assertEqual([p.read_bytes() for p in backups], [content])
        self.assertEqual(self.agents.read_bytes(), original_agents)
        self.assertFalse(self.skill.exists())
        self.assertFalse(self.respond.exists())
        self.assertFalse((self.project / '.caldea-install.lock').exists())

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
                                           'stdout': other.stdout, 'stderr': other.stderr}))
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
        self.assertIn('.caldea-install.lock', other['stderr'])
        self.assertFalse((other_project / 'AGENTS.md').exists())
        self.assertFalse((self.skills / '.caldea-install.lock').exists())
        self.run_install(project=other_project)
        self.run_install('--check', project=other_project)


if __name__ == '__main__':
    unittest.main(verbosity=2)
