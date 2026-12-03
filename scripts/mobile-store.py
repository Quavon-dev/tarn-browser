#!/usr/bin/env python3
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Verify released mobile artifacts and prepare store submissions without building code."""
import argparse
import base64
import datetime
import hashlib
import http.client
import json
import os
from pathlib import Path, PurePosixPath
import plistlib
import re
import stat
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile

PREDICATE = 'https://github.com/Quavon-dev/tarn-browser/attestations/release/v1'
PACKAGE = 'de.quavon.tarn'
TEAM = 'CFV35FGSHF'
ASC_APP = '6835617312'
NIGHTLY = 'nightly'
RUN_TITLE = 'Mobile stores'
NUMBER = r'(0|[1-9][0-9]*)'
SUBMITTED = ('WAITING_FOR_REVIEW', 'IN_REVIEW', 'WAITING_FOR_EXPORT_COMPLIANCE', 'PENDING_APPLE_RELEASE', 'PENDING_DEVELOPER_RELEASE',
             'PROCESSING_FOR_DISTRIBUTION', 'READY_FOR_DISTRIBUTION', 'READY_FOR_SALE', 'ACCEPTED')


def validate_tag(tag: str) -> None:
    if not re.fullmatch(r'v[0-9]+\.[0-9]+\.[0-9]+', tag):
        raise ValueError('store uploads require a stable vX.Y.Z release tag')


def build_numbers(version: str) -> tuple[str, int]:
    match = re.fullmatch(rf'{NUMBER}\.{NUMBER}\.{NUMBER}(?:\.([1-9][0-9]*))?', version)
    if not match:
        raise ValueError(f'mobile version {version!r} is not X.Y.Z or X.Y.Z.RUN')
    major, minor, patch = (int(part) for part in match.groups()[:3])
    run = int(match[4] or 0)
    code = (major * 10_000 + minor * 100 + patch) * 100_000 + run
    if max(major, minor, patch) >= 100 or run >= 100_000 or code > 2_100_000_000:
        raise ValueError(f'mobile version {version} is outside the build number range')
    # Apple accepts no build for a version it has released, so a nightly carries the next patch version.
    return (f'{major}.{minor}.{patch + 1}' if match[4] else version), code


def store_build(tag: str, version: str) -> tuple[str, int]:
    if tag == NIGHTLY:
        if version.count('.') != 3:
            raise ValueError('a nightly needs its X.Y.Z.RUN version')
    else:
        validate_tag(tag)
        if version != tag[1:]:
            raise ValueError(f'version {version} does not match the release tag {tag}')
    return build_numbers(version)


def checksum(sums: str, name: str, content: bytes) -> None:
    entries = {}
    for line in sums.splitlines():
        match = re.fullmatch(r'([0-9a-f]{64})  (?:\./)?([A-Za-z0-9_.+-]+)', line)
        if not match or match[2] in entries or match[2] in ('.', '..'):
            raise ValueError('invalid or duplicate SHA256SUMS entry')
        entries[match[2]] = match[1]
    if entries.get(name) != hashlib.sha256(content).hexdigest():
        raise ValueError(f'checksum missing or mismatched: {name}')


def check_predicate(results: list, commit: str, tag: str) -> None:
    expected = {'commit': commit, 'tag': tag}
    statements = [result.get('verificationResult', {}).get('statement', {}) for result in results]
    if not any(statement.get('predicateType') == PREDICATE and statement.get('predicate') == expected
               for statement in statements):
        raise ValueError('verified attestation does not bind the release tag to its current commit')


def gh(*args: str) -> str:
    return subprocess.check_output(['gh', *args], text=True)


def highest_release(repo: str) -> str:
    pages = json.loads(gh('api', '--paginate', '--slurp', f'repos/{repo}/releases?per_page=100'))
    tags = [release['tag_name'] for page in pages for release in page
            if not release['draft'] and not release['prerelease'] and re.fullmatch(r'v[0-9]+\.[0-9]+\.[0-9]+', release['tag_name'])]
    return max(tags, key=lambda tag: tuple(int(part) for part in tag[1:].split('.')), default='v0.0.0')


def release_commit(repo: str, tag: str) -> str:
    obj = json.loads(gh('api', f'repos/{repo}/git/ref/tags/{tag}'))['object']
    for _ in range(8):
        if obj['type'] == 'commit' and re.fullmatch(r'[0-9a-f]{40}', obj['sha']):
            return obj['sha']
        if obj['type'] != 'tag' or not re.fullmatch(r'[0-9a-f]{40}', obj['sha']):
            break
        obj = json.loads(gh('api', f'repos/{repo}/git/tags/{obj["sha"]}'))['object']
    raise ValueError('release tag does not resolve to a commit')


def active_store_runs(repo: str, nightly: bool, statuses: tuple[str, ...]) -> list:
    runs = [run for status in statuses for run in json.loads(gh(
        'run', 'list', '--repo', repo, '--workflow', 'mobile-store.yml', '--status', status, '--limit', '100',
        '--json', 'databaseId,status,displayTitle'))]
    own = os.environ.get('GITHUB_RUN_ID', '')
    prefix = f'{RUN_TITLE} {NIGHTLY} ' if nightly else f'{RUN_TITLE} v'
    return [run for run in runs if str(run['databaseId']) != own and run['status'] in statuses
            and run['displayTitle'].startswith(prefix)]


def check_release(repo: str, tag: str, version: str) -> None:
    store_build(tag, version)
    if tag != highest_release(repo):
        raise ValueError(f'{tag} is not the highest release, so its build number would not be above every upload')
    if active_store_runs(repo, True, ('queued', 'in_progress', 'pending', 'requested')):
        raise ValueError('a nightly store upload is running; run this release upload again once it has finished')
    built = json.loads(gh('release', 'download', NIGHTLY, '--repo', repo, '--pattern', 'windows-update.json', '--output', '-'))
    built = str(built.get('version', '')) if isinstance(built, dict) else ''
    try:
        store_build(NIGHTLY, built)
    except ValueError:
        raise ValueError("the nightly's windows-update.json holds no X.Y.Z.RUN version, so the release order cannot be checked") from None
    if built.startswith(f'{version}.'):
        raise ValueError(f'nightly {built} is already built on {tag} with a higher build number; release a new version instead')


def check_nightly(repo: str, version: str) -> None:
    store_build(NIGHTLY, version)
    if f'v{version.rsplit(".", 1)[0]}' != highest_release(repo):
        raise ValueError(f'nightly {version} is not built on the highest release, so its build number would not be the highest')
    if active_store_runs(repo, False, ('queued', 'in_progress', 'waiting', 'pending', 'requested')):
        raise ValueError('a release store upload is waiting or running; the next nightly uploads after it')


def verify(tag: str, platform: str, destination: Path, expected: str = '') -> None:
    nightly = tag == NIGHTLY
    if nightly:
        if not expected:
            raise ValueError('a nightly store upload needs the nightly version it was dispatched for')
        store_build(NIGHTLY, expected)
    elif expected:
        raise ValueError('a release store upload takes no nightly version')
    if not nightly:
        validate_tag(tag)
    repo = os.environ['GH_REPO']
    if repo != 'Quavon-dev/tarn-browser':
        raise ValueError('store publishing is restricted to Quavon-dev/tarn-browser')
    release = json.loads(gh('api', f'repos/{repo}/releases/tags/{tag}'))
    if release['draft'] or release['prerelease'] != nightly or release['tag_name'] != tag:
        raise ValueError('release must be published and stable, or the published nightly pre-release')
    ios = f'Tarn-{tag}-ios-unsigned.zip'
    android = f'Tarn-{tag}-android-unsigned.aab'
    feed = 'windows-update.json'
    names = [item['name'] for item in release['assets']]
    if any(names.count(name) != 1 for name in ('SHA256SUMS', ios, android, *([feed] if nightly else []))):
        raise ValueError('release must contain checksums, both mobile artifacts and, for the nightly, its windows-update.json exactly once')
    commit = release_commit(repo, tag)
    if nightly and gh('api', f'repos/{repo}/compare/main...{commit}', '--jq', '.status').strip() not in ('behind', 'identical'):
        raise ValueError('the nightly tag names a commit that is not on main')
    destination.mkdir(parents=True, exist_ok=False)
    artifact = ios if platform == 'ios' else android
    refs = 'heads/main' if nightly else f'(heads/main|tags/{re.escape(tag)})'
    for name in ('SHA256SUMS', artifact):
        gh('release', 'download', tag, '--repo', repo, '--pattern', name, '--dir', str(destination))
        verified = json.loads(gh(
            'attestation', 'verify', str(destination / name), '--repo', repo,
            '--deny-self-hosted-runners', '--source-digest', commit,
            '--cert-identity-regex',
            rf'^https://github\.com/{re.escape(repo)}/\.github/workflows/release\.yml@refs/{refs}$',
            '--predicate-type', PREDICATE, '--format', 'json'))
        check_predicate(verified, commit, tag)
    sums = (destination / 'SHA256SUMS').read_text()
    checksum(sums, artifact, (destination / artifact).read_bytes())
    version = tag[1:]
    if nightly:
        gh('release', 'download', tag, '--repo', repo, '--pattern', feed, '--dir', str(destination))
        content = (destination / feed).read_bytes()
        checksum(sums, feed, content)
        version = str(json.loads(content).get('version', ''))
        if version != expected:
            raise ValueError(f'the nightly now holds {version}, not {expected}; the next nightly uploads it')
        check_nightly(repo, version)
    else:
        check_release(repo, tag, version)
    if release_commit(repo, tag) != commit:
        raise ValueError('release tag moved during verification')
    (destination / 'version').write_text(version + '\n')
    print(f'Verified {tag} {version} ({commit}): {artifact}')


def extract_ios(archive: Path, destination: Path) -> None:
    with zipfile.ZipFile(archive) as source:
        seen = set()
        entries = source.infolist()
        if len(entries) > 20_000 or sum(entry.file_size for entry in entries) > 1024 ** 3:
            raise ValueError('iOS archive exceeds the extraction budget')
        for entry in entries:
            path = PurePosixPath(entry.filename)
            mode = entry.external_attr >> 16
            if (not path.parts or path.parts[0] != 'Tarn.app' or '..' in path.parts
                    or '\\' in entry.filename or path.is_absolute() or str(path) in seen
                    or stat.S_ISLNK(mode) or (stat.S_IFMT(mode) not in (0, stat.S_IFREG, stat.S_IFDIR))
                    or any(part.endswith(('.framework', '.appex', '.dylib', '.xpc')) for part in path.parts)):
                raise ValueError('iOS archive contains unsafe paths, links or unsupported nested code')
            seen.add(str(path))
        source.extractall(destination)


def prepare_ios(archive: Path, profile_path: Path, destination: Path, tag: str, version: str) -> None:
    short, code = store_build(tag, version)
    profile = plistlib.loads(profile_path.read_bytes())
    entitlements = profile['Entitlements']
    if (profile['TeamIdentifier'] != [TEAM]
            or entitlements.get('application-identifier') != f'{TEAM}.{PACKAGE}'
            or entitlements.get('com.apple.developer.team-identifier') != TEAM
            or entitlements.get('get-task-allow', False)
            or profile.get('ProvisionedDevices') or profile.get('ProvisionsAllDevices', False)
            or profile['ExpirationDate'] <= datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None)):
        raise ValueError('an unexpired App Store distribution profile for Tarn is required')
    extract_ios(archive, destination)
    app = destination / 'Tarn.app'
    info = plistlib.loads((app / 'Info.plist').read_bytes())
    if (info.get('CFBundleIdentifier') != PACKAGE or info.get('CFBundleExecutable') != 'Tarn'
            or info.get('CFBundleShortVersionString') != short or info.get('CFBundleVersion') != str(code)):
        raise ValueError('iOS bundle identity, version or build number does not match the release')
    capabilities = info.get('UIRequiredDeviceCapabilities')
    if not isinstance(capabilities, list) or 'arm64' not in capabilities:
        raise ValueError('App Store Connect requires arm64 in UIRequiredDeviceCapabilities')
    (destination.parent / 'entitlements.plist').write_bytes(plistlib.dumps(entitlements))
    fingerprints = [hashlib.sha1(cert).hexdigest().upper() for cert in profile['DeveloperCertificates']]
    (destination.parent / 'profile-certificates.txt').write_text('\n'.join(fingerprints) + '\n')
    (app / 'Tarn').chmod(0o755)


def api_failure(api: str, method: str, endpoint: str, code: int, reason: str) -> ValueError:
    # Only the service's own status and message, never the bearer token, the query or the full response.
    reason = ' '.join(re.sub(r'[^\x20-\x7e]', ' ', reason).split())[:300]
    call = endpoint.split('?', 1)[0]
    return ValueError(f'{api} {method} {call} failed with HTTP {code}: {reason or "no reason given"}')


def play_request(method: str, endpoint: str, token: str, body=None, bundle: Path | None = None) -> dict:
    root = 'https://androidpublisher.googleapis.com/'
    headers = {'Authorization': f'Bearer {token}'}
    if bundle:
        data = bundle.read_bytes()
        headers['Content-Type'] = 'application/octet-stream'
    else:
        data = json.dumps(body).encode() if body is not None else None
        headers['Content-Type'] = 'application/json'
    request = urllib.request.Request(root + endpoint, data=data, method=method, headers=headers)
    try:
        with urllib.request.urlopen(request, timeout=300) as response:
            content = response.read()
            return json.loads(content) if content else {}
    except urllib.error.HTTPError as error:
        try:
            detail = json.loads(error.read()).get('error', {})
            reason = f"{detail.get('status', '')} {detail.get('message', '')}"
        except (ValueError, AttributeError, OSError, http.client.HTTPException):
            reason = ''
        raise api_failure('Play API', method, endpoint, error.code, reason) from None


def publish_android(bundle: Path, tag: str, version: str) -> None:
    _, code = store_build(tag, version)
    token = os.environ['PLAY_ACCESS_TOKEN']
    if tag == NIGHTLY:
        track, name, status = 'beta', version, 'completed'
        check_nightly(os.environ['GH_REPO'], version)
    else:
        track, name, status = 'production', tag, 'completed'
        check_release(os.environ['GH_REPO'], tag, version)
    base = f'androidpublisher/v3/applications/{PACKAGE}/edits'
    edit = play_request('POST', base, token, {})['id']
    if not re.fullmatch(r'[A-Za-z0-9_-]+', edit):
        raise ValueError('unexpected Play edit identifier')
    endpoint = f'{base}/{edit}'
    try:
        uploaded = play_request('POST', f'upload/{endpoint}/bundles?uploadType=media', token, bundle=bundle)
        if uploaded['sha256'].lower() != hashlib.sha256(bundle.read_bytes()).hexdigest():
            raise ValueError('Play uploaded bundle checksum mismatch')
        if str(uploaded['versionCode']) != str(code):
            raise ValueError(f'Play bundle versionCode {uploaded["versionCode"]} is not {code}')
        play_request('PUT', f'{endpoint}/tracks/{track}', token, {
            'track': track, 'releases': [{'name': name, 'versionCodes': [str(code)], 'status': status}]})
        play_request('POST', f'{endpoint}:validate', token)
        play_request('POST', f'{endpoint}:commit?changesInReviewBehavior=ERROR_IF_IN_REVIEW', token)
    except Exception:
        try:
            play_request('DELETE', endpoint, token)
        except (ValueError, urllib.error.URLError):
            print('Could not discard failed Play edit; it expires automatically', file=sys.stderr)
        raise
    print(f'Uploaded {name}, versionCode {code}, to Play {track} ({status})')


def base64url(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b'=').decode()


def jose_signature(der: bytes) -> bytes:
    # OpenSSL writes ECDSA signatures as DER; JWT ES256 takes the fixed 64-byte r || s (RFC 7518 3.4).
    if len(der) < 8 or der[0] != 0x30 or der[1] != len(der) - 2:
        raise ValueError('unexpected ECDSA signature encoding')
    parts, position = [], 2
    for _ in range(2):
        if position + 2 > len(der):
            raise ValueError('unexpected ECDSA signature encoding')
        length = der[position + 1]
        value = der[position + 2:position + 2 + length]
        if der[position] != 0x02 or not 1 <= length <= 33 or len(value) != length or len(value.lstrip(b'\0')) > 32:
            raise ValueError('unexpected ECDSA signature encoding')
        parts.append(value.lstrip(b'\0').rjust(32, b'\0'))
        position += 2 + length
    if position != len(der):
        raise ValueError('unexpected ECDSA signature encoding')
    return b''.join(parts)


ASC_TOKEN: dict = {}


def asc_token(key: Path) -> str:
    now = int(time.time())
    if ASC_TOKEN.get('key') == key and ASC_TOKEN.get('exp', 0) - now > 120:
        return ASC_TOKEN['token']
    key_id, issuer = os.environ['ASC_KEY_ID'], os.environ['ASC_ISSUER_ID']
    if not re.fullmatch(r'[A-Z0-9]{10}', key_id) or not re.fullmatch(r'[0-9a-fA-F-]{36}', issuer):
        raise ValueError('ASC_KEY_ID or ASC_ISSUER_ID is malformed')
    header = base64url(json.dumps({'alg': 'ES256', 'kid': key_id, 'typ': 'JWT'}).encode())
    claims = base64url(json.dumps({'iss': issuer, 'iat': now, 'exp': now + 900, 'aud': 'appstoreconnect-v1'}).encode())
    signed = f'{header}.{claims}'
    der = subprocess.run(['openssl', 'dgst', '-sha256', '-sign', str(key)], input=signed.encode(),
                         capture_output=True, check=True).stdout
    ASC_TOKEN.update(key=key, exp=now + 900, token=f'{signed}.{base64url(jose_signature(der))}')
    return ASC_TOKEN['token']


def asc_request(method: str, endpoint: str, key: Path, body=None, attempts: int = 3) -> dict:
    request = urllib.request.Request(
        'https://api.appstoreconnect.apple.com/' + endpoint, method=method,
        data=json.dumps(body).encode() if body is not None else None,
        headers={'Authorization': f'Bearer {asc_token(key)}', 'Content-Type': 'application/json'})
    try:
        with urllib.request.urlopen(request, timeout=120) as response:
            content = response.read()
            return json.loads(content) if content else {}
    except (OSError, http.client.HTTPException) as error:
        if method == 'GET' and attempts > 1 and (not isinstance(error, urllib.error.HTTPError) or error.code >= 500 or error.code == 429):
            time.sleep(10)
            return asc_request(method, endpoint, key, body, attempts - 1)
        if not isinstance(error, urllib.error.HTTPError):
            raise
        try:
            errors = json.loads(error.read()).get('errors', [])
            reason = '; '.join(f"{item.get('title', '')}: {item.get('detail', '')}" for item in errors[:3])
        except (ValueError, AttributeError, TypeError, OSError, http.client.HTTPException):
            reason = ''
        raise api_failure('App Store Connect API', method, endpoint, error.code, reason) from None


def wait_for(read, ready, failed: str, timeout: float, interval: float = 30):
    deadline = time.monotonic() + timeout
    while True:
        value = read()
        if ready(value):
            return value
        if time.monotonic() > deadline:
            raise ValueError(failed)
        time.sleep(interval)


def ios_builds(tag: str, version: str, key: Path) -> list:
    short, code = store_build(tag, version)
    query = urllib.parse.urlencode({'filter[app]': ASC_APP, 'filter[version]': str(code),
                                    'filter[preReleaseVersion.version]': short, 'limit': '2'})
    builds = asc_request('GET', f'v1/builds?{query}', key)['data']
    if len(builds) > 1 or builds and builds[0]['attributes']['version'] != str(code):
        raise ValueError(f'App Store Connect lists an unexpected build for {short} ({code})')
    return builds


def set_whats_new(build: str, short: str, code: int, key: Path) -> None:
    text = f"Nightly {short} ({code}), built from Tarn's main branch. It can contain unfinished features."
    found = [item for item in asc_request('GET', f'v1/builds/{build}/betaBuildLocalizations', key)['data']
             if item['attributes'].get('locale') == 'en-US']
    if found:
        if not re.fullmatch(r'[A-Za-z0-9-]+', found[0]['id']):
            raise ValueError('unexpected App Store Connect localization identifier')
        asc_request('PATCH', f'v1/betaBuildLocalizations/{found[0]["id"]}', key, {'data': {
            'type': 'betaBuildLocalizations', 'id': found[0]['id'], 'attributes': {'whatsNew': text}}})
    else:
        asc_request('POST', 'v1/betaBuildLocalizations', key, {'data': {
            'type': 'betaBuildLocalizations', 'attributes': {'locale': 'en-US', 'whatsNew': text},
            'relationships': {'build': {'data': {'type': 'builds', 'id': build}}}}})


def asc_id(item: dict, kind: str) -> str:
    if not re.fullmatch(r'[A-Za-z0-9-]+', item['id']):
        raise ValueError(f'unexpected App Store Connect {kind} identifier')
    return item['id']


def processed_build(tag: str, version: str, key: Path) -> str:
    _, code = store_build(tag, version)

    def processed(builds: list) -> bool:
        state = builds[0]['attributes']['processingState'] if builds else 'PROCESSING'
        if state not in ('PROCESSING', 'VALID'):
            raise ValueError(f'App Store Connect did not accept build {code}: {state}')
        return state == 'VALID'
    builds = wait_for(lambda: ios_builds(tag, version, key), processed,
                      f'build {code} was not processed in time', timeout=40 * 60)
    return asc_id(builds[0], 'build')


def distribute_nightly_ios(version: str, group: str, key: Path) -> None:
    short, code = store_build(NIGHTLY, version)
    build = processed_build(NIGHTLY, version, key)
    groups = asc_request('GET', 'v1/betaGroups?' + urllib.parse.urlencode({'filter[app]': ASC_APP, 'filter[name]': group}), key)['data']
    groups = [item for item in groups if item['attributes']['name'] == group]
    if len(groups) != 1 or groups[0]['attributes']['isInternalGroup'] is not False or not re.fullmatch(r'[A-Za-z0-9-]+', groups[0]['id']):
        raise ValueError(f'App Store Connect needs exactly one external TestFlight group named {group}')
    state = wait_for(lambda: asc_request('GET', f'v1/builds/{build}/buildBetaDetail', key)['data']['attributes']['externalBuildState'],
                     lambda value: value != 'PROCESSING', f'build {code} was not ready for external testing in time', timeout=15 * 60)
    if state == 'READY_FOR_BETA_SUBMISSION':
        set_whats_new(build, short, code, key)
        asc_request('POST', 'v1/betaAppReviewSubmissions', key, {'data': {
            'type': 'betaAppReviewSubmissions', 'relationships': {'build': {'data': {'type': 'builds', 'id': build}}}}})
        state = 'WAITING_FOR_BETA_REVIEW'
    elif state not in ('WAITING_FOR_BETA_REVIEW', 'IN_BETA_REVIEW', 'BETA_APPROVED', 'READY_FOR_BETA_TESTING', 'IN_BETA_TESTING'):
        raise ValueError(f'build {code} cannot go to external testing: {state}')
    asc_request('POST', f'v1/betaGroups/{groups[0]["id"]}/relationships/builds', key, {'data': [{'type': 'builds', 'id': build}]})
    print(f'Build {short} ({code}) is in TestFlight group {group}: {state}')


def version_state(version: dict) -> str:
    return version['attributes'].get('appVersionState') or version['attributes'].get('appStoreState', '')


def attached_build(version: str, key: Path) -> str:
    data = asc_request('GET', f'v1/appStoreVersions/{version}/build', key).get('data')
    return data['id'] if data else ''


def open_submission(version: str, key: Path) -> tuple[str, bool]:
    submissions = asc_request('GET', 'v1/reviewSubmissions?' + urllib.parse.urlencode(
        {'filter[app]': ASC_APP, 'filter[platform]': 'IOS', 'filter[state]': 'READY_FOR_REVIEW'}), key)['data']
    if len(submissions) > 1:
        raise ValueError('App Store Connect has more than one open review submission; submit or remove the others')
    if not submissions:
        return '', False
    submission = asc_id(submissions[0], 'review submission')
    items = asc_request('GET', f'v1/reviewSubmissions/{submission}/items?include=appStoreVersion', key)['data']
    linked = [((item.get('relationships') or {}).get('appStoreVersion') or {}).get('data') or {} for item in items]
    if any(data.get('id') != version for data in linked):
        raise ValueError('the open review submission holds other items; submit or remove them in App Store Connect')
    return submission, bool(items)


def submit_review(submission: str, key: Path) -> None:
    asc_request('PATCH', f'v1/reviewSubmissions/{submission}', key, {'data': {
        'type': 'reviewSubmissions', 'id': submission, 'attributes': {'submitted': True}}})


def prepare_version(version: str, build: str, short: str, tag: str, key: Path) -> None:
    asc_request('PATCH', f'v1/appStoreVersions/{version}', key, {'data': {
        'type': 'appStoreVersions', 'id': version, 'attributes': {'releaseType': 'AFTER_APPROVAL'}}})
    asc_request('PATCH', f'v1/appStoreVersions/{version}/relationships/build', key, {'data': {'type': 'builds', 'id': build}})
    released = asc_request('GET', f'v1/apps/{ASC_APP}/appStoreVersions?' + urllib.parse.urlencode(
        {'filter[appVersionState]': 'READY_FOR_DISTRIBUTION', 'filter[platform]': 'IOS', 'limit': '1'}), key)['data']
    if released:
        text = f'Tarn {short}. The full list of changes: https://github.com/Quavon-dev/tarn-browser/releases/tag/{tag}'
        for localization in asc_request('GET', f'v1/appStoreVersions/{version}/appStoreVersionLocalizations', key)['data']:
            item = asc_id(localization, 'localization')
            asc_request('PATCH', f'v1/appStoreVersionLocalizations/{item}', key, {'data': {
                'type': 'appStoreVersionLocalizations', 'id': item, 'attributes': {'whatsNew': text}}})


def submit_release_ios(tag: str, key: Path) -> None:
    short, code = store_build(tag, tag[1:])
    build = processed_build(tag, short, key)
    if highest_release(os.environ['GH_REPO']) != tag:
        raise ValueError(f'{tag} is no longer the highest published release')
    versions = asc_request('GET', f'v1/apps/{ASC_APP}/appStoreVersions?' + urllib.parse.urlencode(
        {'filter[versionString]': short, 'filter[platform]': 'IOS', 'limit': '2'}), key)['data']
    if len(versions) > 1 or versions and versions[0]['attributes'].get('versionString') != short:
        raise ValueError(f'App Store Connect lists an unexpected iOS version for {short}')
    state, version = (version_state(versions[0]), asc_id(versions[0], 'version')) if versions else ('', '')
    if versions:
        if state not in ('PREPARE_FOR_SUBMISSION', 'READY_FOR_REVIEW', *SUBMITTED):
            raise ValueError(f'App Store version {short} is {state}; resubmit it in App Store Connect')
        if state != 'PREPARE_FOR_SUBMISSION' and versions[0]['attributes'].get('releaseType') != 'AFTER_APPROVAL':
            raise ValueError(f'App Store version {short} is {state} without release after approval; check its release option in App Store Connect')
        if state != 'PREPARE_FOR_SUBMISSION' and attached_build(version, key) != build:
            raise ValueError(f'App Store version {short} holds another build than {code}')
        if state in SUBMITTED:
            print(f'App Store version {short} ({code}) is already submitted: {state}')
            return
    submission, included = open_submission(version, key)
    if not versions:
        version = asc_id(asc_request('POST', 'v1/appStoreVersions', key, {'data': {
            'type': 'appStoreVersions', 'attributes': {'platform': 'IOS', 'versionString': short},
            'relationships': {'app': {'data': {'type': 'apps', 'id': ASC_APP}}}}})['data'], 'version')
    if state != 'READY_FOR_REVIEW':
        prepare_version(version, build, short, tag, key)
    if not submission:
        submission = asc_id(asc_request('POST', 'v1/reviewSubmissions', key, {'data': {
            'type': 'reviewSubmissions', 'attributes': {'platform': 'IOS'},
            'relationships': {'app': {'data': {'type': 'apps', 'id': ASC_APP}}}}})['data'], 'review submission')
    if not included:
        asc_request('POST', 'v1/reviewSubmissionItems', key, {'data': {'type': 'reviewSubmissionItems', 'relationships': {
            'reviewSubmission': {'data': {'type': 'reviewSubmissions', 'id': submission}},
            'appStoreVersion': {'data': {'type': 'appStoreVersions', 'id': version}}}}})
    submit_review(submission, key)
    print(f'Submitted {short} ({code}) for App Review; it is released once Apple approves it')


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='command', required=True)
    verify_parser = sub.add_parser('verify')
    verify_parser.add_argument('tag')
    verify_parser.add_argument('platform', choices=('ios', 'android'))
    verify_parser.add_argument('destination', type=Path)
    verify_parser.add_argument('--expected', default='')
    ios = sub.add_parser('prepare-ios')
    ios.add_argument('archive', type=Path)
    ios.add_argument('profile', type=Path)
    ios.add_argument('destination', type=Path)
    ios.add_argument('tag')
    ios.add_argument('version')
    release = sub.add_parser('check-release')
    release.add_argument('tag')
    nightly = sub.add_parser('check-nightly')
    nightly.add_argument('version')
    testflight = sub.add_parser('distribute-nightly-ios')
    testflight.add_argument('version')
    testflight.add_argument('group')
    testflight.add_argument('key', type=Path)
    review = sub.add_parser('submit-release-ios')
    review.add_argument('tag')
    review.add_argument('key', type=Path)
    android = sub.add_parser('publish-android')
    android.add_argument('bundle', type=Path)
    android.add_argument('tag')
    android.add_argument('version')
    numbers = sub.add_parser('build-numbers')
    numbers.add_argument('tag')
    numbers.add_argument('version')
    args = parser.parse_args()
    try:
        if args.command == 'verify':
            verify(args.tag, args.platform, args.destination, args.expected)
        elif args.command == 'prepare-ios':
            prepare_ios(args.archive, args.profile, args.destination, args.tag, args.version)
        elif args.command == 'check-release':
            check_release(os.environ['GH_REPO'], args.tag, args.tag[1:])
        elif args.command == 'check-nightly':
            check_nightly(os.environ['GH_REPO'], args.version)
        elif args.command == 'distribute-nightly-ios':
            distribute_nightly_ios(args.version, args.group, args.key)
        elif args.command == 'submit-release-ios':
            submit_release_ios(args.tag, args.key)
        elif args.command == 'build-numbers':
            print(*store_build(args.tag, args.version))
        else:
            publish_android(args.bundle, args.tag, args.version)
    except (ValueError, KeyError, OSError, http.client.HTTPException, subprocess.CalledProcessError) as error:
        parser.exit(1, f'{error}\n')


if __name__ == '__main__':
    main()
