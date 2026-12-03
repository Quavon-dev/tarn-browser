#!/usr/bin/env python3
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
import hashlib
import http.client
import importlib.util
import io
import json
from pathlib import Path
import subprocess
import tempfile
import sys
import unittest
from unittest.mock import patch
import urllib.error
import zipfile

sys.dont_write_bytecode = True

spec = importlib.util.spec_from_file_location('mobile_store', Path(__file__).with_name('mobile-store.py'))
store = importlib.util.module_from_spec(spec)
spec.loader.exec_module(store)


class VerificationTests(unittest.TestCase):
    def setUp(self):
        runs = patch.object(store, 'active_store_runs', return_value=[])
        runs.start()
        self.addCleanup(runs.stop)

    def test_tag_rejects_nightly_and_injection(self):
        for tag in ('nightly', 'v1.2.3-beta', '../v1.2.3', 'v1.2.3\n', '-v1.2.3'):
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                store.validate_tag(tag)
        store.validate_tag('v1.2.3')

    def test_checksum_rejects_missing_duplicate_and_paths(self):
        digest = hashlib.sha256(b'build').hexdigest()
        for sums in ('', f'{digest}  ../app.zip\n', f'{digest}  ./app.zip\n{digest}  ./app.zip\n'):
            with self.subTest(sums=sums), self.assertRaises(ValueError):
                store.checksum(sums, 'app.zip', b'build')
        store.checksum(f'{digest}  ./app.zip\n', 'app.zip', b'build')
        with self.assertRaises(ValueError):
            store.checksum(f'{digest}  ./app.zip\n', 'app.zip', b'tampered')

    def test_predicate_binds_commit_and_tag(self):
        def result(commit, tag):
            return [{'verificationResult': {'statement': {'predicateType': store.PREDICATE, 'predicate': {'commit': commit, 'tag': tag}}}}]
        store.check_predicate(result('a' * 40, 'v1.2.3'), 'a' * 40, 'v1.2.3')
        for commit, tag in [('b' * 40, 'v1.2.3'), ('a' * 40, 'v9.9.9')]:
            with self.assertRaises(ValueError):
                store.check_predicate(result(commit, tag), 'a' * 40, 'v1.2.3')
        with self.assertRaises(ValueError):
            store.check_predicate([], 'a' * 40, 'v1.2.3')

    def test_archive_rejects_traversal_symlink_and_nested_code(self):
        for name, mode in [('Tarn.app/../../escape', 0), ('Other.app/Tarn', 0),
                           ('Tarn.app/link', 0o120777), ('Tarn.app/Frameworks/Evil.framework/Evil', 0)]:
            with self.subTest(name=name), tempfile.TemporaryDirectory() as folder:
                archive = Path(folder) / 'app.zip'
                with zipfile.ZipFile(archive, 'w') as output:
                    entry = zipfile.ZipInfo(name)
                    entry.external_attr = mode << 16
                    output.writestr(entry, b'untrusted')
                with self.assertRaises(ValueError):
                    store.extract_ios(archive, Path(folder) / 'payload')

    def test_archive_extraction_budget_and_valid_profile(self):
        now = store.datetime.datetime.now(store.datetime.timezone.utc).replace(tzinfo=None)
        profile = {'TeamIdentifier': [store.TEAM], 'ExpirationDate': now + store.datetime.timedelta(days=1),
                   'DeveloperCertificates': [b'synthetic certificate'],
                   'Entitlements': {'application-identifier': f'{store.TEAM}.{store.PACKAGE}',
                                    'com.apple.developer.team-identifier': store.TEAM}}
        info = {'CFBundleIdentifier': store.PACKAGE, 'CFBundleExecutable': 'Tarn',
                'CFBundleShortVersionString': '1.2.3', 'CFBundleVersion': '1020300000',
                'UIRequiredDeviceCapabilities': ['arm64']}
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            archive = root / 'app.zip'
            profile_path = root / 'profile.plist'
            profile_path.write_bytes(store.plistlib.dumps(profile))
            with zipfile.ZipFile(archive, 'w') as output:
                output.writestr('Tarn.app/Info.plist', store.plistlib.dumps(info))
                output.writestr('Tarn.app/Tarn', b'synthetic executable')
            destination = root / 'Payload'
            store.prepare_ios(archive, profile_path, destination, 'v1.2.3', '1.2.3')
            self.assertEqual((destination / 'Tarn.app/Tarn').stat().st_mode & 0o777, 0o755)
            self.assertEqual(store.plistlib.loads((root / 'entitlements.plist').read_bytes()), profile['Entitlements'])
            self.assertEqual((root / 'profile-certificates.txt').read_text(),
                             store.hashlib.sha1(b'synthetic certificate').hexdigest().upper() + '\n')
            del info['UIRequiredDeviceCapabilities']
            with zipfile.ZipFile(archive, 'w') as output:
                output.writestr('Tarn.app/Info.plist', store.plistlib.dumps(info))
                output.writestr('Tarn.app/Tarn', b'synthetic executable')
            with self.assertRaises(ValueError):
                store.prepare_ios(archive, profile_path, root / 'Missing', 'v1.2.3', '1.2.3')
            oversized = zipfile.ZipInfo('Tarn.app/large')
            oversized.file_size = 1024 ** 3 + 1
            with patch.object(store.zipfile.ZipFile, 'infolist', return_value=[oversized]):
                with self.assertRaises(ValueError):
                    store.extract_ios(archive, root / 'rejected')

    def test_verify_rejects_draft_and_macos_only(self):
        for release in ({'draft': True}, {'draft': False, 'prerelease': False,
                                        'tag_name': 'v1.2.3', 'assets': []}):
            with self.subTest(release=release), patch.dict(store.os.environ, {'GH_REPO': 'Quavon-dev/tarn-browser'}):
                with patch.object(store, 'gh', return_value=store.json.dumps(release)):
                    with self.assertRaises(ValueError):
                        store.verify('v1.2.3', 'ios', Path('never-created'))

    def test_verification_binds_downloads_checksums_and_tag(self):
        tag = 'v1.2.3'
        artifact = f'Tarn-{tag}-ios-unsigned.zip'
        digest = hashlib.sha256(b'build').hexdigest()
        sums = f'{digest}  ./{artifact}\n'.encode()
        release = {'draft': False, 'prerelease': False, 'tag_name': tag,
                   'assets': [{'name': name} for name in ('SHA256SUMS', artifact,
                                                         f'Tarn-{tag}-android-unsigned.aab')]}
        attestation = [{'verificationResult': {'statement': {
            'predicateType': store.PREDICATE, 'predicate': {'commit': 'a' * 40, 'tag': tag}}}}]
        cases = ((False, False, tag, '1.2.2.40'), (True, False, tag, '1.2.2.40'), (False, True, tag, '1.2.2.40'),
                 (False, False, 'v1.3.0', '1.2.2.40'), (False, False, tag, '1.2.3.41'))
        for tampered, moved, highest, built in cases:
            with self.subTest(tampered=tampered, moved=moved, highest=highest, built=built), tempfile.TemporaryDirectory() as folder:
                def fake_gh(*args):
                    if args[0] == 'api':
                        return store.json.dumps(release)
                    if args[:3] == ('release', 'download', store.NIGHTLY):
                        self.assertEqual(args[args.index('--output') + 1], '-')
                        return store.json.dumps({'version': built})
                    if args[:2] == ('release', 'download'):
                        name = args[args.index('--pattern') + 1]
                        destination = Path(args[args.index('--dir') + 1])
                        content = sums if name == 'SHA256SUMS' else (b'changed' if tampered else b'build')
                        (destination / name).write_bytes(content)
                        return ''
                    if args[:2] == ('attestation', 'verify'):
                        self.assertEqual(args[args.index('--source-digest') + 1], 'a' * 40)
                        self.assertIn('--deny-self-hosted-runners', args)
                        identity_flags = {'--cert-identity', '--cert-identity-regex',
                                          '--signer-repo', '--signer-workflow'}
                        self.assertEqual(identity_flags.intersection(args), {'--cert-identity-regex'})
                        identity = args[args.index('--cert-identity-regex') + 1]
                        prefix = 'https://github.com/Quavon-dev/tarn-browser/.github/workflows/'
                        for ref in ('main', tag):
                            branch = 'heads/main' if ref == 'main' else f'tags/{tag}'
                            self.assertIsNotNone(store.re.fullmatch(identity, f'{prefix}release.yml@refs/{branch}'))
                        for other in ('release.yml@refs/heads/untrusted', 'evil.yml@refs/heads/main',
                                      'release.yml@refs/tags/v9.9.9'):
                            self.assertIsNone(store.re.fullmatch(identity, prefix + other))

                        return store.json.dumps(attestation)
                    self.fail(f'unexpected gh command: {args}')
                with patch.dict(store.os.environ, {'GH_REPO': 'Quavon-dev/tarn-browser'}):
                    with patch.object(store, 'gh', side_effect=fake_gh), patch.object(store, 'highest_release', return_value=highest):
                        with patch.object(store, 'release_commit', side_effect=['a' * 40, ('b' if moved else 'a') * 40]):
                            if tampered or moved or highest != tag or built.startswith('1.2.3.'):
                                with self.assertRaises(ValueError):
                                    store.verify(tag, 'ios', Path(folder) / 'verified')
                            else:
                                store.verify(tag, 'ios', Path(folder) / 'verified')

    def test_profile_rejects_wrong_team_debug_and_expired(self):
        now = store.datetime.datetime.now(store.datetime.timezone.utc).replace(tzinfo=None)
        valid = {'TeamIdentifier': [store.TEAM],
                 'ExpirationDate': now + store.datetime.timedelta(days=1),
                 'Entitlements': {'application-identifier': f'{store.TEAM}.{store.PACKAGE}',
                                  'com.apple.developer.team-identifier': store.TEAM}}
        variants = [dict(valid, TeamIdentifier=['OTHER']), dict(valid, ExpirationDate=now),
                    dict(valid, ProvisionedDevices=['device']),
                    dict(valid, Entitlements={**valid['Entitlements'], 'get-task-allow': True})]
        for profile in variants:
            with self.subTest(profile=profile), tempfile.TemporaryDirectory() as folder:
                path = Path(folder) / 'profile.plist'
                path.write_bytes(store.plistlib.dumps(profile))
                with self.assertRaises(ValueError):
                    store.prepare_ios(Path('missing.zip'), path, Path(folder) / 'Payload', 'v1.2.3', '1.2.3')

    def test_play_release_goes_to_production_for_review_and_digest_checked(self):
        with tempfile.TemporaryDirectory() as folder, patch.object(store, 'check_release'):
            bundle = Path(folder) / 'app.aab'
            bundle.write_bytes(b'bundle')
            digest = hashlib.sha256(b'bundle').hexdigest()
            responses = [{'id': 'edit'}, {'versionCode': 1020300000, 'sha256': digest}, {}, {}, {}]
            with patch.dict(store.os.environ, {'PLAY_ACCESS_TOKEN': 'synthetic', 'GH_REPO': 'r'}):
                with patch.object(store, 'play_request', side_effect=responses) as api:
                    store.publish_android(bundle, 'v1.2.3', '1.2.3')
            track = api.call_args_list[2]
            self.assertTrue(track.args[1].endswith('/tracks/production'))
            self.assertEqual(track.args[3], {'track': 'production', 'releases': [
                {'name': 'v1.2.3', 'versionCodes': ['1020300000'], 'status': 'completed'}]})
            commit = api.call_args_list[-1]
            self.assertTrue(commit.args[1].endswith(':commit?changesInReviewBehavior=ERROR_IF_IN_REVIEW'))
            self.assertNotIn('changesNotSentForReview', commit.args[1])
            responses = [{'id': 'edit'}, {'versionCode': 5, 'sha256': 'bad'}, {}]
            with patch.dict(store.os.environ, {'PLAY_ACCESS_TOKEN': 'synthetic', 'GH_REPO': 'r'}):
                with patch.object(store, 'play_request', side_effect=responses) as api, self.assertRaises(ValueError):
                    store.publish_android(bundle, 'v1.2.3', '1.2.3')
                self.assertEqual(api.call_args_list[-1].args[0], 'DELETE')

    def test_play_error_names_call_and_reason_without_token(self):
        body = io.BytesIO(b'{"error":{"code":400,"status":"FAILED_PRECONDITION","message":"Bad\\nbundle \\u202e"}}')
        error = urllib.error.HTTPError('https://example.invalid', 400, 'Bad Request', {}, body)
        with patch.object(store.urllib.request, 'urlopen', side_effect=error), self.assertRaises(ValueError) as raised:
            store.play_request('POST', 'androidpublisher/v3/applications/x/edits/e:commit?changesNotSentForReview=true', 'synthetic-token')
        message = str(raised.exception)
        self.assertIn('edits/e:commit', message)
        self.assertIn('FAILED_PRECONDITION', message)
        self.assertIn('Bad bundle', message)
        self.assertNotIn('synthetic-token', message)
        self.assertNotIn('?', message)
        self.assertTrue(message.isascii() and '\n' not in message)

    def test_play_error_survives_truncated_body(self):
        error = urllib.error.HTTPError('https://example.invalid', 400, 'Bad Request', {}, io.BytesIO(b''))
        with patch.object(error, 'read', side_effect=http.client.IncompleteRead(b'{"err')):
            with patch.object(store.urllib.request, 'urlopen', side_effect=error), self.assertRaises(ValueError) as raised:
                store.play_request('DELETE', 'androidpublisher/v3/applications/x/edits/e', 'synthetic-token')
        self.assertIn('HTTP 400: no reason given', str(raised.exception))


def play_responses(code: int, digest: str) -> list:
    return [{'id': 'edit'}, {'versionCode': code, 'sha256': digest}, {}, {}, {}]


class BuildNumberTests(unittest.TestCase):
    def test_numbers_rise_from_release_to_nightly_to_next_release(self):
        self.assertEqual(store.build_numbers('0.1.9'), ('0.1.9', 10900000))
        self.assertEqual(store.build_numbers('0.1.9.140'), ('0.1.10', 10900140))
        self.assertEqual(store.build_numbers('0.1.10'), ('0.1.10', 11000000))
        ordered = ['0.1.8', '0.1.8.1', '0.1.8.99999', '0.1.9', '0.1.9.140', '0.1.10', '0.2.0', '1.0.0', '2.10.0']
        codes = [store.build_numbers(version)[1] for version in ordered]
        self.assertEqual(codes, sorted(set(codes)))
        self.assertEqual(codes[-1], 2_100_000_000)

    def test_numbers_reject_malformed_and_out_of_range(self):
        for version in ('', '1.2', '1.2.3.4.5', 'v1.2.3', '01.2.3', '1.2.3.0', '1.2.3.01', '1.100.0', '1.2.3.100000',
                        '2.10.1', '1.2.3\n', ' 1.2.3', '1.2.3-beta'):
            with self.subTest(version=version), self.assertRaises(ValueError):
                store.build_numbers(version)

    def test_store_build_ties_version_to_tag(self):
        self.assertEqual(store.store_build('v1.2.3', '1.2.3'), ('1.2.3', 1020300000))
        self.assertEqual(store.store_build('nightly', '1.2.3.7'), ('1.2.4', 1020300007))
        for tag, version in (('v1.2.3', '1.2.4'), ('v1.2.3', '1.2.3.7'), ('nightly', '1.2.3'), ('v1.2', '1.2'),
                             ('Nightly', '1.2.3.7')):
            with self.subTest(tag=tag, version=version), self.assertRaises(ValueError):
                store.store_build(tag, version)

    def test_highest_release_ignores_drafts_prereleases_and_other_tags(self):
        pages = [[{'tag_name': 'v0.1.10', 'draft': False, 'prerelease': False},
                  {'tag_name': 'v0.1.9', 'draft': False, 'prerelease': False},
                  {'tag_name': 'v0.2.0', 'draft': True, 'prerelease': False}],
                 [{'tag_name': 'nightly', 'draft': False, 'prerelease': True},
                  {'tag_name': 'v0.3.0', 'draft': False, 'prerelease': True},
                  {'tag_name': 'v0.1.11.2', 'draft': False, 'prerelease': False}]]
        with patch.object(store, 'gh', return_value=json.dumps(pages)):
            self.assertEqual(store.highest_release('Quavon-dev/tarn-browser'), 'v0.1.10')
        with patch.object(store, 'gh', return_value='[]'):
            self.assertEqual(store.highest_release('Quavon-dev/tarn-browser'), 'v0.0.0')


class NightlyVerificationTests(unittest.TestCase):
    def setUp(self):
        runs = patch.object(store, 'active_store_runs', return_value=[])
        runs.start()
        self.addCleanup(runs.stop)

    commit = 'a' * 40

    def run_verify(self, folder: Path, version='0.1.9.140', highest='v0.1.9', compare='behind',
                   prerelease=True, tampered_feed=False, moved=False, platform='android', expected='0.1.9.140'):
        artifact = 'Tarn-nightly-android-unsigned.aab' if platform == 'android' else 'Tarn-nightly-ios-unsigned.zip'
        feed = json.dumps({'version': version}).encode()
        sums = (f'{hashlib.sha256(b"build").hexdigest()}  ./{artifact}\n'
                f'{hashlib.sha256(feed).hexdigest()}  ./windows-update.json\n').encode()
        names = ['SHA256SUMS', 'Tarn-nightly-ios-unsigned.zip', 'Tarn-nightly-android-unsigned.aab',
                 'windows-update.json', 'replaced.SHA256SUMS', 'replaced.Tarn-nightly-android-unsigned.aab']
        release = {'draft': False, 'prerelease': prerelease, 'tag_name': 'nightly', 'assets': [{'name': name} for name in names]}
        attestation = [{'verificationResult': {'statement': {
            'predicateType': store.PREDICATE, 'predicate': {'commit': self.commit, 'tag': 'nightly'}}}}]

        def fake_gh(*args):
            if args[:2] == ('api', 'repos/Quavon-dev/tarn-browser/releases/tags/nightly'):
                return json.dumps(release)
            if args[:2] == ('api', f'repos/Quavon-dev/tarn-browser/compare/main...{self.commit}'):
                return compare + '\n'
            if args[:2] == ('release', 'download'):
                name = args[args.index('--pattern') + 1]
                content = {'SHA256SUMS': sums, 'windows-update.json': json.dumps({'version': version, 'critical': True}).encode() if tampered_feed else feed}
                (Path(args[args.index('--dir') + 1]) / name).write_bytes(content.get(name, b'build'))
                return ''
            if args[:2] == ('attestation', 'verify'):
                identity = args[args.index('--cert-identity-regex') + 1]
                prefix = 'https://github.com/Quavon-dev/tarn-browser/.github/workflows/'
                self.assertIsNotNone(store.re.fullmatch(identity, prefix + 'release.yml@refs/heads/main'))
                for other in ('release.yml@refs/tags/nightly', 'release.yml@refs/heads/nightly', 'nightly.yml@refs/heads/main'):
                    self.assertIsNone(store.re.fullmatch(identity, prefix + other))
                self.assertEqual(args[args.index('--source-digest') + 1], self.commit)
                self.assertIn('--deny-self-hosted-runners', args)
                return json.dumps(attestation)
            self.fail(f'unexpected gh command: {args}')
        destination = folder / 'verified'
        with patch.dict(store.os.environ, {'GH_REPO': 'Quavon-dev/tarn-browser'}), \
                patch.object(store, 'gh', side_effect=fake_gh), \
                patch.object(store, 'highest_release', return_value=highest), \
                patch.object(store, 'release_commit', side_effect=[self.commit, ('b' if moved else 'a') * 40]):
            store.verify('nightly', platform, destination, expected)
        return (destination / 'version').read_text()

    def test_nightly_verification_records_its_version(self):
        for platform in ('android', 'ios'):
            with self.subTest(platform=platform), tempfile.TemporaryDirectory() as folder:
                self.assertEqual(self.run_verify(Path(folder), platform=platform, compare='identical'), '0.1.9.140\n')

    def test_nightly_verification_rejects_unbound_or_stale_builds(self):
        cases = {'not on main': {'compare': 'diverged'}, 'ahead of main': {'compare': 'ahead'},
                 'stable release named nightly': {'prerelease': False}, 'feed not in checksums': {'tampered_feed': True},
                 'release since built': {'highest': 'v0.1.10'}, 'three-part version': {'version': '0.1.9'},
                 'tag moved': {'moved': True}, 'replaced since dispatch': {'expected': '0.1.9.139'},
                 'no expected version': {'expected': ''}, 'malformed expected version': {'expected': '0.1.9.140\n::warning::x'}}
        for name, case in cases.items():
            with self.subTest(name), tempfile.TemporaryDirectory() as folder, self.assertRaises(ValueError):
                self.run_verify(Path(folder), **case)

    def test_release_refuses_a_nightly_version_before_any_request(self):
        with patch.dict(store.os.environ, {'GH_REPO': 'Quavon-dev/tarn-browser'}), patch.object(store, 'gh') as gh, \
                tempfile.TemporaryDirectory() as folder, self.assertRaises(ValueError):
            store.verify('v0.1.9', 'ios', Path(folder) / 'verified', '0.1.8.5')
        gh.assert_not_called()

    def test_stable_verification_rejects_prerelease(self):
        release = {'draft': False, 'prerelease': True, 'tag_name': 'v1.2.3', 'assets': []}
        with patch.dict(store.os.environ, {'GH_REPO': 'Quavon-dev/tarn-browser'}), \
                patch.object(store, 'gh', return_value=json.dumps(release)), self.assertRaises(ValueError):
            store.verify('v1.2.3', 'ios', Path('never-created'))

    def test_nightly_ios_bundle_carries_next_patch_and_build(self):
        now = store.datetime.datetime.now(store.datetime.timezone.utc).replace(tzinfo=None)
        profile = {'TeamIdentifier': [store.TEAM], 'ExpirationDate': now + store.datetime.timedelta(days=1),
                   'DeveloperCertificates': [], 'Entitlements': {'application-identifier': f'{store.TEAM}.{store.PACKAGE}',
                                                                'com.apple.developer.team-identifier': store.TEAM}}
        for short, build, accepted in (('0.1.10', '10900140', True), ('0.1.9', '10900140', False),
                                       ('0.1.10', '10900139', False), ('0.1.10', '9', False)):
            with self.subTest(short=short, build=build), tempfile.TemporaryDirectory() as folder:
                root = Path(folder)
                (root / 'profile.plist').write_bytes(store.plistlib.dumps(profile))
                info = {'CFBundleIdentifier': store.PACKAGE, 'CFBundleExecutable': 'Tarn', 'CFBundleShortVersionString': short,
                        'CFBundleVersion': build, 'UIRequiredDeviceCapabilities': ['arm64']}
                with zipfile.ZipFile(root / 'app.zip', 'w') as output:
                    output.writestr('Tarn.app/Info.plist', store.plistlib.dumps(info))
                    output.writestr('Tarn.app/Tarn', b'synthetic executable')
                prepare = lambda: store.prepare_ios(root / 'app.zip', root / 'profile.plist', root / 'Payload', 'nightly', '0.1.9.140')
                if accepted:
                    prepare()
                else:
                    with self.assertRaises(ValueError):
                        prepare()


class NightlyPlayTests(unittest.TestCase):
    def setUp(self):
        for name in ('active_store_runs', 'check_nightly'):
            stub = patch.object(store, name, return_value=[] if name == 'active_store_runs' else None)
            stub.start()
            self.addCleanup(stub.stop)
        environment = patch.dict(store.os.environ, {'GH_REPO': 'Quavon-dev/tarn-browser'})
        environment.start()
        self.addCleanup(environment.stop)

    def test_nightly_goes_to_open_testing_and_is_sent_for_review(self):
        with tempfile.TemporaryDirectory() as folder:
            bundle = Path(folder) / 'app.aab'
            bundle.write_bytes(b'bundle')
            digest = hashlib.sha256(b'bundle').hexdigest()
            env = {'PLAY_ACCESS_TOKEN': 'synthetic'}
            with patch.dict(store.os.environ, env), patch.object(store, 'play_request', side_effect=play_responses(10900140, digest)) as api:
                store.publish_android(bundle, 'nightly', '0.1.9.140')
            track = api.call_args_list[2]
            self.assertTrue(track.args[1].endswith('/tracks/beta'))
            self.assertEqual(track.args[3], {'track': 'beta', 'releases': [
                {'name': '0.1.9.140', 'versionCodes': ['10900140'], 'status': 'completed'}]})
            commit = api.call_args_list[-1].args[1]
            self.assertTrue(commit.endswith(':commit?changesInReviewBehavior=ERROR_IF_IN_REVIEW'))
            self.assertNotIn('changesNotSentForReview', commit)
            self.assertFalse(any('production' in call.args[1] or 'internal' in call.args[1] for call in api.call_args_list))

    def test_play_rejects_unexpected_version_code(self):
        with tempfile.TemporaryDirectory() as folder:
            bundle = Path(folder) / 'app.aab'
            bundle.write_bytes(b'bundle')
            digest = hashlib.sha256(b'bundle').hexdigest()
            for tag, version, code in (('nightly', '0.1.9.140', 10900139), ('v0.1.9', '0.1.9', 9)):
                with self.subTest(tag=tag), patch.dict(store.os.environ, {'PLAY_ACCESS_TOKEN': 'synthetic', 'GH_REPO': 'r'}), \
                        patch.object(store, 'check_release'):
                    with patch.object(store, 'play_request', side_effect=play_responses(code, digest)) as api, self.assertRaises(ValueError):
                        store.publish_android(bundle, tag, version)
                    self.assertEqual(api.call_args_list[-1].args[0], 'DELETE')
                    self.assertFalse(any('/tracks/' in call.args[1] for call in api.call_args_list))

    def test_release_upload_checks_again_before_any_play_call(self):
        env = {'PLAY_ACCESS_TOKEN': 'synthetic', 'GH_REPO': 'Quavon-dev/tarn-browser'}
        with patch.dict(store.os.environ, env), patch.object(store, 'play_request') as api, \
                patch.object(store, 'check_release', side_effect=ValueError('nightly built')) as check, self.assertRaises(ValueError):
            store.publish_android(Path('app.aab'), 'v0.1.9', '0.1.9')
        check.assert_called_once_with('Quavon-dev/tarn-browser', 'v0.1.9', '0.1.9')
        api.assert_not_called()

    def test_check_release_refuses_lower_or_overtaken_releases(self):
        cases = (('v0.1.9', '0.1.8.30', None), ('v0.1.9', '0.1.9.31', ValueError), ('v0.1.10', '0.1.8.30', ValueError),
                 ('v0.1.9', '[]', ValueError), ('v0.1.9', '', ValueError))
        for highest, built, error in cases:
            feed = built if built.startswith('[') else store.json.dumps({'version': built})
            with self.subTest(highest=highest, built=built), patch.object(store, 'highest_release', return_value=highest), \
                    patch.object(store, 'gh', return_value=feed):
                if error:
                    with self.assertRaises(error):
                        store.check_release('r', 'v0.1.9', '0.1.9')
                else:
                    store.check_release('r', 'v0.1.9', '0.1.9')


class StoreRunGuardTests(unittest.TestCase):
    runs = [{'databaseId': 1, 'status': 'in_progress', 'displayTitle': 'Mobile stores nightly both'},
            {'databaseId': 2, 'status': 'waiting', 'displayTitle': 'Mobile stores nightly ios'},
            {'databaseId': 3, 'status': 'waiting', 'displayTitle': 'Mobile stores v0.1.9 both'},
            {'databaseId': 4, 'status': 'completed', 'displayTitle': 'Mobile stores v0.1.8 both'},
            {'databaseId': 5, 'status': 'in_progress', 'displayTitle': 'Mobile stores'}]

    def active(self, nightly, statuses, own='1'):
        def fake_gh(*args):
            status = args[args.index('--status') + 1]
            return store.json.dumps([run for run in self.runs if run['status'] == status])
        with patch.object(store, 'gh', side_effect=fake_gh) as gh, patch.dict(store.os.environ, {'GITHUB_RUN_ID': own}):
            ids = sorted(run['databaseId'] for run in store.active_store_runs('r', nightly, statuses))
        self.assertEqual(gh.call_count, len(statuses))
        self.assertIn('mobile-store.yml', gh.call_args.args)
        return ids

    def test_runs_are_told_apart_by_title_status_and_own_id(self):
        self.assertEqual(self.active(True, ('in_progress', 'waiting'), own='9'), [1, 2])
        self.assertEqual(self.active(True, ('in_progress', 'waiting')), [2])
        self.assertEqual(self.active(True, ('in_progress',)), [])
        self.assertEqual(self.active(False, ('in_progress', 'waiting')), [3])
        self.assertEqual(self.active(False, ('completed',)), [4])

    def test_release_waits_for_running_nightly_and_nightly_for_any_release(self):
        feed = store.json.dumps({'version': '0.1.8.30'})
        with patch.object(store, 'highest_release', return_value='v0.1.9'), patch.object(store, 'gh', return_value=feed):
            for runs, error in (([], None), ([{'databaseId': 1}], ValueError)):
                with self.subTest(runs=runs), patch.object(store, 'active_store_runs', return_value=runs) as active:
                    if error:
                        with self.assertRaises(error):
                            store.check_release('r', 'v0.1.9', '0.1.9')
                    else:
                        store.check_release('r', 'v0.1.9', '0.1.9')
                    self.assertEqual(active.call_args.args[1:], (True, ('queued', 'in_progress', 'pending', 'requested')))
                with self.subTest(runs=runs, nightly=True), patch.object(store, 'active_store_runs', return_value=runs) as active:
                    if error:
                        with self.assertRaises(error):
                            store.check_nightly('r', '0.1.9.31')
                    else:
                        store.check_nightly('r', '0.1.9.31')
                    self.assertEqual(active.call_args.args[1:], (False, ('queued', 'in_progress', 'waiting', 'pending', 'requested')))
            with patch.object(store, 'active_store_runs', return_value=[]), self.assertRaises(ValueError):
                store.check_nightly('r', '0.1.8.31')

    def test_nightly_play_upload_checks_again_before_any_play_call(self):
        env = {'PLAY_ACCESS_TOKEN': 'synthetic', 'GH_REPO': 'Quavon-dev/tarn-browser'}
        with patch.dict(store.os.environ, env), patch.object(store, 'play_request') as api, \
                patch.object(store, 'check_nightly', side_effect=ValueError('release running')) as check, self.assertRaises(ValueError):
            store.publish_android(Path('app.aab'), 'nightly', '0.1.9.140')
        check.assert_called_once_with('Quavon-dev/tarn-browser', '0.1.9.140')
        api.assert_not_called()


class AppStoreConnectTests(unittest.TestCase):
    def test_jose_signature_round_trips_through_openssl(self):
        with tempfile.TemporaryDirectory() as folder:
            key = Path(folder) / 'synthetic.p8'
            subprocess.run(['openssl', 'genpkey', '-algorithm', 'EC', '-pkeyopt', 'ec_paramgen_curve:P-256', '-out', str(key)],
                           check=True, capture_output=True)
            public = Path(folder) / 'public.pem'
            subprocess.run(['openssl', 'pkey', '-in', str(key), '-pubout', '-out', str(public)], check=True, capture_output=True)
            with patch.dict(store.os.environ, {'ASC_KEY_ID': 'ABCDE12345', 'ASC_ISSUER_ID': '0' * 8 + '-0000-0000-0000-' + '0' * 12}):
                token = store.asc_token(key)
            header, claims, signature = token.split('.')
            decode = lambda part: store.base64.urlsafe_b64decode(part + '=' * (-len(part) % 4))
            self.assertEqual(json.loads(decode(header)), {'alg': 'ES256', 'kid': 'ABCDE12345', 'typ': 'JWT'})
            payload = json.loads(decode(claims))
            self.assertEqual(payload['aud'], 'appstoreconnect-v1')
            self.assertLessEqual(payload['exp'] - payload['iat'], 20 * 60)
            raw = decode(signature)
            self.assertEqual(len(raw), 64)

            def der_integer(value: bytes) -> bytes:
                value = value.lstrip(b'\0') or b'\0'
                value = b'\0' + value if value[0] & 0x80 else value
                return bytes([2, len(value)]) + value
            body = der_integer(raw[:32]) + der_integer(raw[32:])
            (Path(folder) / 'signature.der').write_bytes(bytes([0x30, len(body)]) + body)
            (Path(folder) / 'signed').write_text(f'{header}.{claims}')
            subprocess.run(['openssl', 'dgst', '-sha256', '-verify', str(public), '-signature', str(Path(folder) / 'signature.der'),
                            str(Path(folder) / 'signed')], check=True, capture_output=True)

    def test_jose_signature_rejects_malformed_der(self):
        good = bytes([0x30, 8, 2, 2, 0, 1, 2, 2, 0, 2])
        self.assertEqual(store.jose_signature(good), b'\0' * 31 + b'\1' + b'\0' * 31 + b'\2')
        for der in (b'', good[:-1], bytes([0x30, 6, 2, 4, 1, 2, 3, 4]), b'\x31' + good[1:], good[:2] + b'\x03' + good[3:], good + b'\0',
                    bytes([0x30, 38, 2, 34]) + b'\1' * 34 + bytes([2, 0])):
            with self.subTest(der=der), self.assertRaises(ValueError):
                store.jose_signature(der)

    def test_asc_error_names_call_and_reason_without_token(self):
        body = io.BytesIO(b'{"errors":[{"status":"409","code":"ENTITY_ERROR","title":"Conflict","detail":"Build \\u202e taken"}]}')
        error = urllib.error.HTTPError('https://example.invalid', 409, 'Conflict', {}, body)
        with patch.object(store, 'asc_token', return_value='synthetic-token'), \
                patch.object(store.urllib.request, 'urlopen', side_effect=error), self.assertRaises(ValueError) as raised:
            store.asc_request('GET', 'v1/builds?filter[app]=1', Path('key.p8'))
        message = str(raised.exception)
        self.assertIn('App Store Connect API GET v1/builds failed with HTTP 409: Conflict: Build taken', message)
        self.assertNotIn('synthetic-token', message)
        self.assertNotIn('filter', message)

    def test_asc_retries_only_reads_on_server_or_network_errors(self):
        class Answer(io.BytesIO):
            def __exit__(self, *exc):
                return None
        ok = Answer(b'{"data": []}')
        server = lambda: urllib.error.HTTPError('https://example.invalid', 503, 'Unavailable', {}, io.BytesIO(b''))
        cases = (('GET', [server(), ConnectionResetError('reset'), ok], 3, True),
                 ('GET', [urllib.error.URLError('down'), ok], 2, True),
                 ('GET', [urllib.error.HTTPError('https://example.invalid', 429, 'Too Many', {}, io.BytesIO(b'')), ok], 2, True),
                 ('GET', [server(), server(), server()], 3, False),
                 ('POST', [server()], 1, False),
                 ('GET', [urllib.error.HTTPError('https://example.invalid', 404, 'Missing', {}, io.BytesIO(b''))], 1, False))
        for method, answers, tries, succeeds in cases:
            ok.seek(0)
            with self.subTest(method=method, tries=tries), patch.object(store, 'asc_token', return_value='t'), \
                    patch.object(store.time, 'sleep'), patch.object(store.urllib.request, 'urlopen', side_effect=answers) as opened:
                if succeeds:
                    self.assertEqual(store.asc_request(method, 'v1/builds', Path('key.p8')), {'data': []})
                else:
                    with self.assertRaises((ValueError, urllib.error.URLError)):
                        store.asc_request(method, 'v1/builds', Path('key.p8'), body={} if method == 'POST' else None)
                self.assertEqual(opened.call_count, tries)

    def test_asc_token_is_reused_until_close_to_expiry(self):
        store.ASC_TOKEN.clear()
        env = {'ASC_KEY_ID': 'ABCDE12345', 'ASC_ISSUER_ID': '0' * 8 + '-0000-0000-0000-' + '0' * 12}
        signed = subprocess.CompletedProcess([], 0, stdout=bytes([0x30, 6, 2, 1, 1, 2, 1, 2]))
        with patch.dict(store.os.environ, env), patch.object(store.subprocess, 'run', return_value=signed) as run, \
                patch.object(store.time, 'time', side_effect=[1000, 1500, 1790]):
            first = store.asc_token(Path('key.p8'))
            self.assertEqual(store.asc_token(Path('key.p8')), first)
            store.asc_token(Path('key.p8'))
        self.assertEqual(run.call_count, 2)
        store.ASC_TOKEN.clear()

    def distribute(self, builds, groups, states, group='Nightly', localizations=()):
        calls = []
        build_pages = iter(builds)
        state_values = iter(states)

        def fake(method, endpoint, key, body=None):
            calls.append((method, endpoint, body))
            if endpoint.startswith('v1/builds?'):
                return {'data': next(build_pages)}
            if endpoint.startswith('v1/betaGroups?'):
                return {'data': groups}
            if endpoint.endswith('/buildBetaDetail'):
                return {'data': {'attributes': {'externalBuildState': next(state_values)}}}
            if endpoint.endswith('/betaBuildLocalizations'):
                return {'data': list(localizations)}
            return {}
        with patch.object(store, 'asc_request', side_effect=fake), patch.object(store.time, 'sleep'):
            try:
                store.distribute_nightly_ios('0.1.9.140', group, Path('key.p8'))
            finally:
                self.calls = calls
        return calls

    build = {'id': 'build-1', 'attributes': {'version': '10900140', 'processingState': 'VALID'}}
    external = {'id': 'group-1', 'attributes': {'name': 'Nightly', 'isInternalGroup': False}}

    def test_nightly_waits_for_processing_submits_for_beta_review_and_joins_group(self):
        processing = dict(self.build, attributes=dict(self.build['attributes'], processingState='PROCESSING'))
        calls = self.distribute([[], [processing], [self.build]], [self.external], ['PROCESSING', 'READY_FOR_BETA_SUBMISSION'])
        query = store.urllib.parse.parse_qs(calls[0][1].split('?', 1)[1])
        self.assertEqual(query, {'filter[app]': [store.ASC_APP], 'filter[version]': ['10900140'],
                                 'filter[preReleaseVersion.version]': ['0.1.10'], 'limit': ['2']})
        posts = [call for call in calls if call[0] == 'POST']
        self.assertEqual(posts, [
            ('POST', 'v1/betaBuildLocalizations', {'data': {
                'type': 'betaBuildLocalizations',
                'attributes': {'locale': 'en-US', 'whatsNew': "Nightly 0.1.10 (10900140), built from Tarn's main branch. It can contain unfinished features."},
                'relationships': {'build': {'data': {'type': 'builds', 'id': 'build-1'}}}}}),
            ('POST', 'v1/betaAppReviewSubmissions', {'data': {'type': 'betaAppReviewSubmissions',
                                                              'relationships': {'build': {'data': {'type': 'builds', 'id': 'build-1'}}}}}),
            ('POST', 'v1/betaGroups/group-1/relationships/builds', {'data': [{'type': 'builds', 'id': 'build-1'}]})])
        self.assertFalse(any('appStoreVersion' in call[1] or 'reviewSubmissions' in call[1].replace('betaAppReviewSubmissions', '')
                             for call in calls))

    def test_nightly_updates_existing_what_to_test(self):
        existing = [{'id': 'loc-9', 'attributes': {'locale': 'de-DE'}}, {'id': 'loc-1', 'attributes': {'locale': 'en-US'}}]
        calls = self.distribute([[self.build]], [self.external], ['READY_FOR_BETA_SUBMISSION'], localizations=existing)
        patches = [call for call in calls if call[0] == 'PATCH']
        self.assertEqual([call[1] for call in patches], ['v1/betaBuildLocalizations/loc-1'])
        self.assertNotIn('v1/betaBuildLocalizations', [call[1] for call in calls if call[0] == 'POST'])

    def test_nightly_skips_review_already_requested_or_approved(self):
        for state in ('WAITING_FOR_BETA_REVIEW', 'IN_BETA_REVIEW', 'BETA_APPROVED', 'IN_BETA_TESTING'):
            with self.subTest(state=state):
                calls = self.distribute([[self.build]], [self.external], [state])
                self.assertEqual([call[1] for call in calls if call[0] == 'POST'], ['v1/betaGroups/group-1/relationships/builds'])

    def test_nightly_refuses_internal_missing_rejected_and_failed(self):
        internal = dict(self.external, attributes={'name': 'Nightly', 'isInternalGroup': True})
        failed = dict(self.build, attributes=dict(self.build['attributes'], processingState='INVALID'))
        other = dict(self.build, attributes=dict(self.build['attributes'], version='10900139'))
        cases = {'internal group': ([[self.build]], [internal], []), 'no group': ([[self.build]], [], []),
                 'two groups': ([[self.build]], [self.external, self.external], []),
                 'similar name only': ([[self.build]], [dict(self.external, attributes={'name': 'Nightly 2', 'isInternalGroup': False})], []),
                 'rejected': ([[self.build]], [self.external], ['BETA_REJECTED']),
                 'export compliance': ([[self.build]], [self.external], ['MISSING_EXPORT_COMPLIANCE']),
                 'processing failed': ([[failed]], [self.external], []), 'other build': ([[other]], [self.external], []),
                 'two builds': ([[self.build, self.build]], [self.external], [])}
        for name, (builds, groups, states) in cases.items():
            with self.subTest(name), self.assertRaises(ValueError):
                self.distribute(builds, groups, states)
            self.assertFalse(any(call[0] == 'POST' for call in self.calls))

    def test_nightly_times_out_when_build_never_appears(self):
        with patch.object(store.time, 'monotonic', side_effect=[0, 10, 46 * 60]), self.assertRaises(ValueError):
            self.distribute([[], []], [self.external], [])

    def submit(self, versions, released=(), submissions=(), items=(), localizations=(), attached='build-7', tag='v1.2.3', highest='v1.2.3'):
        calls = []
        build = {'id': 'build-7', 'attributes': {'version': '1020300000', 'processingState': 'VALID'}}

        def fake(method, endpoint, key, body=None):
            calls.append((method, endpoint, body))
            if endpoint.startswith('v1/builds?'):
                return {'data': [build]}
            if endpoint.startswith(f'v1/apps/{store.ASC_APP}/appStoreVersions?'):
                query = store.urllib.parse.parse_qs(endpoint.split('?', 1)[1])
                return {'data': list(released) if 'filter[appVersionState]' in query else list(versions)}
            if method == 'POST' and endpoint == 'v1/appStoreVersions':
                return {'data': {'id': 'version-new'}}
            if endpoint.endswith('/build'):
                return {'data': {'id': attached} if attached else None}
            if endpoint.endswith('/appStoreVersionLocalizations'):
                return {'data': list(localizations)}
            if method == 'GET' and endpoint.startswith('v1/reviewSubmissions?'):
                return {'data': list(submissions)}
            if method == 'GET' and '/items?' in endpoint:
                return {'data': list(items)}
            if method == 'POST' and endpoint == 'v1/reviewSubmissions':
                return {'data': {'id': 'submission-new'}}
            return {}
        with patch.object(store, 'asc_request', side_effect=fake), patch.object(store.time, 'sleep'), \
                patch.object(store, 'highest_release', return_value=highest), patch.dict(store.os.environ, {'GH_REPO': 'r'}):
            try:
                store.submit_release_ios(tag, Path('key.p8'))
            finally:
                self.calls = calls
        return calls

    def writes(self):
        return [call for call in self.calls if call[0] != 'GET']

    @staticmethod
    def item(version):
        return {'id': 'item-1', 'relationships': {'appStoreVersion': {'data': {'type': 'appStoreVersions', 'id': version}}}}

    def test_release_creates_version_attaches_build_and_submits_for_review(self):
        calls = self.submit([])
        queries = [store.urllib.parse.parse_qs(call[1].split('?', 1)[1]) for call in calls if call[0] == 'GET' and '?' in call[1]]
        self.assertIn({'filter[versionString]': ['1.2.3'], 'filter[platform]': ['IOS'], 'limit': ['2']}, queries)
        self.assertIn({'filter[appVersionState]': ['READY_FOR_DISTRIBUTION'], 'filter[platform]': ['IOS'], 'limit': ['1']}, queries)
        self.assertIn({'filter[app]': [store.ASC_APP], 'filter[platform]': ['IOS'], 'filter[state]': ['READY_FOR_REVIEW']}, queries)
        self.assertEqual(self.writes(), [
            ('POST', 'v1/appStoreVersions', {'data': {
                'type': 'appStoreVersions', 'attributes': {'platform': 'IOS', 'versionString': '1.2.3'},
                'relationships': {'app': {'data': {'type': 'apps', 'id': store.ASC_APP}}}}}),
            ('PATCH', 'v1/appStoreVersions/version-new', {'data': {
                'type': 'appStoreVersions', 'id': 'version-new', 'attributes': {'releaseType': 'AFTER_APPROVAL'}}}),
            ('PATCH', 'v1/appStoreVersions/version-new/relationships/build', {'data': {'type': 'builds', 'id': 'build-7'}}),
            ('POST', 'v1/reviewSubmissions', {'data': {'type': 'reviewSubmissions', 'attributes': {'platform': 'IOS'},
                                                       'relationships': {'app': {'data': {'type': 'apps', 'id': store.ASC_APP}}}}}),
            ('POST', 'v1/reviewSubmissionItems', {'data': {'type': 'reviewSubmissionItems', 'relationships': {
                'reviewSubmission': {'data': {'type': 'reviewSubmissions', 'id': 'submission-new'}},
                'appStoreVersion': {'data': {'type': 'appStoreVersions', 'id': 'version-new'}}}}}),
            ('PATCH', 'v1/reviewSubmissions/submission-new', {'data': {
                'type': 'reviewSubmissions', 'id': 'submission-new', 'attributes': {'submitted': True}}})])
        self.assertFalse(any('beta' in call[1].lower() for call in calls))

    def test_release_reuses_prepared_version_and_empty_open_submission_and_sets_whats_new(self):
        prepared = {'id': 'version-3', 'attributes': {'versionString': '1.2.3', 'appVersionState': 'PREPARE_FOR_SUBMISSION'}}
        live = {'id': 'version-2', 'attributes': {'versionString': '1.2.2', 'appVersionState': 'READY_FOR_DISTRIBUTION'}}
        self.submit([prepared], released=[live], submissions=[{'id': 'submission-open'}], localizations=[{'id': 'loc-en'}, {'id': 'loc-de'}])
        self.assertEqual([(call[0], call[1]) for call in self.writes()], [
            ('PATCH', 'v1/appStoreVersions/version-3'), ('PATCH', 'v1/appStoreVersions/version-3/relationships/build'),
            ('PATCH', 'v1/appStoreVersionLocalizations/loc-en'), ('PATCH', 'v1/appStoreVersionLocalizations/loc-de'),
            ('POST', 'v1/reviewSubmissionItems'), ('PATCH', 'v1/reviewSubmissions/submission-open')])
        whats_new = {call[2]['data']['attributes']['whatsNew'] for call in self.writes() if 'Localizations/' in call[1]}
        self.assertEqual(whats_new, {'Tarn 1.2.3. The full list of changes: https://github.com/Quavon-dev/tarn-browser/releases/tag/v1.2.3'})

    def test_release_rerun_after_a_partial_submission_adds_no_second_item(self):
        for state in ('PREPARE_FOR_SUBMISSION', 'READY_FOR_REVIEW'):
            with self.subTest(state=state):
                version = {'id': 'version-3', 'attributes': {'versionString': '1.2.3', 'appVersionState': state, 'releaseType': 'AFTER_APPROVAL'}}
                self.submit([version], submissions=[{'id': 'submission-open'}], items=[self.item('version-3')])
                writes = [(call[0], call[1]) for call in self.writes()]
                self.assertNotIn(('POST', 'v1/reviewSubmissionItems'), writes)
                self.assertEqual(writes[-1], ('PATCH', 'v1/reviewSubmissions/submission-open'))
                if state == 'READY_FOR_REVIEW':
                    self.assertEqual(writes, [('PATCH', 'v1/reviewSubmissions/submission-open')])

    def test_release_already_submitted_with_its_build_changes_nothing(self):
        for state in ('WAITING_FOR_REVIEW', 'IN_REVIEW', 'PENDING_DEVELOPER_RELEASE', 'READY_FOR_DISTRIBUTION'):
            with self.subTest(state=state):
                self.submit([{'id': 'version-3', 'attributes': {'versionString': '1.2.3', 'appVersionState': state, 'releaseType': 'AFTER_APPROVAL'}}])
                self.assertEqual(self.writes(), [])
        self.submit([{'id': 'version-3', 'attributes': {'versionString': '1.2.3', 'appStoreState': 'READY_FOR_SALE', 'releaseType': 'AFTER_APPROVAL'}}])
        self.assertEqual(self.writes(), [])

    def test_release_refuses_unsafe_states_and_changes_nothing(self):
        version = {'id': 'version-3', 'attributes': {'versionString': '1.2.3', 'appVersionState': 'PREPARE_FOR_SUBMISSION'}}
        waiting = dict(version, attributes={'versionString': '1.2.3', 'appVersionState': 'WAITING_FOR_REVIEW', 'releaseType': 'AFTER_APPROVAL'})
        cases = {'rejected': {'versions': [dict(version, attributes={'versionString': '1.2.3', 'appVersionState': 'REJECTED'})]},
                 'two versions': {'versions': [version, version]},
                 'other version string': {'versions': [dict(version, attributes={'versionString': '1.2.30', 'appVersionState': 'PREPARE_FOR_SUBMISSION'})]},
                 'submitted with another build': {'versions': [waiting], 'attached': 'build-other'},
                 'in review with manual release': {'versions': [dict(version, attributes={
                     'versionString': '1.2.3', 'appVersionState': 'IN_REVIEW', 'releaseType': 'MANUAL'})]},
                 'waiting for review with manual release': {'versions': [dict(version, attributes={
                     'versionString': '1.2.3', 'appVersionState': 'READY_FOR_REVIEW', 'releaseType': 'MANUAL'})],
                     'submissions': [{'id': 's-1'}], 'items': [self.item('version-3')]},
                 'not the highest release': {'versions': [], 'highest': 'v1.2.4'},
                 'two open submissions': {'versions': [version], 'submissions': [{'id': 's-1'}, {'id': 's-2'}]},
                 'open submission with other items': {'versions': [version], 'submissions': [{'id': 's-1'}], 'items': [self.item('version-other')]},
                 'nightly': {'versions': [], 'tag': 'nightly'}}
        for name, case in cases.items():
            with self.subTest(name), self.assertRaises(ValueError):
                self.submit(**case)
            self.assertEqual(self.writes(), [])
        with self.assertRaises(ValueError):
            self.submit([], submissions=[{'id': 's-1'}], items=[self.item('version-other')])
        self.assertEqual(self.writes(), [])

if __name__ == '__main__':
    unittest.main()
