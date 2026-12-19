import io
import os
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile
import tomllib

root = Path(__file__).resolve().parents[1]
revision = (root / 'upstream.rev').read_text().strip()
if not re.fullmatch('[0-9a-f]{40}', revision):
    raise SystemExit('upstream.rev must contain a full Git commit SHA')
destination = root / '.upstream'


def unpack(name, commit, directory, *, owner="EasyTier"):
    if not re.fullmatch('[a-zA-Z0-9_-]+', name) or not re.fullmatch('[0-9a-f]{40}', commit):
        raise ValueError('invalid upstream dependency reference')
    url = f'https://codeload.github.com/{owner}/{name}/tar.gz/{commit}'
    data = subprocess.check_output(['curl', '-fsSL', '--connect-timeout', '30', '--max-time', '600', '--retry', '3', url])
    with tarfile.open(fileobj=io.BytesIO(data)) as archive:
        prefix = archive.next().name
        archive.extractall(directory.parent, filter='data')
        (directory.parent / prefix).rename(directory)


def prepare(tmp):
    source = tmp / 'source'
    if local := os.getenv('EASYTIER_SRC'):
        source.mkdir()
        data = subprocess.check_output(['git', '-C', local, 'archive', revision])
        with tarfile.open(fileobj=io.BytesIO(data)) as archive:
            archive.extractall(source, filter='data')
    else:
        unpack('EasyTier', revision, source)
    lock = tomllib.loads((source / 'Cargo.lock').read_text())
    for package in lock['package']:
        ref = package.get('source', '')
        if not ref.startswith('git+https://github.com/EasyTier/'):
            continue
        url, commit = ref.split('#')
        url = url[4:].split('?')[0]
        name = url.split('/')[-1].removesuffix('.git')
        folder = tmp / name
        if not folder.exists():
            unpack(name, commit, folder)
            # GitHub source archives leave gitlinks empty. Match the exact
            # WinDivert revision pinned by the Rust wrapper on Windows.
            if os.name == 'nt' and name == 'windivert-rust':
                vendor = folder / 'windivert-sys' / 'vendor'
                pins = {
                    '3279353956cfe53408d6085f6caf3909a4253582': '4edd2a9818fe8f72b2c5fe92220274af1053db1e',
                }
                if commit not in pins:
                    raise SystemExit(f'Update the WinDivert submodule pin for {commit}')
                if vendor.exists():
                    vendor.rmdir()  # only an empty gitlink placeholder
                unpack('WinDivert', pins[commit], vendor)
                if not (vendor / 'dll' / 'windivert.c').is_file():
                    raise SystemExit('WinDivert source missing from submodule archive')
        manifests = [path for path in folder.rglob('Cargo.toml') if
                     tomllib.loads(path.read_text()).get('package', {}).get('name') == package['name']]
        if not manifests:
            continue
        for path in [source / 'Cargo.toml', source / 'easytier/Cargo.toml']:
            relative = Path(os.path.relpath(manifests[0].parent, path.parent)).as_posix()
            text = re.sub(r'git = "' + re.escape(url) + r'"(?:, (?:rev|branch) = "[^"]+")?',
                          f'path = "{relative}"', path.read_text())
            path.write_text(text)
    (tmp / 'revision').write_text(revision)


if not destination.exists():
    with tempfile.TemporaryDirectory(dir=root) as staging:
        tmp = Path(staging) / 'deps'
        tmp.mkdir()
        prepare(tmp)
        tmp.rename(destination)
elif (destination / 'revision').read_text() != revision:
    raise SystemExit('Move .upstream aside and rerun to update EasyTier')


def extend_session_hook(file, changes):
    path = destination / 'source/easytier-core/src/management/full' / file
    original = text = path.read_text()
    for anchor, replacement in changes:
        if replacement in text:
            continue
        if text.count(anchor) != 1:
            raise SystemExit(f'Review session hook for {file} at {revision}')
        text = text.replace(anchor, replacement)
    if text != original:
        path.write_text(text)


session_task = '''fn session_task(&self, _client: &crate::rpc::client::Client)
        -> Option<std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>> { None }'''
extend_session_hook('process_rpc.rs', [
    ('    fn manages_remote_config_instances', f'    {session_task}\n    fn manages_remote_config_instances'),
])
extend_session_hook('web_client.rs', [
    ('    fn register(&self, registry: &ServiceRegistry);',
     f'    {session_task}\n    fn register(&self, registry: &ServiceRegistry);'),
    ('    fn register(&self, registry: &ServiceRegistry) {', '''    fn session_task(&self, client: &crate::rpc::client::Client)
        -> Option<std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>> {
        self.hooks.session_task(client)
    }
    fn register(&self, registry: &ServiceRegistry) {'''),
    ('        let controller = Arc::downgrade(&controller);\n        let client = rpc', '''        let mut extension = controller.backend.session_task(rpc.rpc_client());
        let controller = Arc::downgrade(&controller);
        let client = rpc'''),
    ('            let mut heartbeat_policy = HeartbeatPolicy::default();', '''            let mut session_tasks = JoinSet::new();
            let mut heartbeat_policy = HeartbeatPolicy::default();'''),
    ('                        heartbeat_policy = next_policy;', '''                        if let Some(task) = extension.take() {
                            session_tasks.spawn(task);
                        }
                        heartbeat_policy = next_policy;'''),
])

# The kcp-sys archive contains an empty gitlink for the C implementation.
kcp = destination / 'kcp-sys' / 'kcp'
if kcp.parent.is_dir() and not all((kcp / f'ikcp.{ext}').is_file() for ext in ('c', 'h')):
    lock = tomllib.loads((destination / 'source' / 'Cargo.lock').read_text())
    wrapper = next(package for package in lock['package'] if package['name'] == 'kcp-sys')
    commit = wrapper['source'].rsplit('#', 1)[1]
    pins = {
        'a83d0952c4b0e9ebf64264f1ea50342141dd71ce': '32da082e529a26730aea3eb19922f80634ee6dea',
    }
    if commit not in pins:
        raise SystemExit(f'Update the KCP submodule pin for {commit}')
    with tempfile.TemporaryDirectory(dir=kcp.parent) as staging:
        source = Path(staging) / 'kcp'
        unpack('kcp', pins[commit], source, owner='skywind3000')
        if not all((source / f'ikcp.{ext}').is_file() for ext in ('c', 'h')):
            raise SystemExit('KCP source missing from submodule archive')
        if kcp.exists():
            kcp.rmdir()
        source.rename(kcp)

# Thunk checks this optional feature before setting the Windows linker subsystem.
# Declare it without enabling it so existing builds keep their linker defaults.
thunk = destination / 'thunk/thunk-rs/Cargo.toml'
if thunk.is_file():
    manifest = thunk.read_text()
    features = tomllib.loads(manifest).get('features', {})
    if 'subsystem_console' not in features and 'subsystem_windows' in features:
        thunk.write_text(manifest.replace('[features]\n', '[features]\nsubsystem_console = []\n', 1))

# rustls 0.23.49 deprecated the pinned WebSocket crate's TLS builder.
# Keep its provider selection and scope the exception to that one call.
tls = destination / 'tokio-websockets/src/tls.rs'
if tls.is_file():
    text = tls.read_text()
    call = 'let config_builder = ClientConfig::builder();'
    replacement = '#[allow(deprecated)]\n            ' + call
    if call in text and replacement not in text:
        tls.write_text(text.replace(call, replacement))
