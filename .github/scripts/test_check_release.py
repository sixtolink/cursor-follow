"""Exercise the pre-publish checks without a network, signing key or real release."""
import hashlib
import io
from pathlib import Path
import plistlib
import stat
import tarfile
import tempfile
import unittest
import zipfile

from check_release import check_files, check_metadata

TAG = 'v1.2.3'
WIN = 'MeowFollow-v1.2.3-win-x64.zip'
LINUX = 'MeowFollow-v1.2.3-linux-x64.tar.gz'
MAC = 'MeowFollow-v1.2.3-macos-universal.zip'
SKIN = 'Xiaoyugan-cursors-v1.2.3.zip'
RELEASES = 'https://github.com/sixtolink/cursor-follow/releases'
DOCS = dict.fromkeys(('README.md', 'README.en.md', 'SOUNDS.md', 'LICENSE'), b'doc')


class ReleaseChecks(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.write_zip(WIN, {**DOCS, 'MeowFollow.exe': b'MZ'})
        self.write_linux(0o755)
        self.write_mac('1.2.3')
        self.skin = {p.name: p.read_bytes() for p in
                     (Path(__file__).resolve().parents[2] / 'cursors').glob('*') if p.is_file()}
        self.write_zip(SKIN, self.skin)
        self.write_sums()

    def write_zip(self, package, entries):
        with zipfile.ZipFile(self.root / package, 'w') as archive:
            for name, data in entries.items():
                entry = zipfile.ZipInfo(name)
                entry.external_attr = (stat.S_IFREG | 0o755) << 16
                archive.writestr(entry, data)

    def write_linux(self, mode):
        with tarfile.open(self.root / LINUX, 'w:gz') as archive:
            for name, data in {**DOCS, 'MeowFollow': b'\x7fELF'}.items():
                entry = tarfile.TarInfo(name)
                entry.size, entry.mode = len(data), mode
                archive.addfile(entry, io.BytesIO(data))

    def write_mac(self, version):
        root = 'MeowFollow.app/Contents/'
        self.write_zip(MAC, {
            root + 'MacOS/MeowFollow': b'executable',
            root + 'Info.plist': plistlib.dumps(dict(CFBundleVersion=version,
                CFBundleShortVersionString=version, CFBundleExecutable='MeowFollow')),
            root + '_CodeSignature/CodeResources': b'resources',
            root + 'Resources/SOUNDS.md': b'sounds',
        })

    def write_sums(self):
        lines = [f'{hashlib.sha256((self.root / p).read_bytes()).hexdigest()}  {p}\n'
                 for p in (WIN, LINUX, MAC, SKIN)]
        (self.root / 'SHA256SUMS').write_bytes(''.join(lines).encode('ascii'))

    def test_exact_set_and_digest(self):
        check_files(TAG, self.root)
        with self.assertRaises(ValueError):
            check_files('v1.2.4', self.root)
        for tag in ('v01.2.3', 'v1.2.3-rc', 'latest', 'v1000000000.0.0', 'v1.２.3'):
            with self.subTest(tag=tag), self.assertRaisesRegex(ValueError, 'stable tag'):
                check_files(tag, self.root)
        sums = self.root / 'SHA256SUMS'
        original = sums.read_bytes()
        for data in (original * 2, original.replace(SKIN.encode(), WIN.encode()),
                     original.replace(b'\n', b'\r\n'), original.rstrip()):
            sums.write_bytes(data)
            with self.assertRaises(ValueError):
                check_files(TAG, self.root)
        sums.write_bytes(original)
        (self.root / SKIN).write_bytes(b'changed')
        with self.assertRaises(ValueError):
            check_files(TAG, self.root)

    def test_invalid_packages_even_with_matching_hashes(self):
        with (self.root / SKIN).open('wb') as file:
            file.truncate(256 * 1024 * 1024)
        with self.assertRaisesRegex(ValueError, 'total size'):
            check_files(TAG, self.root)
        self.write_zip(SKIN, self.skin)
        with (self.root / WIN).open('wb') as file:
            file.truncate(32 * 1024 * 1024 + 1)
        self.write_sums()
        with self.assertRaisesRegex(ValueError, 'size'):
            check_files(TAG, self.root)
        self.write_zip(WIN, {**DOCS, 'MeowFollow.exe': b''})
        self.write_sums()
        with self.assertRaises(ValueError):
            check_files(TAG, self.root)
        self.write_zip(WIN, {**DOCS, 'MeowFollow.exe': b'MZ'})
        self.write_linux(0o644)
        self.write_sums()
        with self.assertRaises(ValueError):
            check_files(TAG, self.root)
        self.write_linux(0o755)
        self.write_mac('1.2.2')
        self.write_sums()
        with self.assertRaises(ValueError):
            check_files(TAG, self.root)

    def test_incomplete_or_stale_cursors(self):
        for name in ('arrow.ani', '安装.bat', 'uninstall.ps1'):
            self.write_zip(SKIN, {k: v for k, v in self.skin.items() if k != name})
            self.write_sums()
            with self.subTest(name=name), self.assertRaises(ValueError):
                check_files(TAG, self.root)
        self.write_zip(SKIN, {**self.skin, 'wait.ani': b'different cursor'})
        self.write_sums()
        with self.assertRaises(ValueError):
            check_files(TAG, self.root)

    def test_github_draft_and_published_release(self):
        assets = [dict(name=p.name, size=p.stat().st_size, state='uploaded',
                       digest='sha256:' + hashlib.sha256(p.read_bytes()).hexdigest(),
                       browser_download_url=f'{RELEASES}/download/{TAG}/{p.name}')
                  for p in self.root.iterdir()]
        draft = dict(tag_name=TAG, draft=True, prerelease=False, assets=assets)
        files = check_files(TAG, self.root)
        check_metadata(TAG, files, draft, True)
        for change in (dict(tag_name='v1.2.4'), dict(draft=False), dict(prerelease=True),
                       dict(assets=assets[:-1]), dict(assets=assets + [assets[0]])):
            with self.assertRaises(ValueError):
                check_metadata(TAG, files, {**draft, **change}, True)
        for asset in assets:
            with self.subTest(name=asset['name']), self.assertRaises(ValueError):
                check_metadata(TAG, files, {**draft, 'assets': [
                    dict(a, digest='sha256:' + '0' * 64) if a == asset else a for a in assets]}, True)
        public = dict(draft, draft=False, html_url=f'{RELEASES}/tag/{TAG}')
        check_metadata(TAG, files, public, False)
        with self.assertRaises(ValueError):
            check_metadata(TAG, files, dict(public, html_url=f'{RELEASES}/latest'), False)
        assets[0]['browser_download_url'] = f'{RELEASES}/latest/download/{assets[0]["name"]}'
        with self.assertRaises(ValueError):
            check_metadata(TAG, files, public, False)
