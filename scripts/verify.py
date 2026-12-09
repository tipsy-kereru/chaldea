#!/usr/bin/env python3
"""Verify Chaldea package, links, and seeded-source preservation using the standard library."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[1]
DELIVERABLES = [
    'README.md', 'docs/00-research.md', 'docs/ROADMAP.md',
    'docs/install.md', 'docs/workflow.md', 'templates/AGENTS.md',
    'skills/catalog.json', 'skills/respond/LICENSE', 'install.sh', 'docs/agent-guide.md',
]
# README's agent index must link each of these; link existence is checked below.
README_INDEX = [
    'AGENTS.md', 'docs/agent-guide.md', 'skills/catalog.json', 'skills/run/SKILL.md',
    'skills/route/SKILL.md', 'docs/workflow.md', 'docs/install.md', 'docs/DECISIONS.md',
    'docs/ROADMAP.md', 'CHANGELOG.md', 'templates/AGENTS.md',
]


def prose(text):
    return re.sub(r'(?ms)^(`{3,}|~{3,})[^\n]*\n.*?^\1[^\n]*$', '', text)


def anchors(text):
    result, counts = set(), {}
    for line in text.splitlines():
        match = re.match(r'^#{1,6}\s+(.+)', line)
        if match:
            value = re.sub(r'<[^>]+>', '', match[1]).strip().lower()
            value = re.sub(r'[^\w\-\s]', '', value).replace(' ', '-')
            suffix = counts.get(value, 0)
            counts[value] = suffix + 1
            result.add(value if not suffix else f'{value}-{suffix}')
    result.update(re.findall(r'(?:id|name)=["\']([^"\']+)', text))
    return result


def links(text):
    text = prose(text)
    # Example links inside inline code are not rendered Markdown links.
    text = re.sub(r'`[^`\n]+`', '', text)
    inline = re.findall(r'!?\[[^\]\n]*\]\((<[^>]+>|[^\s)]+)(?:\s+["\'][^\n]*?["\'])?\)', text)
    definitions = dict(re.findall(r'^\s*\[([^\]]+)\]:\s*(\S+)', text, re.M))
    targets = inline + list(definitions.values())
    for label, key in re.findall(r'\[([^\]\n]+)\]\[([^\]\n]*)\]', text):
        actual = key or label
        if actual not in definitions:
            raise ValueError(f'Undefined reference link: {actual}')
    return [target.strip('<>') for target in targets]


def check_links(path, base=None):
    count = 0
    for target in links(path.read_text(encoding='utf-8')):
        parsed = urlsplit(target)
        if parsed.scheme or parsed.netloc:
            continue
        if parsed.path.startswith('/'):
            raise ValueError(f'Absolute filesystem link in distribution docs: {path}: {target}')
        destination = ((base or path.parent) / unquote(parsed.path)).resolve() if parsed.path else path
        if not destination.exists():
            raise ValueError(f'Broken relative link: {path.relative_to(ROOT)} -> {target}')
        if parsed.fragment and destination.suffix == '.md':
            if unquote(parsed.fragment) not in anchors(destination.read_text(encoding='utf-8')):
                raise ValueError(f'Broken anchor: {path.relative_to(ROOT)} -> {target}')
        count += 1
    return count


# Must match POST_LEGACY_SKILLS in install.sh: skills added after 0.4.0 have no caldea-<name> input.
POST_LEGACY_SKILLS = {'discover', 'harness', 'optimize'}

# D021 prose budgets. Every always-loaded or harness-listed byte must earn its place; raise a
# ceiling only with a recorded decision, never to make a growing text pass.
MANAGED_START, MANAGED_END = '<!-- chaldea:start -->', '<!-- chaldea:end -->'
# UTF-8 bytes from the start marker through the end marker, inclusive.
MANAGED_BLOCK_MAX_BYTES = 4500
# Representative installed skill root for rendering the installer block; the real tests also
# measure blocks emitted for long temporary paths.
INSTALL_SKILL_ROOT_SAMPLE = '/home/representative-user/.agents/skills/chaldea-root'
# Frontmatter description length in characters (harnesses list it before the body loads).
DESCRIPTION_MAX_CHARS = 256
DESCRIPTION_LIMITS = {
    # D020: omp 19.4.0 shows only <= 100 characters verbatim; longer text is replaced by a summary.
    'investigate': 100,
    # D019: the Deft ordering clause was tuned through three review rounds; it may not grow.
    'plan': 360,
}
# Skill body budgets in UTF-8 bytes: entry/coordinator skills and focused leaves.
CORE_SKILLS = {'run', 'route', 'init', 'context', 'discover', 'update'}
CORE_SKILL_MAX_BYTES = 28672
LEAF_SKILL_MAX_BYTES = 8192
# D024 and D026 each added one leaf skill, so the total rose by one leaf ceiling each time
# (163840 + 8192 + 8192).
SKILLS_TOTAL_MAX_BYTES = 180224


def managed_block_bytes(text, label):
    """Return the UTF-8 size of the single managed block, or raise ValueError."""
    if text.count(MANAGED_START) != 1 or text.count(MANAGED_END) != 1:
        raise ValueError(f'{label}: exactly one Chaldea managed block is required')
    start, end_pos = text.index(MANAGED_START), text.index(MANAGED_END)
    if end_pos < start:
        raise ValueError(f'{label}: managed markers are out of order')
    end = end_pos + len(MANAGED_END)
    size = len(text[start:end].encode('utf-8'))
    if size > MANAGED_BLOCK_MAX_BYTES:
        raise ValueError(f'{label}: managed block is {size} UTF-8 bytes; ceiling is '
                         f'{MANAGED_BLOCK_MAX_BYTES} (D021). Move detail to the canonical leaf skill.')
    return size


def installer_block(install_text, version, skill_root=INSTALL_SKILL_ROOT_SAMPLE):
    """Render install.sh's managed snippet the way the installer does."""
    match = re.search(r"^snippet = '''(.*?)'''$", install_text, re.S | re.M)
    if not match:
        raise ValueError('install.sh: managed snippet literal not found')
    return match[1].replace('{version}', version).replace(
        '{skill_root}', json.dumps(skill_root, ensure_ascii=False))


def check_description(name, description):
    limit = DESCRIPTION_LIMITS.get(name, DESCRIPTION_MAX_CHARS)
    if len(description) > limit:
        raise ValueError(f'{name}: description is {len(description)} characters; ceiling is {limit} (D021)')
    return len(description)


def check_skill_size(name, size):
    limit = CORE_SKILL_MAX_BYTES if name in CORE_SKILLS else LEAF_SKILL_MAX_BYTES
    if size > limit:
        raise ValueError(f'{name}: SKILL.md is {size} UTF-8 bytes; ceiling is {limit} (D021)')
    return size


def meta_lints(root, names):
    """Return D021 prose-budget errors for a package root; an empty list means PASS."""
    errors = []
    try:
        version = (root / 'VERSION').read_text(encoding='utf-8').strip()
    except OSError as error:
        return [f'D021 prose budgets need VERSION: {error}']
    checks = [
        lambda: managed_block_bytes((root / 'AGENTS.md').read_text(encoding='utf-8'), 'AGENTS.md'),
        lambda: managed_block_bytes(installer_block(
            (root / 'install.sh').read_text(encoding='utf-8'), version), 'install.sh snippet'),
    ]
    for check in checks:
        try:
            check()
        except (OSError, ValueError) as error:
            errors.append(str(error))
    total = 0
    for name in names:
        try:
            raw = (root / 'skills' / name / 'SKILL.md').read_bytes()
        except OSError as error:
            errors.append(str(error))
            continue
        total += len(raw)
        try:
            check_skill_size(name, len(raw))
        except ValueError as error:
            errors.append(str(error))
        try:
            front = re.match(
                r'\A---\nname: [a-z0-9-]+\ndescription: ("[^\n]+")\n',
                raw.decode('utf-8'),
            )
            if not front:
                raise ValueError(f'{name}: description line is missing')
            check_description(name, json.loads(front[1]))
        except ValueError as error:
            errors.append(str(error))
    if total > SKILLS_TOTAL_MAX_BYTES:
        errors.append(f'All skills total {total} UTF-8 bytes; ceiling is {SKILLS_TOTAL_MAX_BYTES} (D021)')
    return errors


# D022: the Lean model records the hash of the workflow stateDiagram it formalizes.
WORKFLOW_DOC = 'docs/workflow.md'
FORMAL_MODEL = 'formal/ChaldeaFormal/Run.lean'


def workflow_diagram_sha256(text):
    """Return the SHA-256 of the single mermaid stateDiagram-v2 body in the workflow manual."""
    blocks = re.findall(r'(?ms)^```mermaid\n(stateDiagram-v2\n.*?)^```$', text)
    if len(blocks) != 1:
        raise ValueError(f'{WORKFLOW_DOC}: exactly one mermaid stateDiagram-v2 block is required (D022)')
    return hashlib.sha256(blocks[0].encode('utf-8')).hexdigest()


def check_formal_sync(root):
    """Raise ValueError unless the Lean model records the current workflow diagram hash."""
    digest = workflow_diagram_sha256((root / WORKFLOW_DOC).read_text(encoding='utf-8'))
    recorded = re.findall(r'workflow-diagram-sha256: ([0-9a-f]{64})',
                          (root / FORMAL_MODEL).read_text(encoding='utf-8'))
    if recorded != [digest]:
        raise ValueError(f'{FORMAL_MODEL} records {recorded or "no"} workflow-diagram-sha256, but the '
                         f'{WORKFLOW_DOC} stateDiagram is {digest}. Update the model, its theorems '
                         'and the recorded hash together (D022).')
    return digest


def skill_catalog():
    data = json.loads((ROOT / 'skills/catalog.json').read_text(encoding='utf-8'))
    if not isinstance(data, dict) or set(data) != {'skills', 'legacy'}:
        raise ValueError('Catalog must contain only the unversioned skills and legacy mappings.')
    names = data['skills']
    if (not isinstance(names, list) or len(names) != 22 or
            any(not isinstance(name, str) or not re.fullmatch(r'[a-z][a-z0-9-]*', name)
                for name in names) or len(set(names)) != len(names)):
        raise ValueError('Catalog must contain twenty-two unique, safe canonical skill names.')
    legacy = {'milestone-loop': 'run', 'i-have-adhd': 'respond',
              **{'caldea-' + name: name for name in names if name not in POST_LEGACY_SKILLS}}
    if (data['legacy'] != legacy
            or not {'run', 'route', 'init', 'respond', 'update'} <= set(names)):
        raise ValueError('Catalog legacy mappings or required entry points do not match.')
    return names


def check_skills(names, version):
    actual = {path.parent.name for path in (ROOT / 'skills').glob('*/SKILL.md')}
    if actual != set(names):
        raise ValueError(f'Canonical source skill inventory mismatch: {sorted(actual ^ set(names))}')
    for name in names:
        source = ROOT / 'skills' / name / 'SKILL.md'
        raw = source.read_bytes()
        skill = raw.decode('utf-8')
        front = re.match(
            r'\A---\nname: ([a-z0-9-]+)\ndescription: ("[^\n]+")\n'
            r'metadata: (\{[^\n]+\})\n---\n'
            r'<!-- chaldea:managed-skill:v1 -->\n', skill)
        if not front or front[1] != name:
            raise ValueError(f'{name}: exact frontmatter or managed owner marker is missing')
        description, metadata = json.loads(front[2]), json.loads(front[3])
        if not isinstance(description, str) or not description.strip():
            raise ValueError(f'{name}: description must be a nonempty JSON-compatible string')
        if metadata != {'version': version}:
            raise ValueError(f'{name}: metadata.version does not match VERSION')
        if skill.count('<!-- chaldea:managed-skill:v1 -->') != 1:
            raise ValueError(f'{name}: duplicate managed owner marker')
        # Portable installs carry only sibling skills and respond/LICENSE, not package docs.
        for target in links(skill):
            parsed = urlsplit(target)
            if parsed.scheme or parsed.netloc or not parsed.path:
                continue
            destination = (source.parent / unquote(parsed.path)).resolve()
            if destination == (ROOT / 'skills/respond/LICENSE').resolve():
                continue
            if destination not in {(ROOT / 'skills' / item / 'SKILL.md').resolve() for item in names}:
                raise ValueError(f'{name}: relative link unavailable in portable installation: {target}')
    for directory in ('.claude-plugin', '.cursor-plugin'):
        manifest = json.loads((ROOT / directory / 'plugin.json').read_text(encoding='utf-8'))
        if (manifest.get('name') != 'chal' or manifest.get('version') != version or
                manifest.get('skills') != './skills/' or
                manifest.get('repository') != 'https://github.com/tipsy-kereru/chaldea'):
            raise ValueError(f'{directory}/plugin.json: name/version/skills/repository mismatch')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source-links', action='store_true', help='Also check seeded links against their original source locations')
    parser.add_argument('--base', default='d5538a3', help='Committed whitespace-check baseline revision (default: d5538a3)')
    args = parser.parse_args()
    errors = []
    try:
        names = skill_catalog()
    except (OSError, ValueError, TypeError) as error:
        names = []
        errors.append(str(error))
    deliverables = DELIVERABLES + [f'skills/{name}/SKILL.md' for name in names]
    for name in deliverables:
        path = ROOT / name
        if not path.is_file() or len(path.read_text(encoding='utf-8').strip()) < 100:
            errors.append(f'Missing deliverable or fewer than 100 characters: {name}')
    indexed = {urlsplit(target).path for target in links((ROOT / 'README.md').read_text(encoding='utf-8'))}
    errors += [f'README agent index is missing a link to {name}' for name in README_INDEX if name not in indexed]
    manifest = json.loads((ROOT / 'scripts/source-manifest.json').read_text())
    for item in manifest['seeded']:
        path = ROOT / item['path']
        if not path.is_file() or hashlib.sha256(path.read_bytes()).hexdigest() != item['sha256']:
            errors.append(f'Seeded source changed: {item["path"]}')
    count = 0
    for path in sorted(ROOT.rglob('*.md')):
        # temp/ is user-supplied historical research, not package docs or seeded sources.
        # Its historical links are deliberately retained; seeded hashes below stay mandatory.
        if '.git' in path.parts or path.relative_to(ROOT).parts[0] in {'references', 'temp'}:
            continue
        try:
            count += check_links(path)
        except ValueError as error:
            errors.append(str(error))
    # Frontmatter values remain JSON-compatible and readable with the standard library.
    try:
        version = (ROOT / 'VERSION').read_text(encoding='utf-8').strip()
        if not re.fullmatch(r'(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)', version):
            raise ValueError('Package VERSION is not a valid numeric SemVer release')
        check_skills(names, version)
    except (OSError, ValueError, TypeError, AttributeError) as error:
        errors.append(str(error))
    errors += meta_lints(ROOT, names)
    try:
        check_formal_sync(ROOT)
    except (OSError, ValueError) as error:
        errors.append(str(error))
    if subprocess.run(['bash', '-n', str(ROOT / 'install.sh')], cwd=ROOT).returncode:
        errors.append('bash -n failed')
    if subprocess.run(['git', 'diff', '--check'], cwd=ROOT).returncode:
        errors.append('git diff --check failed')
    base = subprocess.run(
        ['git', 'rev-parse', '--verify', '--end-of-options', f'{args.base}^{{commit}}'],
        cwd=ROOT, capture_output=True, text=True,
    )
    if base.returncode:
        errors.append(f'Invalid baseline revision: {args.base}')
    elif subprocess.run(['git', 'diff', f'{base.stdout.strip()}..HEAD', '--check', '--'], cwd=ROOT).returncode:
        errors.append(f'git diff {args.base}..HEAD --check failed')
    source_count = 0
    if args.source_links:
        for item in manifest['seeded']:
            if item.get('original_path'):
                original = Path(item['original_path'])
                if not original.is_file():
                    errors.append(f'Original source path unavailable: {original}')
                    continue
                try:
                    source_count += check_links(ROOT / item['path'], base=original.parent)
                except ValueError as error:
                    errors.append(str(error))
        # Confirm that the recorded local reference sources still have the same bytes.
        for item in manifest['local_sources']:
            path = Path(item['path'])
            if not path.is_file() or hashlib.sha256(path.read_bytes()).hexdigest() != item['sha256']:
                errors.append(f'Local source missing or changed: {path}')
    for error in errors:
        print('FAIL:', error)
    if errors:
        return 1
    print(f'PASS: {len(deliverables)} required deliverables (at least 100 characters), {count} package relative links, {len(names)} skill inventory/frontmatter/version/portable links, plugin manifests, D021 prose budgets, D022 formal-model diagram sync, Bash syntax, diff whitespace, seeded SHA-256')
    print('User-supplied temp/ history is excluded from distribution-link checks; seeded references/ hashes remain mandatory.')
    if args.source_links:
        print(f'PASS: {source_count} links relative to original seeded locations; nine recorded local-source hashes match')
    else:
        print('Original seeded-source links require the separate --source-links check (D001).')
    return 0


if __name__ == '__main__':
    sys.exit(main())
