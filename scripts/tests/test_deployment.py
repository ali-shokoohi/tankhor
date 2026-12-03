"""Exercise the actual release image on a disposable, internal-only Docker network."""
import contextlib
import json
import os
from pathlib import Path
import secrets
import subprocess
import time
import unittest
import uuid

ROOT = Path(__file__).resolve().parents[2]
PG = 'postgres:16-alpine@sha256:16bc17c64a573ef34162af9298258d1aec548232985b33ed7b1eac33ba35c229'


def docker(*args, env=None, stdin=None, check=True):
    return subprocess.run(['docker', *args], cwd=ROOT, env=env, text=True,
                          input=stdin, capture_output=True, check=check)


def eventually(fn):
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        if fn():
            return
        time.sleep(.25)
    raise AssertionError('isolated deployment did not become ready')


class DeploymentTest(unittest.TestCase):
    def test_deployment_uses_release_binary_and_restricted_runtime_identity(self):
        self.assertTrue((ROOT / 'deploy/Dockerfile').is_file(), 'missing release image build recipe')
        name = 'tankhor-release-test-' + uuid.uuid4().hex
        image, pg = name + ':local', name + '-pg'
        with contextlib.ExitStack() as cleanup:
            build = docker('build', '--file', 'deploy/Dockerfile', '--tag', image, '.', check=False)
            self.assertEqual(build.returncode, 0, build.stderr[-4000:])
            cleanup.callback(docker, 'image', 'rm', image, check=False)
            config = json.loads(docker('image', 'inspect', image).stdout)[0]['Config']
            self.assertRegex(config['User'], r'^[1-9][0-9]*:[1-9][0-9]*$')
            self.assertEqual(json.loads(docker('run', '--rm', '--network', 'none', image, 'openapi').stdout),
                             json.loads((ROOT/'docs/openapi.json').read_text()))
            refused = docker('run', '--rm', '--network', 'none', '-e', 'TANKHOR_ENV=production',
                             '-e', 'TANKHOR_ADAPTERS=fake', image, 'serve', check=False)
            self.assertNotEqual(refused.returncode, 0)
            docker('network', 'create', '--internal', name)
            cleanup.callback(docker, 'network', 'rm', name, check=False)
            password = secrets.token_hex(32)
            docker('run', '-d', '--name', pg, '--network', name, '--network-alias', 'db',
                   '--tmpfs', '/var/lib/postgresql/data', '-e', 'POSTGRES_PASSWORD', PG,
                   env={**os.environ, 'POSTGRES_PASSWORD': secrets.token_hex(32)})
            cleanup.callback(docker, 'rm', '-fv', pg, check=False)
            eventually(lambda: docker('exec', pg, 'pg_isready', '-h','127.0.0.1',check=False).returncode == 0)
            def sql(query, db='postgres'):
                return docker('exec','-i', pg, 'psql','-U','postgres','-d',db,'-v','ON_ERROR_STOP=1','-XAtq',stdin=query).stdout.strip()
            migration_password = secrets.token_hex(32)
            sql(f"CREATE ROLE migrator LOGIN PASSWORD '{migration_password}';\n"
                f"CREATE ROLE tankhor_fixture_runtime LOGIN PASSWORD '{password}';\n"
                'CREATE DATABASE foundation OWNER migrator;')
            def run(command, extra, *args, background=False):
                opts = ['-d','--name',name+'-'+command,'--network-alias',command] if background else ['--rm']
                if background:
                    cleanup.callback(docker,'rm','-f',name+'-'+command,check=False)
                env = dict(TANKHOR_ENV='development',TANKHOR_ADAPTERS='real',**extra)
                return docker('run',*opts,'--network',name,'--read-only','--cap-drop','ALL',
                              '--security-opt','no-new-privileges',*[a for key in env for a in ('-e',key)],
                              image,command,*args,env={**os.environ,**env})
            run('migrate', {'TANKHOR_MIGRATION_DATABASE_URL':f'postgres://migrator:{migration_password}@db/foundation'})
            runtime = {'DATABASE_URL':f'postgres://tankhor_fixture_runtime:{password}@db/foundation'}
            for _ in range(2):
                run('seed-foundation', runtime,'--system-id','019a53a0-0000-7000-8000-000000000099',
                    '--operation-id','019a53a0-0000-7000-8000-000000000098')
            self.assertEqual(sql('SELECT (SELECT count(*) FROM settings),(SELECT count(*) FROM flags)', 'foundation'),'10|6')
            access = dict(runtime,TANKHOR_AUTH_ENCRYPTION_KEY=secrets.token_hex(32),TANKHOR_AUTH_KEY_ID='disposable',
                          TANKHOR_RP_ID='localhost',TANKHOR_AUTH_ORIGIN='https://localhost',
                          TANKHOR_HTTP_BIND='0.0.0.0:8080',TANKHOR_HTTP_MAX_INFLIGHT='16',TANKHOR_HTTP_MAX_BODY_BYTES='65536',
                          TANKHOR_KAVENEGAR_URL='http://127.0.0.1:1',TANKHOR_KAVENEGAR_KEY='unused',TANKHOR_KAVENEGAR_TEMPLATE='unused',
                          TANKHOR_SMS_IR_URL='http://127.0.0.1:1',TANKHOR_SMS_IR_KEY='unused',TANKHOR_SMS_IR_TEMPLATE='1',
                          TANKHOR_SMS_IR_PARAMETER='code',TANKHOR_SMS_TIMEOUT_SECONDS='2',TANKHOR_OTP_MAX_ATTEMPTS='3',TANKHOR_OTP_INTAKE_CAPACITY='16')
            access.update(json.loads((ROOT / 'crates/app/tests/support/identity-env.json').read_text()))
            for key in ['OTP','CEREMONY','PRIMARY_PROOF','ENROLLMENT','SESSION_IDLE','SESSION_ABSOLUTE']:
                access['TANKHOR_'+key+'_TTL_SECONDS']='300'
            for key in ['SUBJECT_RATE','ORIGIN_RATE']:
                access['TANKHOR_'+key+'_MAX_ATTEMPTS']='5'; access['TANKHOR_'+key+'_WINDOW_SECONDS']='300'
            run('worker',access,background=True)
            eventually(lambda: int(sql("SELECT count(*) FROM pg_stat_activity WHERE usename='tankhor_fixture_runtime'"))>0)
            run('serve',access,background=True)
            eventually(lambda: docker('exec',pg,'wget','-qO-','http://serve:8080/api/v1/health',check=False).returncode==0)
