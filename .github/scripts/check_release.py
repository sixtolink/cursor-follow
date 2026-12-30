"""Check a MeowFollow distribution before upload and against GitHub REST release JSON."""
import argparse
import hashlib
import json
from pathlib import Path
import plistlib
import re
import stat
import tarfile
import zipfile

RELEASES = 'https://github.com/sixtolink/cursor-follow/releases'
CURSORS = Path(__file__).resolve().parents[2] / 'cursors'
DOCS = {'README.md', 'README.en.md', 'LICENSE', 'SOUNDS.md'}
APP = 'MeowFollow.app/Contents/'
VERSION_PART = r'(?:0|[1-9][0-9]{0,8})'


def check_zip(archive, expected):
    files = set()
    for item in archive.infolist():
        name = item.filename
        kind = stat.S_IFMT(item.external_attr >> 16)
        if item.is_dir() and kind in (0, stat.S_IFDIR) and any(f.startswith(name) for f in expected):
            continue
        if (name in files or name not in expected or kind not in (0, stat.S_IFREG)
                or not item.file_size or name != item.orig_filename):
            raise ValueError(f'Invalid ZIP entry: {name}')
        files.add(name)
    if files != expected or archive.testzip() is not None:
        raise ValueError(f'Incomplete or corrupt ZIP: {archive.filename}')


def check_archives(tag, win, linux, mac, skin):
    with zipfile.ZipFile(win) as archive:
        check_zip(archive, DOCS | {'MeowFollow.exe'})
    with tarfile.open(linux, 'r:gz') as archive:
        entries = archive.getmembers()
        if (sorted(e.name for e in entries) != sorted(DOCS | {'MeowFollow'})
                or any(not e.isfile() or not e.size for e in entries)
                or not archive.getmember('MeowFollow').mode & stat.S_IXUSR):
            raise ValueError('Incomplete Linux archive or non-executable MeowFollow')
    with zipfile.ZipFile(mac) as archive:
        check_zip(archive, {APP + f for f in ('MacOS/MeowFollow', 'Info.plist',
                                             '_CodeSignature/CodeResources', 'Resources/SOUNDS.md')})
        info = plistlib.loads(archive.read(APP + 'Info.plist'))
        if (info.get('CFBundleExecutable') != 'MeowFollow'
                or info.get('CFBundleShortVersionString') != tag[1:]
                or info.get('CFBundleVersion') != tag[1:]
                or not (archive.getinfo(APP + 'MacOS/MeowFollow').external_attr >> 16) & stat.S_IXUSR):
            raise ValueError(f'Invalid macOS bundle for {tag}')
    with zipfile.ZipFile(skin) as archive:
        roles = {p.name for p in CURSORS.glob('*.ani')}
        if len(roles) != 17:
            raise ValueError('Expected 17 animated cursors')
        scripts = {'安装.bat', '卸载.bat', 'install.ps1', 'uninstall.ps1', 'skin.ps1'}
        check_zip(archive, roles | scripts | {'README.md', 'preview.png', 'ani.py', 'gen_skin.py', 'test_skin.py'})
        for name in roles | scripts:
            actual, source = archive.read(name), (CURSORS / name).read_bytes()
            if name in scripts:  # git archive uses core.autocrlf=true for the Windows package.
                actual, source = (s.replace(b'\r\n', b'\n') for s in (actual, source))
            if actual != source:
                raise ValueError(f'Cursor package differs from source: {name}')


def check_files(tag, root):
    if not re.fullmatch(rf'v{VERSION_PART}\.{VERSION_PART}\.{VERSION_PART}', tag):
        raise ValueError(f'Invalid stable tag: {tag}')
    packages = [f'MeowFollow-{tag}-{suffix}' for suffix in
                ('win-x64.zip', 'linux-x64.tar.gz', 'macos-universal.zip')]
    packages.append(f'Xiaoyugan-cursors-{tag}.zip')
    paths = list(root.iterdir())
    if {p.name for p in paths} != {*packages, 'SHA256SUMS'}:
        raise ValueError(f'Expected four packages for {tag} and SHA256SUMS')
    if sum(p.lstat().st_size for p in paths) > 256 * 1024 * 1024:
        raise ValueError('Release exceeds the total size limit')
    files = {}
    for path in paths:
        size = path.lstat().st_size
        if (path.is_symlink() or not path.is_file() or not size
                or path.name == 'SHA256SUMS' and size > 4096
                or path.name.startswith('MeowFollow-') and size > 32 * 1024 * 1024):
            raise ValueError(f'Invalid file type or size: {path.name}')
        with path.open('rb') as stream:
            files[path.name] = size, hashlib.file_digest(stream, 'sha256').hexdigest()
    expected = [f'{files[name][1]}  {name}\n'.encode('ascii') for name in packages]
    if sorted((root / 'SHA256SUMS').read_bytes().splitlines(keepends=True)) != sorted(expected):
        raise ValueError('SHA256SUMS differs from the four packages')
    check_archives(tag, *(root / name for name in packages))
    return files


def check_metadata(tag, files, release, draft):
    if (release['tag_name'] != tag or release['draft'] is not draft or release['prerelease'] is not False
            or not draft and release['html_url'] != f'{RELEASES}/tag/{tag}'):
        raise ValueError(f'Unexpected release tag, URL or state for {tag}')
    if sorted(a['name'] for a in release['assets']) != sorted(files):
        raise ValueError('GitHub attachment list differs from local files')
    for asset in release['assets']:
        name = asset['name']
        size, digest = files[name]
        if (asset['state'] != 'uploaded' or asset['size'] != size or asset.get('digest') != 'sha256:' + digest
                or not draft and asset['browser_download_url'] != f'{RELEASES}/download/{tag}/{name}'):
            raise ValueError(f'GitHub asset mismatch: {name}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('tag')
    parser.add_argument('directory', type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--draft', type=Path)
    mode.add_argument('--release', type=Path)
    args = parser.parse_args()
    checked = check_files(args.tag, args.directory)
    metadata = args.draft or args.release
    if metadata:
        check_metadata(args.tag, checked, json.loads(metadata.read_bytes()), bool(args.draft))
    print(f'Checked four archives and SHA256SUMS for {args.tag}')
