"""T474: measure snapshot scope with inert rows, without an authorization command."""
from contextlib import contextmanager
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory


@contextmanager
def cluster(root):
    data = root / 'data'
    socket = root / 'socket'
    socket.mkdir(mode=0o700)
    env = dict(PATH=os.environ['PATH'], PGHOST=str(socket), PGDATABASE='postgres',
               PGUSER='fixture_owner')

    def run(*args, payload=None):
        return subprocess.run(args, env=env, input=payload, capture_output=True,
                              check=True, timeout=30).stdout

    run('initdb', '-D', str(data), '-U', 'fixture_owner', '-A', 'peer', '--no-locale')
    # Private Unix socket and OS peer auth only. The two stores never listen on TCP.
    (data / 'pg_ident.conf').write_text('fixture ' + __import__('getpass').getuser() + ' fixture_owner\n')
    (data / 'pg_hba.conf').write_text('local all fixture_owner peer map=fixture\n')
    run('pg_ctl', '-w', '-D', str(data), '-l', str(root / 'server.log'), '-o',
        f"-c listen_addresses='' -c unix_socket_directories={socket}", 'start')
    try:
        yield run
    finally:
        run('pg_ctl', '-w', '-D', str(data), '-m', 'fast', 'stop')


def sql(run, statement):
    return run('psql', '-XAtq', '-v', 'ON_ERROR_STOP=1', payload=statement).strip()


def snapshot(run):
    return run('pg_dump', '--clean', '--if-exists', '--no-owner', '-t', 'fixture_fact')


with TemporaryDirectory(dir='/tmp/opencode') as appdir, TemporaryDirectory(dir='/dev/shm') as regdir:
    assert os.stat(appdir).st_dev != os.stat(regdir).st_dev
    with cluster(Path(appdir)) as app, cluster(Path(regdir)) as registry:
        assert sql(app, b'SELECT system_identifier FROM pg_control_system()') != sql(
            registry, b'SELECT system_identifier FROM pg_control_system()')
        for db in (app, registry):
            sql(db, b'CREATE TABLE fixture_fact (id integer PRIMARY KEY, spent boolean NOT NULL);')
            sql(db, b'INSERT INTO fixture_fact VALUES (1, false)')
        before_app, before_registry = snapshot(app), snapshot(registry)
        assert sql(registry, b'UPDATE fixture_fact SET spent=true WHERE id=1 AND NOT spent RETURNING id') == b'1'
        sql(app, b'UPDATE fixture_fact SET spent=true')
        sql(app, before_app)
        fact = b'SELECT spent FROM fixture_fact WHERE id=1'
        assert sql(app, fact) == b'f' and sql(registry, fact) == b't'
        print('Application-only restore preserved the committed independent marker.')
        sql(registry, before_registry)
        assert sql(registry, fact) == b'f'
        print('Registry rollback removed that marker from the restored database view.')
